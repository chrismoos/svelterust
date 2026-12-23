//! A pool of JavaScript engines, with one thread each. A build without an engine has an empty
//! pool.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use futures::future::BoxFuture;
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot};

#[derive(Clone)]
pub(crate) enum Bundle {
    Source(Arc<str>),
    /// Named by `file:` URLs, so that `import.meta.url` works as it does on disk.
    Modules {
        assets: Arc<dyn crate::assets::Assets>,
        entry: String,
    },
}

pub(crate) const MODULE_ROOT: &str = "file:///svelterust/";

const ENGINE_STACK: usize = 16 * 1024 * 1024;

pub(crate) const HAS_ENGINE: bool = cfg!(any(feature = "v8", feature = "quickjs"));

pub(crate) const NO_ENGINE: &str =
    "this build has no JavaScript engine. Enable the `quickjs` or `v8` feature of svelterust.";

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct HostFetchRequest {
    pub(crate) request_id: u64,
    pub(crate) url: String,
    pub(crate) method: String,
    pub(crate) headers: Vec<(String, String)>,
    /// Base64.
    pub(crate) body: Option<String>,
    #[serde(default)]
    pub(crate) credentials: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct HostFetchResponse {
    pub(crate) status: u16,
    pub(crate) status_text: String,
    pub(crate) headers: Vec<(String, String)>,
    /// Base64.
    pub(crate) body: String,
    pub(crate) inline: bool,
    pub(crate) inline_headers: serde_json::Map<String, serde_json::Value>,
}

pub(crate) trait Host: Send + Sync + 'static {
    fn fetch(&self, request: HostFetchRequest) -> BoxFuture<'static, HostFetchResponse>;

    fn read_asset(&self, _path: &str) -> Option<Vec<u8>> {
        None
    }

    fn body_chunk(&self, _id: u64, _chunk: Vec<u8>) {}

    fn body_end(&self, _id: u64, _error: Option<String>) {}

    /// A request to the app's own origin, answered without a network round trip.
    fn loopback(
        &self,
        _request: String,
        _body: Option<Vec<u8>>,
    ) -> BoxFuture<'static, (String, Vec<u8>)> {
        Box::pin(async {
            (
                serde_json::json!({ "error": "loopback is not available" }).to_string(),
                Vec::new(),
            )
        })
    }

    /// Returns the body only once.
    fn take_request_body(&self, _id: u64) -> Option<Vec<u8>> {
        None
    }

    /// Answers `{"value": ...}` or `{"error": "..."}`.
    fn rust_call(
        &self,
        _request_id: u64,
        name: String,
        _args: String,
    ) -> BoxFuture<'static, String> {
        Box::pin(async move {
            serde_json::json!({ "error": format!("no Rust function named {name}") }).to_string()
        })
    }
}

#[derive(Debug, Clone)]
pub(crate) struct JsError(pub(crate) String);

impl std::fmt::Display for JsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for JsError {}

pub(crate) enum Job {
    Call {
        export: &'static str,
        input: String,
        reply: oneshot::Sender<Result<String, JsError>>,
    },
    Stop,
}

const HEARTBEAT: Duration = Duration::from_millis(100);

/// An engine without a heartbeat for this long counts as stuck in a script.
const STALL: Duration = Duration::from_secs(1);

pub(crate) struct Control {
    epoch: Instant,
    /// Milliseconds since `epoch`.
    heartbeat: AtomicU64,
    /// Set by the pool and cleared by the engine.
    pub(crate) interrupt: AtomicBool,
    #[cfg(feature = "v8")]
    pub(crate) isolate: std::sync::OnceLock<deno_core::v8::IsolateHandle>,
}

impl Control {
    fn new() -> Self {
        Self {
            epoch: Instant::now(),
            heartbeat: AtomicU64::new(0),
            interrupt: AtomicBool::new(false),
            #[cfg(feature = "v8")]
            isolate: std::sync::OnceLock::new(),
        }
    }

    pub(crate) fn beat(&self) {
        let now = self.epoch.elapsed().as_millis() as u64;
        self.heartbeat.store(now, Ordering::Relaxed);
    }

    fn stalled(&self) -> bool {
        let last = Duration::from_millis(self.heartbeat.load(Ordering::Relaxed));
        self.epoch.elapsed().saturating_sub(last) > STALL
    }

    fn interrupt(&self) {
        self.interrupt.store(true, Ordering::Relaxed);
        #[cfg(feature = "v8")]
        if let Some(isolate) = self.isolate.get() {
            isolate.terminate_execution();
        }
    }
}

/// Stops reporting while a script blocks the event loop.
pub(crate) async fn heartbeat(control: Arc<Control>) {
    loop {
        control.beat();
        tokio::time::sleep(HEARTBEAT).await;
    }
}

struct Worker {
    tx: mpsc::UnboundedSender<Job>,
    in_flight: Arc<AtomicUsize>,
    control: Arc<Control>,
    interrupted: std::sync::Mutex<Option<Instant>>,
    thread: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
}

