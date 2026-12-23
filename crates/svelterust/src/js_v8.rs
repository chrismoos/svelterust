//! The V8 engine, through deno_core. Each thread owns one `JsRuntime` and drives its event loop.
//!
//! A Rust-native bundle includes its own Web API polyfills. In SvelteKit mode, the engine provides
//! deno_web's Web APIs, `v8/kit.js` and the `node:*` modules in `v8/node`.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::future::poll_fn;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::task::Poll;
use std::time::{Duration, UNIX_EPOCH};

use base64::Engine as _;
use bytes::Bytes;
use deno_core::serde_v8::{JsBuffer, ToJsBuffer};
use deno_core::{
    JsRuntime, ModuleLoadOptions, ModuleLoadReferrer, ModuleLoadResponse, ModuleLoader,
    ModuleSource, ModuleSourceCode, ModuleSpecifier, ModuleType, OpState, PollEventLoopOptions,
    ResolutionKind, RuntimeOptions, op2,
};
use deno_error::JsErrorBox;
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot};

use crate::assets::Assets;
use crate::js::{
    Bundle, Control, Host, HostFetchRequest, HostFetchResponse, Job, JsError, MODULE_ROOT,
    heartbeat,
};

const MAIN_URL: &str = "file:///svelterust/__main.js";
const SINGLE_BUNDLE: &str = "ssr.js";
const DISPATCH: &str = "__svelterust_dispatch()";
const MAX_RANDOM_BYTES: usize = 65536;

const PRELUDE: &str = r#"
const core = Deno.core;
const ops = core.ops;
globalThis.__svelterust_host = {
	fetch: (request) => ops.op_svelterust_fetch(request),
	rust_call: (request_id, name, args) => ops.op_svelterust_rust_call(request_id, name, args),
	sleep: (ms) => ops.op_svelterust_sleep(ms),
	log: (level, message) => ops.op_svelterust_log(level, message),
	random_bytes: (n) => ops.op_svelterust_random_bytes(n),
	take_request_body: (id) => ops.op_svelterust_take_request_body(id),
	body_chunk: (id, bytes) => ops.op_svelterust_body_chunk(id, bytes),
	body_end: (id, error) => ops.op_svelterust_body_end(id, error ?? null),
	read_asset: (file) => ops.op_svelterust_read_asset(file),
	loopback: (request, body) => ops.op_svelterust_loopback(request, body ?? null),
	append_file: (path, bytes) => ops.op_svelterust_append_file(path, bytes),
};
globalThis.__svelterust_get_async_context = core.getAsyncContext;
globalThis.__svelterust_set_async_context = core.setAsyncContext;
globalThis.__svelterust_dispatch = () => {
	const [id, name, input] = ops.op_svelterust_take_job();
	let result;
	try {
		result = Promise.resolve(globalThis.__svelterust_exports[name](JSON.parse(input)));
	} catch (e) {
		result = Promise.reject(e);
	}
	result.then(
		(value) => ops.op_svelterust_reply(id, true, JSON.stringify(value) ?? 'null'),
		(e) => ops.op_svelterust_reply(id, false, e instanceof Error ? (e.stack || e.message) : String(e))
	);
};
"#;

const KIT_OPS: &str = "Object.defineProperty(globalThis, '__svelterust_ops', { value: ops });";

/// Libraries that find `Deno` take the engine for the Deno runtime.
const HIDE_DENO: &str = "delete globalThis.Deno;";

const KIT_PRELUDE: &str = include_str!("v8/kit.js");

/// Evaluated before the app's entry.
const KIT_GLOBALS_URL: &str = "svelterust:globals";
const KIT_GLOBALS: &str = "import { Buffer } from 'node:buffer';
import { setImmediate, clearImmediate } from 'node:timers';
Object.assign(globalThis, { Buffer, setImmediate, clearImmediate });
";

/// Modules that are not listed are empty, so the adapter's stand-ins replace them.
const NODE_MODULES: &[(&str, &str)] = &[
    ("assert", include_str!("v8/node/assert.js")),
    ("async_hooks", include_str!("v8/node/async_hooks.js")),
    ("buffer", include_str!("v8/node/buffer.js")),
    ("crypto", include_str!("v8/node/crypto.js")),
    ("events", include_str!("v8/node/events.js")),
    ("fs", include_str!("v8/node/fs.js")),
    ("fs/promises", include_str!("v8/node/fs_promises.js")),
    ("os", include_str!("v8/node/os.js")),
    ("path", include_str!("v8/node/path.js")),
    ("perf_hooks", include_str!("v8/node/perf_hooks.js")),
    ("process", include_str!("v8/node/process.js")),
    ("stream/web", include_str!("v8/node/stream_web.js")),
    ("string_decoder", include_str!("v8/node/string_decoder.js")),
    ("timers", include_str!("v8/node/timers.js")),
    ("tty", include_str!("v8/node/tty.js")),
    ("url", include_str!("v8/node/url.js")),
    ("util", include_str!("v8/node/util.js")),
];

