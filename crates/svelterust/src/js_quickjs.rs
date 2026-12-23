//! Each engine has its own thread, because QuickJS contexts cannot move between threads.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use base64::Engine as _;
use rquickjs::function::{Async, Func, Opt};
use rquickjs::{
    AsyncContext, AsyncRuntime, CatchResultExt, Ctx, Function, Module, Object, Persistent,
    TypedArray, Value,
};
use tokio::sync::{mpsc, oneshot};

use crate::js::{Bundle, Control, Host, HostFetchRequest, Job, JsError, MODULE_ROOT, heartbeat};

const JS_STACK_LIMIT: usize = 8 * 1024 * 1024;

// The exports and context must drop before the runtime, or QuickJS aborts on objects still on its
// GC list.
struct Engine {
    exports: Persistent<Object<'static>>,
    context: AsyncContext,
    _runtime: AsyncRuntime,
}

pub(crate) fn run_worker(
    source: Bundle,
    env: Arc<String>,
    host: Arc<dyn Host>,
    init: Option<(&'static str, String)>,
    mut rx: mpsc::UnboundedReceiver<Job>,
    ready: oneshot::Sender<Result<(), JsError>>,
    control: Arc<Control>,
) {
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            let _ = ready.send(Err(JsError(format!(
                "cannot start the engine runtime: {e}"
            ))));
            return;
        }
    };
    let local = tokio::task::LocalSet::new();
    local.block_on(&rt, async move {
        let mut engine = match Engine::new(source, &env, host, control).await {
            Ok(e) => e,
            Err(e) => {
                let _ = ready.send(Err(e));
                return;
            }
        };
        if let Some((export, input)) = init {
            let (reply, init_rx) = oneshot::channel();
            engine.call(export, input, reply).await;
            match init_rx.await {
                Ok(Ok(_)) => {}
                Ok(Err(e)) => {
                    let _ = ready.send(Err(e));
                    return;
                }
                Err(_) => {
                    let _ = ready.send(Err(JsError(
                        "the JavaScript engine dropped the init call".into(),
                    )));
                    return;
                }
            }
        }
        let _ = ready.send(Ok(()));
        while let Some(job) = rx.recv().await {
            match job {
                Job::Call {
                    export,
                    input,
                    reply,
                } => engine.call(export, input, reply).await,
                Job::Stop => break,
            }
        }
    });
}

unsafe extern "C" {
    fn JS_GetAsyncContext(ctx: *mut rquickjs::qjs::JSContext) -> rquickjs::qjs::JSValue;
    fn JS_SetAsyncContext(ctx: *mut rquickjs::qjs::JSContext, value: rquickjs::qjs::JSValue);
}

fn install_async_context<'js>(ctx: &Ctx<'js>) -> rquickjs::Result<()> {
    ctx.globals().set(
        "__svelterust_get_async_context",
        Func::from(|ctx: Ctx<'js>| -> Value<'js> {
            // SAFETY: the slot belongs to this context and the getter returns a new reference.
            unsafe { Value::from_raw(ctx.clone(), JS_GetAsyncContext(ctx.as_raw().as_ptr())) }
        }),
    )?;
    ctx.globals().set(
        "__svelterust_set_async_context",
        Func::from(|ctx: Ctx<'js>, value: Value<'js>| {
            // SAFETY: the value comes from this context, and the slot takes the new reference
            // while `value` drops its own along with its hold on the context.
            unsafe {
                let raw = rquickjs::qjs::JS_DupValue(ctx.as_raw().as_ptr(), value.as_raw());
                JS_SetAsyncContext(ctx.as_raw().as_ptr(), raw);
            }
        }),
    )?;
    Ok(())
}

struct AssetResolver;

impl rquickjs::loader::Resolver for AssetResolver {
    fn resolve<'js>(
        &mut self,
        _ctx: &Ctx<'js>,
        base: &str,
        name: &str,
    ) -> rquickjs::Result<String> {
        if name.starts_with(MODULE_ROOT) {
            return Ok(name.to_owned());
        }
        let relative = name.starts_with("./") || name.starts_with("../");
        let Some(dir) = base.strip_prefix(MODULE_ROOT).filter(|_| relative) else {
            return Err(rquickjs::Error::new_resolving(base, name));
        };
        let mut parts: Vec<&str> = dir.split('/').collect();
        parts.pop();
        for segment in name.split('/') {
            match segment {
                "." | "" => {}
                ".." => {
                    if parts.pop().is_none() {
                        return Err(rquickjs::Error::new_resolving(base, name));
                    }
                }
                s => parts.push(s),
            }
        }
        Ok(format!("{MODULE_ROOT}{}", parts.join("/")))
    }
}

struct AssetLoader(Arc<dyn crate::assets::Assets>);