struct Spawn {
    source: Bundle,
    env: Arc<String>,
    host: Arc<dyn Host>,
    /// Replayed on replacement engines.
    init: RwLock<Option<(&'static str, String)>>,
}

pub(crate) struct JsPool {
    workers: Vec<RwLock<Arc<Worker>>>,
    timeout: Duration,
    spawn: Option<Spawn>,
}

impl JsPool {
    pub(crate) fn empty() -> Self {
        Self {
            workers: Vec::new(),
            timeout: Duration::ZERO,
            spawn: None,
        }
    }

    pub(crate) async fn start(
        source: Bundle,
        size: usize,
        env: serde_json::Value,
        host: Arc<dyn Host>,
        timeout: Duration,
    ) -> Result<Self, JsError> {
        let spawn = Spawn {
            source,
            env: Arc::new(env.to_string()),
            host,
            init: RwLock::new(None),
        };
        let mut workers = Vec::with_capacity(size);
        let mut ready = Vec::with_capacity(size);
        for n in 0..size.max(1) {
            let (worker, ready_rx) = spawn_worker(&spawn, n)?;
            workers.push(RwLock::new(Arc::new(worker)));
            ready.push(ready_rx);
        }
        for r in ready {
            r.await.map_err(|_| {
                JsError("a JavaScript engine thread exited during startup".into())
            })??;
        }
        Ok(Self {
            workers,
            timeout,
            spawn: Some(spawn),
        })
    }

    pub(crate) async fn stop(&self) {
        let mut threads = Vec::with_capacity(self.workers.len());
        for worker in &self.workers {
            let worker = worker.read().unwrap().clone();
            let _ = worker.tx.send(Job::Stop);
            if let Some(thread) = worker.thread.lock().unwrap().take() {
                threads.push(thread);
            }
        }
        let _ = tokio::task::spawn_blocking(move || {
            for thread in threads {
                let _ = thread.join();
            }
        })
        .await;
    }

    pub(crate) async fn call_all(
        &self,
        export: &'static str,
        input: String,
    ) -> Result<(), JsError> {
        if let Some(spawn) = &self.spawn {
            *spawn.init.write().unwrap() = Some((export, input.clone()));
        }
        let mut replies = Vec::with_capacity(self.workers.len());
        for worker in &self.workers {
            let (reply, rx) = oneshot::channel();
            worker
                .read()
                .unwrap()
                .tx
                .send(Job::Call {
                    export,
                    input: input.clone(),
                    reply,
                })
                .map_err(|_| JsError("the JavaScript engine thread has stopped".into()))?;
            replies.push(rx);
        }
        for rx in replies {
            rx.await
                .map_err(|_| JsError("the JavaScript engine dropped the request".into()))??;
        }
        Ok(())
    }

    /// Skips engines that are stuck in a script. A timeout interrupts a stuck engine, and replaces
    /// it if the interrupt does not free it.
    pub(crate) async fn call(
        &self,
        export: &'static str,
        input: String,
    ) -> Result<String, JsError> {
        let workers: Vec<(usize, Arc<Worker>)> = self
            .workers
            .iter()
            .enumerate()
            .map(|(n, w)| (n, w.read().unwrap().clone()))
            .collect();
        let Some((slot, worker)) = workers
            .iter()
            .min_by_key(|(_, w)| (w.control.stalled(), w.in_flight.load(Ordering::Relaxed)))
            .cloned()
        else {
            return Err(JsError(NO_ENGINE.into()));
        };
        worker.in_flight.fetch_add(1, Ordering::Relaxed);
        let (reply, rx) = oneshot::channel();
        let result = async {
            worker
                .tx
                .send(Job::Call {
                    export,
                    input,
                    reply,
                })
                .map_err(|_| JsError("the JavaScript engine thread has stopped".into()))?;
            match tokio::time::timeout(self.timeout, rx).await {
                Ok(Ok(r)) => r,
                Ok(Err(_)) => Err(JsError("the JavaScript engine dropped the request".into())),
                Err(_) => {
                    self.timed_out(slot, &worker);
                    Err(JsError(format!(
                        "server rendering took longer than {:?}",
                        self.timeout
                    )))
                }
            }
        }
        .await;
        worker.in_flight.fetch_sub(1, Ordering::Relaxed);
        result
    }

    fn timed_out(&self, slot: usize, worker: &Arc<Worker>) {
        if !worker.control.stalled() {
            *worker.interrupted.lock().unwrap() = None;
            return;
        }
        let mut interrupted = worker.interrupted.lock().unwrap();
        match *interrupted {
            None => {
                tracing::warn!("a JavaScript engine is stuck in a script, interrupting it");
                worker.control.interrupt();
                *interrupted = Some(Instant::now());
            }
            Some(at) if at.elapsed() >= self.timeout => {
                drop(interrupted);
                self.replace(slot, worker);
            }
            Some(_) => {}
        }
    }