struct HostHandle(Arc<dyn Host>);

#[derive(Default)]
struct Calls {
    queued: VecDeque<(u32, &'static str, String)>,
    replies: HashMap<u32, oneshot::Sender<Result<String, JsError>>>,
    next_id: u32,
}

fn host(state: &OpState) -> Arc<dyn Host> {
    state.borrow::<HostHandle>().0.clone()
}

#[op2]
#[serde]
fn op_svelterust_take_job(state: &mut OpState) -> (u32, String, String) {
    let calls = state.borrow_mut::<Calls>();
    let (id, name, input) = calls
        .queued
        .pop_front()
        .expect("a dispatch runs only for a queued call");
    (id, name.to_owned(), input)
}

#[op2(fast)]
fn op_svelterust_reply(state: &mut OpState, id: u32, ok: bool, #[string] value: String) {
    if let Some(reply) = state.borrow_mut::<Calls>().replies.remove(&id) {
        let _ = reply.send(if ok { Ok(value) } else { Err(JsError(value)) });
    }
}

#[op2]
#[serde]
async fn op_svelterust_fetch(
    state: Rc<RefCell<OpState>>,
    #[serde] request: HostFetchRequest,
) -> HostFetchResponse {
    let host = host(&state.borrow());
    host.fetch(request).await
}

#[op2]
#[string]
async fn op_svelterust_rust_call(
    state: Rc<RefCell<OpState>>,
    #[number] request_id: u64,
    #[string] name: String,
    #[string] args: String,
) -> String {
    let host = host(&state.borrow());
    host.rust_call(request_id, name, args).await
}

#[op2]
async fn op_svelterust_sleep(ms: f64) {
    tokio::time::sleep(Duration::from_millis(ms.max(0.0) as u64)).await;
}

#[op2(fast)]
fn op_svelterust_log(#[string] level: &str, #[string] message: &str) {
    match level {
        "error" => tracing::error!(target: "svelterust::js", "{message}"),
        "warn" => tracing::warn!(target: "svelterust::js", "{message}"),
        "debug" => tracing::debug!(target: "svelterust::js", "{message}"),
        "trace" => tracing::trace!(target: "svelterust::js", "{message}"),
        _ => tracing::info!(target: "svelterust::js", "{message}"),
    }
}

#[op2]
#[string]
fn op_svelterust_random_bytes(#[number] n: usize) -> String {
    let mut buf = vec![0u8; n.min(MAX_RANDOM_BYTES)];
    getrandom::fill(&mut buf).expect("OS randomness unavailable");
    base64::engine::general_purpose::STANDARD.encode(buf)
}

#[op2(fast)]
fn op_svelterust_fill_random(#[buffer] buf: &mut [u8]) {
    getrandom::fill(buf).expect("OS randomness unavailable");
}

#[op2]
#[serde]
fn op_svelterust_take_request_body(state: &mut OpState, #[number] id: u64) -> Option<ToJsBuffer> {
    host(state).take_request_body(id).map(ToJsBuffer::from)
}

#[op2(fast)]
fn op_svelterust_body_chunk(state: &mut OpState, #[number] id: u64, #[buffer] chunk: &[u8]) {
    host(state).body_chunk(id, chunk.to_vec());
}

#[op2]
fn op_svelterust_body_end(state: &mut OpState, #[number] id: u64, #[string] error: Option<String>) {
    host(state).body_end(id, error);
}

#[op2]
#[serde]
fn op_svelterust_read_asset(state: &mut OpState, #[string] path: &str) -> Option<ToJsBuffer> {
    host(state).read_asset(path).map(ToJsBuffer::from)
}

#[derive(Serialize)]
struct LoopbackReply {
    meta: String,
    body: ToJsBuffer,
}

#[op2]
#[serde]
async fn op_svelterust_loopback(
    state: Rc<RefCell<OpState>>,
    #[string] request: String,
    #[serde] body: Option<JsBuffer>,
) -> LoopbackReply {
    let host = host(&state.borrow());
    let (meta, body) = host.loopback(request, body.map(|b| b.to_vec())).await;
    LoopbackReply {
        meta,
        body: body.into(),
    }
}

#[op2]
#[string]
fn op_svelterust_append_file(#[string] path: &str, #[buffer] bytes: &[u8]) -> Option<String> {
    use std::io::Write as _;
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut f| f.write_all(bytes))
        .err()
        .map(|e| e.to_string())
}