impl rquickjs::loader::Loader for AssetLoader {
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        name: &str,
    ) -> rquickjs::Result<Module<'js, rquickjs::module::Declared>> {
        let source = name
            .strip_prefix(MODULE_ROOT)
            .and_then(|path| self.0.get(path))
            .ok_or_else(|| rquickjs::Error::new_loading(name))?;
        let module = Module::declare(ctx.clone(), name, source.data.into_owned())?;
        module.meta()?.set("url", name)?;
        Ok(module)
    }
}

fn caught<T>(ctx: &Ctx<'_>, r: rquickjs::Result<T>) -> Result<T, JsError> {
    r.catch(ctx).map_err(|e| JsError(e.to_string()))
}

impl Engine {
    async fn new(
        source: Bundle,
        env: &str,
        host: Arc<dyn Host>,
        control: Arc<Control>,
    ) -> Result<Self, JsError> {
        let runtime = AsyncRuntime::new().map_err(|e| JsError(e.to_string()))?;
        runtime.set_max_stack_size(JS_STACK_LIMIT).await;
        let interrupt = control.clone();
        runtime
            .set_interrupt_handler(Some(Box::new(move || {
                interrupt.interrupt.swap(false, Ordering::Relaxed)
            })))
            .await;
        tokio::task::spawn_local(heartbeat(control));
        let context = AsyncContext::full(&runtime)
            .await
            .map_err(|e| JsError(e.to_string()))?;
        tokio::task::spawn_local(runtime.drive());

        let env = env.to_owned();
        let (resolver, loader, globals) =
            llrt_modules::module_builder::ModuleBuilder::default().build();
        let (name, source) = match source {
            Bundle::Source(source) => {
                runtime.set_loader((resolver,), (loader,)).await;
                ("ssr.js".to_owned(), source.to_string())
            }
            Bundle::Modules { assets, entry } => {
                let source = assets
                    .get(&entry)
                    .and_then(|a| String::from_utf8(a.data.into_owned()).ok())
                    .ok_or_else(|| JsError(format!("{entry} is missing from the build")))?;
                runtime
                    .set_loader((resolver, AssetResolver), (loader, AssetLoader(assets)))
                    .await;
                (format!("{MODULE_ROOT}{entry}"), source)
            }
        };
        let exports = rquickjs::async_with!(context => |ctx| {
            globals.attach(&ctx).map_err(|e| JsError(e.to_string()))?;
            caught(&ctx, install_host(&ctx, host))?;
            caught(&ctx, install_async_context(&ctx))?;
            let env = caught(&ctx, ctx.json_parse(env))?;
            caught(&ctx, ctx.globals().set("__svelterust_env", env))?;
            caught(
                &ctx,
                ctx.globals()
                    .set("__svelterust_building", crate::prerender::building()),
            )?;
            let module = caught(&ctx, Module::declare(ctx.clone(), name.clone(), source))?;
            if name.starts_with(MODULE_ROOT) {
                caught(&ctx, module.meta().and_then(|m| m.set("url", name)))?;
            }
            let (module, promise) = caught(&ctx, module.eval())?;
            caught(&ctx, promise.into_future::<()>().await)?;
            let ns = caught(&ctx, module.namespace())?;
            Ok::<_, JsError>(Persistent::save(&ctx, ns))
        })
        .await?;
        Ok(Self {
            exports,
            context,
            _runtime: runtime,
        })
    }

    async fn call(
        &mut self,
        export: &'static str,
        input: String,
        reply: oneshot::Sender<Result<String, JsError>>,
    ) {
        let exports = self.exports.clone();
        let context = self.context.clone();
        rquickjs::async_with!(context => |ctx| {
            let start = (|| -> Result<Value<'_>, JsError> {
                let ns = caught(&ctx, exports.restore(&ctx))?;
                let f: Function = caught(&ctx, ns.get(export))?;
                let arg = caught(&ctx, ctx.json_parse(input))?;
                caught(&ctx, f.call((arg,)))
            })();
            match start {
                Err(e) => {
                    let _ = reply.send(Err(e));
                }
                Ok(value) => {
                    let task_ctx = ctx.clone();
                    ctx.spawn(async move {
                        let resolved = match value.clone().into_promise() {
                            Some(p) => caught(&task_ctx, p.into_future::<Value>().await),
                            None => Ok(value),
                        };
                        let out = resolved.and_then(|v| {
                            caught(&task_ctx, task_ctx.json_stringify(v)).map(|s| {
                                s.and_then(|s| s.to_string().ok())
                                    .unwrap_or_else(|| "null".into())
                            })
                        });
                        let _ = reply.send(out);
                    });
                }
            }
        })
        .await;
    }
}