    /// Detaches the old thread, because joining a stuck one would block `stop`.
    fn replace(&self, slot: usize, old: &Arc<Worker>) {
        let Some(spawn) = &self.spawn else {
            return;
        };
        let mut current = self.workers[slot].write().unwrap();
        if !Arc::ptr_eq(&current, old) {
            return;
        }
        match spawn_worker(spawn, slot) {
            Ok((worker, _ready)) => {
                tracing::warn!("replacing a JavaScript engine that an interrupt did not free");
                let _ = old.tx.send(Job::Stop);
                *current = Arc::new(worker);
            }
            Err(e) => tracing::error!("cannot replace a stuck JavaScript engine: {e}"),
        }
    }
}

type Spawned = (Worker, oneshot::Receiver<Result<(), JsError>>);

fn spawn_worker(spawn: &Spawn, n: usize) -> Result<Spawned, JsError> {
    let (tx, rx) = mpsc::unbounded_channel();
    let (ready_tx, ready_rx) = oneshot::channel();
    let control = Arc::new(Control::new());
    let (source, env, host, init, thread_control) = (
        spawn.source.clone(),
        spawn.env.clone(),
        spawn.host.clone(),
        spawn.init.read().unwrap().clone(),
        control.clone(),
    );
    let thread = std::thread::Builder::new()
        .name(format!("svelterust-js-{n}"))
        .stack_size(ENGINE_STACK)
        .spawn(move || run_worker(source, env, host, init, rx, ready_tx, thread_control))
        .map_err(|e| JsError(format!("cannot start a JavaScript engine thread: {e}")))?;
    let worker = Worker {
        tx,
        in_flight: Arc::new(AtomicUsize::new(0)),
        control,
        interrupted: std::sync::Mutex::new(None),
        thread: std::sync::Mutex::new(Some(thread)),
    };
    Ok((worker, ready_rx))
}

fn run_worker(
    source: Bundle,
    env: Arc<String>,
    host: Arc<dyn Host>,
    init: Option<(&'static str, String)>,
    rx: mpsc::UnboundedReceiver<Job>,
    ready: oneshot::Sender<Result<(), JsError>>,
    control: Arc<Control>,
) {
    #[cfg(all(feature = "v8", feature = "quickjs"))]
    if std::env::var("SVELTERUST_ENGINE").as_deref() == Ok("quickjs") {
        return crate::js_quickjs::run_worker(source, env, host, init, rx, ready, control);
    }
    #[cfg(feature = "v8")]
    crate::js_v8::run_worker(source, env, host, init, rx, ready, control);
    #[cfg(all(feature = "quickjs", not(feature = "v8")))]
    crate::js_quickjs::run_worker(source, env, host, init, rx, ready, control);
    #[cfg(not(any(feature = "v8", feature = "quickjs")))]
    {
        let _ = (source, env, host, init, rx, control);
        let _ = ready.send(Err(JsError(NO_ENGINE.into())));
    }
}

#[cfg(all(test, any(feature = "v8", feature = "quickjs")))]
mod tests {
    use super::*;

    struct NoHost;

    impl Host for NoHost {
        fn fetch(&self, _: HostFetchRequest) -> BoxFuture<'static, HostFetchResponse> {
            unreachable!("the test bundle does not fetch")
        }
    }

    const BUNDLE: &str = r#"
        let greeting = 'uninitialized';
        export async function init(value) { greeting = value; return null; }
        export function greet() { return greeting; }
        export function spin() { for (;;) {} }
        export function add([a, b]) { return a + b; }
    "#;

    #[tokio::test]
    async fn a_script_stuck_past_the_timeout_is_interrupted_and_the_engine_recovers() {
        let pool = JsPool::start(
            Bundle::Source(BUNDLE.into()),
            1,
            serde_json::json!({}),
            Arc::new(NoHost),
            STALL * 2,
        )
        .await
        .unwrap();
        let err = pool.call("spin", "null".into()).await.unwrap_err();
        assert!(err.0.contains("took longer"), "{err}");
        let mut answer = Err(JsError(String::new()));
        for _ in 0..20 {
            answer = pool.call("add", "[1, 2]".into()).await;
            if answer.is_ok() {
                break;
            }
            tokio::time::sleep(HEARTBEAT).await;
        }
        assert_eq!(answer.unwrap(), "3");
        pool.stop().await;
    }

    #[tokio::test]
    async fn replacement_engines_rerun_init_and_stop_does_not_wait_for_old_threads() {
        let pool = JsPool::start(
            Bundle::Source(BUNDLE.into()),
            1,
            serde_json::json!({}),
            Arc::new(NoHost),
            Duration::from_secs(5),
        )
        .await
        .unwrap();
        pool.call_all("init", "\"ready\"".into()).await.unwrap();
        assert_eq!(
            pool.call("greet", "null".into()).await.unwrap(),
            "\"ready\""
        );

        let old = pool.workers[0].read().unwrap().clone();
        pool.replace(0, &old);

        assert_eq!(
            pool.call("greet", "null".into()).await.unwrap(),
            "\"ready\""
        );
        tokio::time::timeout(Duration::from_secs(5), pool.stop())
            .await
            .expect("stop does not block on replaced threads");
    }
}