#[derive(Deserialize)]
struct NetworkRequest {
    url: String,
    method: String,
    headers: Vec<(String, String)>,
}

#[derive(Serialize)]
struct NetworkReply {
    status: u16,
    headers: Vec<(String, String)>,
    body: ToJsBuffer,
    error: Option<String>,
}

#[op2]
#[serde]
async fn op_svelterust_network_fetch(
    #[serde] request: NetworkRequest,
    #[serde] body: Option<JsBuffer>,
) -> NetworkReply {
    let mut builder = http::Request::builder()
        .method(request.method.as_str())
        .uri(&request.url);
    for (k, v) in &request.headers {
        builder = builder.header(k, v);
    }
    let body = body.map(|b| Bytes::from(b.to_vec())).unwrap_or_default();
    let Ok(req) = builder.body(body) else {
        return NetworkReply {
            status: 0,
            headers: Vec::new(),
            body: Vec::new().into(),
            error: Some(format!("invalid request to {}", request.url)),
        };
    };
    let resp = crate::respond::external_fetch(req).await;
    let headers = resp
        .headers()
        .iter()
        .filter_map(|(k, v)| v.to_str().ok().map(|v| (k.to_string(), v.to_owned())))
        .collect();
    NetworkReply {
        status: resp.status().as_u16(),
        headers,
        body: resp.into_body().to_vec().into(),
        error: None,
    }
}

fn digest(algorithm: &str, data: &[u8]) -> Option<Vec<u8>> {
    use sha2::Digest as _;
    Some(match algorithm {
        "SHA-1" => sha1::Sha1::digest(data).to_vec(),
        "SHA-256" => sha2::Sha256::digest(data).to_vec(),
        "SHA-384" => sha2::Sha384::digest(data).to_vec(),
        "SHA-512" => sha2::Sha512::digest(data).to_vec(),
        _ => return None,
    })
}

/// HMAC pads keys to the block size.
fn block_size(algorithm: &str) -> usize {
    const SMALL_BLOCK: usize = 64;
    const LARGE_BLOCK: usize = 128;
    match algorithm {
        "SHA-384" | "SHA-512" => LARGE_BLOCK,
        _ => SMALL_BLOCK,
    }
}

#[op2]
#[buffer]
fn op_svelterust_digest(
    #[string] algorithm: &str,
    #[buffer] data: &[u8],
) -> Result<Vec<u8>, JsErrorBox> {
    digest(algorithm, data)
        .ok_or_else(|| JsErrorBox::type_error(format!("unsupported digest {algorithm}")))
}

#[op2]
#[buffer]
fn op_svelterust_hmac(
    #[string] algorithm: &str,
    #[buffer] key: &[u8],
    #[buffer] data: &[u8],
) -> Result<Vec<u8>, JsErrorBox> {
    const INNER_PAD: u8 = 0x36;
    const OUTER_PAD: u8 = 0x5c;
    let unsupported = || JsErrorBox::type_error(format!("unsupported digest {algorithm}"));
    let size = block_size(algorithm);
    let mut padded = if key.len() > size {
        digest(algorithm, key).ok_or_else(unsupported)?
    } else {
        key.to_vec()
    };
    padded.resize(size, 0);
    let mut inner: Vec<u8> = padded.iter().map(|b| b ^ INNER_PAD).collect();
    inner.extend_from_slice(data);
    let mut outer: Vec<u8> = padded.iter().map(|b| b ^ OUTER_PAD).collect();
    outer.extend(digest(algorithm, &inner).ok_or_else(unsupported)?);
    digest(algorithm, &outer).ok_or_else(unsupported)
}

/// Uses Node's names for the platform and architecture.
#[op2]
#[serde]
fn op_svelterust_process_info() -> (String, String, u32, String) {
    let platform = match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    };
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        "x86" => "ia32",
        other => other,
    };
    let cwd = std::env::current_dir()
        .map(|d| d.display().to_string())
        .unwrap_or_else(|_| "/".into());
    (platform.into(), arch.into(), std::process::id(), cwd)
}