fn install_host<'js>(ctx: &Ctx<'js>, host: Arc<dyn Host>) -> rquickjs::Result<()> {
    let obj = Object::new(ctx.clone())?;

    let fetch_host = host.clone();
    obj.set(
        "fetch",
        Func::from(Async(move |ctx: Ctx<'js>, request: Value<'js>| {
            let host = fetch_host.clone();
            let parsed = ctx
                .json_stringify(request)
                .ok()
                .flatten()
                .and_then(|s| s.to_string().ok())
                .and_then(|s| serde_json::from_str::<HostFetchRequest>(&s).ok());
            async move {
                let Some(request) = parsed else {
                    return Err(rquickjs::Exception::throw_type(
                        &ctx,
                        "invalid fetch request",
                    ));
                };
                let response = host.fetch(request).await;
                let json = serde_json::to_string(&response).unwrap_or_else(|_| "null".into());
                ctx.json_parse(json)
            }
        })),
    )?;

    obj.set(
        "sleep",
        Func::from(Async(|ms: f64| async move {
            tokio::time::sleep(Duration::from_millis(ms.max(0.0) as u64)).await;
            rquickjs::Result::Ok(())
        })),
    )?;

    obj.set(
        "log",
        Func::from(|level: String, message: String| match level.as_str() {
            "error" => tracing::error!(target: "svelterust::js", "{message}"),
            "warn" => tracing::warn!(target: "svelterust::js", "{message}"),
            "debug" => tracing::debug!(target: "svelterust::js", "{message}"),
            "trace" => tracing::trace!(target: "svelterust::js", "{message}"),
            _ => tracing::info!(target: "svelterust::js", "{message}"),
        }),
    )?;

    obj.set(
        "random_bytes",
        Func::from(|n: usize| {
            let mut buf = vec![0u8; n.min(65536)];
            getrandom::fill(&mut buf).expect("OS randomness unavailable");
            base64::engine::general_purpose::STANDARD.encode(buf)
        }),
    )?;

    let read_host = host.clone();
    obj.set(
        "read_asset",
        Func::from(move |ctx: Ctx<'js>, path: String| {
            read_host
                .read_asset(&path)
                .map(|bytes| TypedArray::<u8>::new(ctx, bytes))
                .transpose()
        }),
    )?;

    let body_host = host.clone();
    obj.set(
        "take_request_body",
        Func::from(move |ctx: Ctx<'js>, id: f64| {
            body_host
                .take_request_body(id as u64)
                .map(|bytes| TypedArray::<u8>::new(ctx, bytes))
                .transpose()
        }),
    )?;

    let chunk_host = host.clone();
    obj.set(
        "body_chunk",
        Func::from(move |id: f64, chunk: TypedArray<'js, u8>| {
            if let Some(bytes) = chunk.as_bytes() {
                chunk_host.body_chunk(id as u64, bytes.to_vec());
            }
        }),
    )?;

    let end_host = host.clone();
    obj.set(
        "body_end",
        Func::from(move |id: f64, error: Option<String>| end_host.body_end(id as u64, error)),
    )?;

    let call_host = host.clone();
    obj.set(
        "rust_call",
        Func::from(Async(move |request_id: f64, name: String, args: String| {
            let host = call_host.clone();
            async move { rquickjs::Result::Ok(host.rust_call(request_id as u64, name, args).await) }
        })),
    )?;

    let loop_host = host.clone();
    obj.set(
        "loopback",
        Func::from(Async(
            move |ctx: Ctx<'js>, request: String, body: Opt<Option<TypedArray<'js, u8>>>| {
                let host = loop_host.clone();
                let body = body
                    .0
                    .flatten()
                    .and_then(|b| b.as_bytes().map(<[u8]>::to_vec));
                async move {
                    let (meta, bytes) = host.loopback(request, body).await;
                    let out = Object::new(ctx.clone())?;
                    out.set("meta", meta)?;
                    out.set("body", TypedArray::<u8>::new(ctx, bytes)?)?;
                    rquickjs::Result::Ok(out)
                }
            },
        )),
    )?;

    obj.set(
        "append_file",
        Func::from(
            |path: String, data: TypedArray<'js, u8>| -> Option<String> {
                use std::io::Write as _;
                let bytes = data.as_bytes().unwrap_or_default();
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&path)
                    .and_then(|mut f| f.write_all(bytes))
                    .err()
                    .map(|e| e.to_string())
            },
        ),
    )?;

    ctx.globals().set("__svelterust_host", obj)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// QuickJS asserts on teardown that nothing outlived the runtime, so a leaked reference aborts
    /// this test.
    #[tokio::test]
    async fn switching_the_async_context_lets_the_runtime_free_everything() {
        let runtime = AsyncRuntime::new().unwrap();
        let context = AsyncContext::full(&runtime).await.unwrap();
        rquickjs::async_with!(context => |ctx| {
            install_async_context(&ctx).unwrap();
            let seen: bool = ctx
                .eval(
                    "for (let i = 0; i < 3; i++) __svelterust_set_async_context(new Map([[i, {}]]));
                     const seen = __svelterust_get_async_context().has(2);
                     __svelterust_set_async_context(undefined);
                     seen",
                )
                .unwrap();
            assert!(seen);
        })
        .await;
        drop(context);
        drop(runtime);
    }
}