#[derive(Serialize)]
struct FsError {
    code: &'static str,
    message: String,
}

impl From<std::io::Error> for FsError {
    fn from(e: std::io::Error) -> Self {
        use std::io::ErrorKind;
        let code = match e.kind() {
            ErrorKind::NotFound => "ENOENT",
            ErrorKind::PermissionDenied => "EACCES",
            ErrorKind::AlreadyExists => "EEXIST",
            ErrorKind::NotADirectory => "ENOTDIR",
            ErrorKind::IsADirectory => "EISDIR",
            ErrorKind::DirectoryNotEmpty => "ENOTEMPTY",
            _ => "EIO",
        };
        Self {
            code,
            message: e.to_string(),
        }
    }
}

#[derive(Serialize)]
struct FsRead {
    data: Option<ToJsBuffer>,
    error: Option<FsError>,
}

#[op2]
#[serde]
fn op_svelterust_fs_read(#[string] path: &str) -> FsRead {
    match std::fs::read(path) {
        Ok(data) => FsRead {
            data: Some(data.into()),
            error: None,
        },
        Err(e) => FsRead {
            data: None,
            error: Some(e.into()),
        },
    }
}

#[derive(Serialize)]
struct Stat {
    kind: &'static str,
    size: u64,
    mtime_ms: f64,
}

#[derive(Serialize)]
struct FsStat {
    stat: Option<Stat>,
    error: Option<FsError>,
}

#[op2]
#[serde]
fn op_svelterust_fs_stat(#[string] path: &str) -> FsStat {
    match std::fs::metadata(path) {
        Ok(m) => FsStat {
            stat: Some(Stat {
                kind: if m.is_dir() {
                    "dir"
                } else if m.is_file() {
                    "file"
                } else {
                    "other"
                },
                size: m.len(),
                mtime_ms: m
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs_f64() * 1000.0)
                    .unwrap_or(0.0),
            }),
            error: None,
        },
        Err(e) => FsStat {
            stat: None,
            error: Some(e.into()),
        },
    }
}

#[derive(Serialize)]
struct FsReaddir {
    names: Vec<String>,
    error: Option<FsError>,
}

#[op2]
#[serde]
fn op_svelterust_fs_readdir(#[string] path: &str) -> FsReaddir {
    let read = std::fs::read_dir(path).and_then(|entries| {
        entries
            .map(|e| e.map(|e| e.file_name().to_string_lossy().into_owned()))
            .collect::<Result<Vec<_>, _>>()
    });
    match read {
        Ok(mut names) => {
            names.sort();
            FsReaddir { names, error: None }
        }
        Err(e) => FsReaddir {
            names: Vec::new(),
            error: Some(e.into()),
        },
    }
}

#[op2]
#[serde]
fn op_svelterust_fs_write(
    #[string] path: &str,
    #[buffer] bytes: &[u8],
    append: bool,
) -> Option<FsError> {
    use std::io::Write as _;
    std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(append)
        .truncate(!append)
        .open(path)
        .and_then(|mut f| f.write_all(bytes))
        .err()
        .map(FsError::from)
}

#[op2]
#[serde]
fn op_svelterust_fs_mkdir(#[string] path: &str, recursive: bool) -> Option<FsError> {
    let made = if recursive {
        std::fs::create_dir_all(path)
    } else {
        std::fs::create_dir(path)
    };
    made.err().map(FsError::from)
}

#[op2]
#[serde]
fn op_svelterust_fs_remove(#[string] path: &str, recursive: bool, force: bool) -> Option<FsError> {
    let removed = match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() && recursive => std::fs::remove_dir_all(path),
        Ok(m) if m.is_dir() => std::fs::remove_dir(path),
        Ok(_) => std::fs::remove_file(path),
        Err(e) => Err(e),
    };
    match removed {
        Err(e) if force && e.kind() == std::io::ErrorKind::NotFound => None,
        other => other.err().map(FsError::from),
    }
}

#[op2]
#[serde]
fn op_svelterust_fs_rename(#[string] from: &str, #[string] to: &str) -> Option<FsError> {
    std::fs::rename(from, to).err().map(FsError::from)
}

#[op2]
#[serde]
fn op_svelterust_fs_copy(#[string] from: &str, #[string] to: &str) -> Option<FsError> {
    std::fs::copy(from, to).err().map(FsError::from)
}

#[derive(Serialize)]
struct FsPath {
    path: Option<String>,
    error: Option<FsError>,
}

#[op2]
#[serde]
fn op_svelterust_fs_realpath(#[string] path: &str) -> FsPath {
    match std::fs::canonicalize(path) {
        Ok(p) => FsPath {
            path: Some(p.display().to_string()),
            error: None,
        },
        Err(e) => FsPath {
            path: None,
            error: Some(e.into()),
        },
    }
}

deno_core::extension!(
    svelterust_host,
    ops = [
        op_svelterust_take_job,
        op_svelterust_reply,
        op_svelterust_fetch,
        op_svelterust_rust_call,
        op_svelterust_sleep,
        op_svelterust_log,
        op_svelterust_random_bytes,
        op_svelterust_fill_random,
        op_svelterust_take_request_body,
        op_svelterust_body_chunk,
        op_svelterust_body_end,
        op_svelterust_read_asset,
        op_svelterust_loopback,
        op_svelterust_append_file,
        op_svelterust_network_fetch,
        op_svelterust_digest,
        op_svelterust_hmac,
        op_svelterust_process_info,
        op_svelterust_fs_read,
        op_svelterust_fs_stat,
        op_svelterust_fs_readdir,
        op_svelterust_fs_write,
        op_svelterust_fs_mkdir,
        op_svelterust_fs_remove,
        op_svelterust_fs_rename,
        op_svelterust_fs_copy,
        op_svelterust_fs_realpath,
    ],
);

enum Sources {
    Single(Arc<str>),
    Build(Arc<dyn Assets>),
}

struct BundleLoader(Sources);

impl ModuleLoader for BundleLoader {
    fn resolve(
        &self,
        specifier: &str,
        referrer: &str,
        _kind: ResolutionKind,
    ) -> Result<ModuleSpecifier, JsErrorBox> {
        if specifier.starts_with("node:") || specifier == KIT_GLOBALS_URL {
            return ModuleSpecifier::parse(specifier).map_err(JsErrorBox::from_err);
        }
        deno_core::resolve_import(specifier, referrer).map_err(JsErrorBox::from_err)
    }

    fn load(
        &self,
        specifier: &ModuleSpecifier,
        _referrer: Option<&ModuleLoadReferrer>,
        _options: ModuleLoadOptions,
    ) -> ModuleLoadResponse {
        let code = match (&self.0, specifier.scheme()) {
            (Sources::Build(_), _) if specifier.as_str() == KIT_GLOBALS_URL => {
                Ok(KIT_GLOBALS.to_owned())
            }
            (Sources::Build(_), "node") => Ok(NODE_MODULES
                .iter()
                .find(|(name, _)| *name == specifier.path())
                .map(|(_, code)| (*code).to_owned())
                .unwrap_or_else(|| "export default {};\n".to_owned())),
            (Sources::Single(source), _)
                if specifier.as_str() == format!("{MODULE_ROOT}{SINGLE_BUNDLE}") =>
            {
                Ok(source.to_string())
            }
            // Module URLs percent-encode the file names, which the build stores as they are.
            (Sources::Build(assets), _) => specifier
                .as_str()
                .strip_prefix(MODULE_ROOT)
                .map(|path| percent_encoding::percent_decode_str(path).decode_utf8_lossy())
                .and_then(|path| assets.get(&path))
                .and_then(|asset| String::from_utf8(asset.data.into_owned()).ok())
                .ok_or(()),
            _ => Err(()),
        };
        ModuleLoadResponse::Sync(
            code.map(|code| {
                ModuleSource::new(
                    ModuleType::JavaScript,
                    ModuleSourceCode::String(code.into()),
                    specifier,
                    None,
                )
            })
            .map_err(|()| {
                JsErrorBox::generic(format!("{specifier} is not available in the V8 engine"))
            }),
        )
    }
}

async fn start(source: Bundle, env: &str, host: Arc<dyn Host>) -> Result<JsRuntime, JsError> {
    let (sources, entry) = match source {
        Bundle::Source(source) => (Sources::Single(source), SINGLE_BUNDLE.to_owned()),
        Bundle::Modules { assets, entry } => (Sources::Build(assets), entry),
    };
    let kit = matches!(sources, Sources::Build(_));
    let mut extensions = Vec::new();
    if kit {
        extensions.push(deno_webidl::deno_webidl::init());
        extensions.push(deno_web::deno_web::init(
            Arc::new(deno_web::BlobStore::default()),
            None,
            false,
            deno_web::InMemoryBroadcastChannel::default(),
        ));
    }
    extensions.push(svelterust_host::init());
    let mut runtime = JsRuntime::new(RuntimeOptions {
        module_loader: Some(Rc::new(BundleLoader(sources))),
        extensions,
        ..Default::default()
    });
    {
        let state = runtime.op_state();
        let mut state = state.borrow_mut();
        state.put(HostHandle(host));
        state.put(Calls::default());
    }
    let mut prelude = format!(
        "globalThis.__svelterust_env = {env};\nglobalThis.__svelterust_building = {};\n{PRELUDE}",
        crate::prerender::building()
    );
    if kit {
        prelude.push_str(KIT_OPS);
        prelude.push('\n');
        prelude.push_str(KIT_PRELUDE);
    }
    prelude.push('\n');
    prelude.push_str(HIDE_DENO);
    runtime
        .execute_script("svelterust:prelude", prelude)
        .map_err(|e| JsError(e.to_string()))?;
    let main = ModuleSpecifier::parse(MAIN_URL).expect("a valid URL");
    let globals = if kit {
        format!("import '{KIT_GLOBALS_URL}';\n")
    } else {
        String::new()
    };
    let main_code = format!(
        "{globals}import * as exports from '{MODULE_ROOT}{entry}';\nglobalThis.__svelterust_exports = exports;\n"
    );
    let id = runtime
        .load_main_es_module_from_code(&main, main_code)
        .await
        .map_err(|e| JsError(e.to_string()))?;
    // Timers that the modules start keep the loop busy, so this waits for the evaluation and not
    // for an idle loop.
    let evaluated = runtime.mod_evaluate(id);
    runtime
        .with_event_loop_future(Box::pin(evaluated), PollEventLoopOptions::default())
        .await
        .map_err(|e| JsError(e.to_string()))?;
    Ok(runtime)
}

fn dispatch(runtime: &mut JsRuntime, job: Job) {
    let Job::Call {
        export,
        input,
        reply,
    } = job
    else {
        return;
    };
    {
        let state = runtime.op_state();
        let mut state = state.borrow_mut();
        let calls = state.borrow_mut::<Calls>();
        let id = calls.next_id;
        calls.next_id = calls.next_id.wrapping_add(1);
        calls.queued.push_back((id, export, input));
        calls.replies.insert(id, reply);
    }
    if let Err(e) = runtime.execute_script("svelterust:dispatch", DISPATCH) {
        let state = runtime.op_state();
        let mut state = state.borrow_mut();
        let calls = state.borrow_mut::<Calls>();
        calls.queued.clear();
        for (_, reply) in calls.replies.drain() {
            let _ = reply.send(Err(JsError(e.to_string())));
        }
    }
}

fn fail_pending(runtime: &mut JsRuntime, message: &str) {
    let state = runtime.op_state();
    let mut state = state.borrow_mut();
    let calls = state.borrow_mut::<Calls>();
    calls.queued.clear();
    for (_, reply) in calls.replies.drain() {
        let _ = reply.send(Err(JsError(message.to_owned())));
    }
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
        let mut runtime = match start(source, &env, host).await {
            Ok(runtime) => runtime,
            Err(e) => {
                let _ = ready.send(Err(e));
                return;
            }
        };
        if let Some((export, input)) = init {
            let (reply, init_rx) = oneshot::channel();
            dispatch(
                &mut runtime,
                Job::Call {
                    export,
                    input,
                    reply,
                },
            );
            let wait = async move {
                init_rx
                    .await
                    .map_err(|_| JsError("the JavaScript engine dropped the init call".into()))?
            };
            if let Err(e) = runtime
                .with_event_loop_future(Box::pin(wait), PollEventLoopOptions::default())
                .await
            {
                let _ = ready.send(Err(e));
                return;
            }
        }
        let _ = ready.send(Ok(()));
        let _ = control
            .isolate
            .set(runtime.v8_isolate().thread_safe_handle());
        tokio::task::spawn_local(heartbeat(control.clone()));
        loop {
            let event_loop = poll_fn(|cx| {
                match runtime.poll_event_loop(cx, PollEventLoopOptions::default()) {
                    Poll::Ready(Err(e)) => Poll::Ready(e),
                    // An idle loop has nothing to wake it, so the next job polls it again.
                    Poll::Ready(Ok(())) | Poll::Pending => Poll::Pending,
                }
            });
            tokio::select! {
                job = rx.recv() => match job {
                    Some(Job::Stop) | None => break,
                    Some(job) => dispatch(&mut runtime, job),
                },
                e = event_loop => tracing::error!("the V8 event loop failed: {e}"),
            }
            if control.interrupt.swap(false, Ordering::Relaxed) {
                runtime.v8_isolate().cancel_terminate_execution();
                fail_pending(
                    &mut runtime,
                    "the script was interrupted after the render timeout",
                );
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::js::{HostFetchResponse, JsPool};
    use futures::future::BoxFuture;

    struct NoHost;

    impl Host for NoHost {
        fn fetch(&self, _: HostFetchRequest) -> BoxFuture<'static, HostFetchResponse> {
            unreachable!("the test bundle does not fetch")
        }
    }

    const BUNDLE: &str = r#"
        export function add([a, b]) { return a + b; }
        export async function later(ms) {
            await __svelterust_host.sleep(ms);
            return 'slept';
        }
        export function fail() { throw new Error('nope'); }
        export async function context(value) {
            __svelterust_set_async_context(value);
            await __svelterust_host.sleep(1);
            return __svelterust_get_async_context();
        }
        export function env() { return [__svelterust_env.NAME, typeof Deno]; }
    "#;

    async fn pool() -> JsPool {
        JsPool::start(
            Bundle::Source(BUNDLE.into()),
            1,
            serde_json::json!({ "NAME": "v8" }),
            Arc::new(NoHost),
            Duration::from_secs(5),
        )
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn calls_return_values_and_promises_as_json() {
        let pool = pool().await;
        assert_eq!(pool.call("add", "[2, 3]".into()).await.unwrap(), "5");
        assert_eq!(pool.call("later", "5".into()).await.unwrap(), "\"slept\"");
        assert_eq!(
            pool.call("env", "null".into()).await.unwrap(),
            "[\"v8\",\"undefined\"]"
        );
    }

    #[tokio::test]
    async fn a_throw_is_an_error_with_its_stack() {
        let err = pool().await.call("fail", "null".into()).await.unwrap_err();
        assert!(err.0.contains("Error: nope"), "{err}");
        assert!(err.0.contains("fail (file:///svelterust/ssr.js:"), "{err}");
    }

    #[tokio::test]
    async fn the_async_context_survives_await_and_stays_per_call() {
        let pool = pool().await;
        let (a, b) = tokio::join!(
            pool.call("context", "\"first\"".into()),
            pool.call("context", "\"second\"".into())
        );
        assert_eq!(a.unwrap(), "\"first\"");
        assert_eq!(b.unwrap(), "\"second\"");
    }

    const KIT_ENTRY: &str = r#"
        import path from 'node:path';
        import { Buffer } from 'node:buffer';
        import { createHash, createHmac } from 'node:crypto';
        import { EventEmitter } from 'node:events';
        import fs from 'node:fs';
        import { helper } from './lib/helper.js';
        import { encoded } from './lib/encöded.js';

        export async function web() {
            const url = new URL('/a b?x=1', 'http://example.com');
            const bytes = new TextEncoder().encode('hé');
            const digest = new Uint8Array(await crypto.subtle.digest('SHA-256', new TextEncoder().encode('abc')));
            const globals = [typeof Buffer, typeof setImmediate, typeof process, typeof queueMicrotask];
            return {
                url: url.href,
                bytes: [...bytes],
                text: new TextDecoder().decode(bytes),
                base64: btoa('hi'),
                digest: [...digest].map((b) => b.toString(16).padStart(2, '0')).join(''),
                aborted: (() => { const c = new AbortController(); c.abort(); return c.signal.aborted; })(),
                cloned: structuredClone({ d: [1, { e: 2 }] }),
                uuid: crypto.randomUUID().length,
                deno: typeof Deno,
                helper: helper(),
                encoded,
                meta: import.meta.url,
                globals,
            };
        }

        export function node([dir]) {
            const events = [];
            const emitter = new EventEmitter();
            emitter.once('x', (v) => events.push(v));
            emitter.emit('x', 1);
            emitter.emit('x', 2);
            const file = path.join(dir, 'sub', '..', 'note.txt');
            fs.writeFileSync(path.join(dir, 'old.txt'), 'written');
            fs.renameSync(path.join(dir, 'old.txt'), file);
            fs.mkdirSync(path.join(dir, 'a', 'b'), { recursive: true });
            fs.rmSync(path.join(dir, 'a'), { recursive: true });
            fs.rmSync(path.join(dir, 'missing'), { force: true });
            return {
                joined: path.join('/a/b', '../c', 'd.txt'),
                relative: path.relative('/a/b/c', '/a/d'),
                hex: Buffer.from('hi').toString('hex'),
                binary: (() => {
                    const b = Buffer.alloc(8);
                    b.writeUInt32BE(0xdeadbeef, 0);
                    b.writeUint16LE(0x0102, 4);
                    return [b.toString('hex'), b.readUInt32BE(0), b.readInt8(4), Buffer.from('ab', 'utf16le').toString('hex'), b.indexOf(Buffer.from([2, 1]))];
                })(),
                base64: Buffer.from('aGk=', 'base64').toString(),
                sha256: createHash('sha256').update('abc').digest('hex'),
                hmac: createHmac('sha256', 'key').update('The quick brown fox jumps over the lazy dog').digest('hex'),
                events,
                read: fs.readFileSync(file, 'utf8'),
                exists: [fs.existsSync(file), fs.existsSync(path.join(dir, 'missing')), fs.existsSync(path.join(dir, 'a'))],
                platform: typeof process.platform,
            };
        }

        setInterval(() => {}, 1000);

        export async function timers() {
            const start = performance.now();
            await new Promise((resolve) => setTimeout(resolve, 5));
            return performance.now() - start >= 4;
        }
    "#;

    async fn kit_pool(dir: &std::path::Path) -> JsPool {
        std::fs::create_dir_all(dir.join("server/lib")).unwrap();
        std::fs::write(dir.join("server/entry.js"), KIT_ENTRY).unwrap();
        std::fs::write(
            dir.join("server/lib/helper.js"),
            "export const helper = () => 'relative import';",
        )
        .unwrap();
        std::fs::write(
            dir.join("server/lib/enc\u{f6}ded.js"),
            "export const encoded = 'encoded name';",
        )
        .unwrap();
        JsPool::start(
            Bundle::Modules {
                assets: Arc::new(crate::assets::Directory(dir.to_path_buf())),
                entry: "server/entry.js".into(),
            },
            1,
            serde_json::json!({}),
            Arc::new(NoHost),
            Duration::from_secs(5),
        )
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn kit_bundles_get_the_web_apis() {
        let dir = tempfile::tempdir().unwrap();
        let pool = kit_pool(dir.path()).await;
        let out: serde_json::Value =
            serde_json::from_str(&pool.call("web", "null".into()).await.unwrap()).unwrap();
        assert_eq!(out["url"], "http://example.com/a%20b?x=1");
        assert_eq!(out["bytes"], serde_json::json!([104, 195, 169]));
        assert_eq!(out["text"], "hé");
        assert_eq!(out["base64"], "aGk=");
        assert_eq!(
            out["digest"],
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(out["aborted"], true);
        assert_eq!(out["cloned"], serde_json::json!({ "d": [1, { "e": 2 }] }));
        assert_eq!(out["uuid"], 36);
        assert_eq!(out["deno"], "undefined");
        assert_eq!(out["helper"], "relative import");
        assert_eq!(out["encoded"], "encoded name");
        assert_eq!(out["meta"], "file:///svelterust/server/entry.js");
        assert_eq!(
            out["globals"],
            serde_json::json!(["function", "function", "object", "function"])
        );
        assert_eq!(pool.call("timers", "null".into()).await.unwrap(), "true");
    }

    #[tokio::test]
    async fn kit_bundles_get_node_modules() {
        let dir = tempfile::tempdir().unwrap();
        let pool = kit_pool(dir.path()).await;
        let arg = serde_json::json!([dir.path()]).to_string();
        let out: serde_json::Value =
            serde_json::from_str(&pool.call("node", arg).await.unwrap()).unwrap();
        assert_eq!(out["joined"], "/a/c/d.txt");
        assert_eq!(out["relative"], "../../d");
        assert_eq!(out["hex"], "6869");
        assert_eq!(
            out["binary"],
            serde_json::json!(["deadbeef02010000", 3735928559u32, 2, "61006200", 4])
        );
        assert_eq!(out["base64"], "hi");
        assert_eq!(
            out["sha256"],
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            out["hmac"],
            "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8"
        );
        assert_eq!(out["events"], serde_json::json!([1]));
        assert_eq!(out["read"], "written");
        assert_eq!(out["exists"], serde_json::json!([true, false, false]));
        assert_eq!(out["platform"], "string");
        assert_eq!(
            std::fs::read_to_string(dir.path().join("note.txt")).unwrap(),
            "written"
        );
    }
}
