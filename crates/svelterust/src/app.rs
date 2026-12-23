use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, RwLock, Weak};
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::Request;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::assets::{Assets, fnv};
use crate::bindings::{Bindings, PageOptions};
use crate::error::Error;
use crate::functions::{Functions, RustFunction, TYPES_FILE};
use crate::handler::ErasedLoad;
use crate::js::{JsError, JsPool};
use crate::manifest::{Manifest, NodeKind, Route};

const DEV_POLL: Duration = Duration::from_millis(250);

/// How the inline scripts of a page are allowed by the `Content-Security-Policy`, like
/// SvelteKit's `csp.mode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CspMode {
    /// A fresh nonce per request, on every inline script.
    Nonce,
    /// The SHA-256 hash of every inline script. Streamed values are awaited before the page is
    /// sent, so their scripts can be hashed too.
    Hash,
}

#[derive(Clone)]
pub(crate) struct Config {
    pub(crate) origin: Option<String>,
    pub(crate) js_workers: usize,
    pub(crate) render_timeout: Duration,
    pub(crate) check_origin: bool,
    pub(crate) prerender_on_start: bool,
    pub(crate) csp: Option<String>,
    pub(crate) csp_mode: CspMode,
    pub(crate) dev: bool,
    pub(crate) vite: Option<String>,
}

/// A SvelteRust application: the generated route bindings, the Vite build output and your state.
///
/// ```ignore
/// svelterust::routes!();
///
/// #[tokio::main]
/// async fn main() {
///     svelterust::App::new(bindings(), svelterust::assets!())
///         .run()
///         .await;
/// }
/// ```
pub struct App {
    bindings: Bindings,
    assets: Arc<dyn Assets>,
    state: http::Extensions,
    config: Config,
    functions: Functions,
}

impl App {
    pub fn new(bindings: Bindings, assets: impl Assets) -> Self {
        Self {
            bindings,
            assets: Arc::new(assets),
            state: http::Extensions::new(),
            functions: Functions::new(),
            config: Config {
                origin: std::env::var("ORIGIN").ok().filter(|s| !s.is_empty()),
                js_workers: std::env::var("SVELTERUST_JS_WORKERS")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or_else(|| {
                        std::thread::available_parallelism()
                            .map(|n| n.get().min(8))
                            .unwrap_or(2)
                    }),
                render_timeout: Duration::from_secs(30),
                check_origin: true,
                prerender_on_start: false,
                csp: None,
                csp_mode: CspMode::Nonce,
                dev: cfg!(debug_assertions)
                    && std::env::var("SVELTERUST_DEV").as_deref() == Ok("1"),
                vite: std::env::var("SVELTERUST_VITE")
                    .ok()
                    .filter(|v| cfg!(debug_assertions) && !v.is_empty()),
            },
        }
    }

    /// Registers application state, readable with the [`State`](crate::State) extractor (or
    /// `axum::Extension`) in every load, action, endpoint and hook.
    pub fn state<T: Clone + Send + Sync + 'static>(mut self, value: T) -> Self {
        self.state.insert(value);
        self
    }

    /// The public origin, such as `https://example.com`. Defaults to the `ORIGIN` environment
    /// variable, then to the request's `Host` header over `http`.
    pub fn origin(mut self, origin: impl Into<String>) -> Self {
        self.config.origin = Some(origin.into());
        self
    }

    /// How many JavaScript engines render pages. Defaults to the number of CPUs, at most 8, or
    /// `SVELTERUST_JS_WORKERS`.
    pub fn js_workers(mut self, n: usize) -> Self {
        self.config.js_workers = n.max(1);
        self
    }

    /// How long one server render, including its universal loads, may take. The default is 30
    /// seconds.
    pub fn render_timeout(mut self, timeout: Duration) -> Self {
        self.config.render_timeout = timeout;
        self
    }

    /// Rejects cross-site form submissions, like SvelteKit's `csrf.checkOrigin`. On by default.
    pub fn check_origin(mut self, check: bool) -> Self {
        self.config.check_origin = check;
        self
    }

    /// Renders every prerenderable page when the server starts instead of on first request.
    pub fn prerender_on_start(mut self, enabled: bool) -> Self {
        self.config.prerender_on_start = enabled;
        self
    }

    /// Chooses how `'nonce'` in the [`csp`](Self::csp) policy is filled in. Prerendered pages
    /// always use hashes, because one cached nonce would be shared by every visitor.
    pub fn csp_mode(mut self, mode: CspMode) -> Self {
        self.config.csp_mode = mode;
        self
    }

    /// Sends a `Content-Security-Policy` header. Every `'nonce'` in the policy is replaced with a
    /// new nonce for each request.
    pub fn csp(mut self, policy: impl Into<String>) -> Self {
        self.config.csp = Some(policy.into());
        self
    }

    /// Registers a Rust function that `*.remote.ts` files and other server JavaScript can call as
    /// `await rust.<name>(args)`, with `rust` from the generated `#lib/rust.server.ts`. An `Err`
    /// rejects the call.
    pub fn function<F, Fut, A, R>(mut self, name: impl Into<String>, f: F) -> Self
    where
        F: Fn(A) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<R, Error>> + Send + 'static,
        A: DeserializeOwned + ts_rs::TS + Send + 'static,
        R: Serialize + ts_rs::TS + 'static,
    {
        self.functions.register(name.into(), f);
        self
    }

    /// The route bindings, for tooling such as type generation.
    pub fn bindings(&self) -> &Bindings {
        &self.bindings
    }

    /// Writes the TypeScript types to `.svelterust/types` in `root`, and `src/lib/rust.server.ts`
    /// when [functions](Self::function) are registered. [`run`](Self::run) does this in debug
    /// builds.
    pub fn codegen(&self, root: impl Into<PathBuf>) -> std::io::Result<Vec<PathBuf>> {
        let root = root.into();
        let mut written = crate::codegen::write(&self.bindings, &root)?;
        if !self.functions.is_empty() {
            self.functions.write(&root.join(TYPES_FILE))?;
            written.push(PathBuf::from(TYPES_FILE));
        }
        Ok(written)
    }

    /// Loads the build output, starts the JavaScript engines and runs the `init` hook.
    pub async fn start(self) -> Result<Server, StartError> {
        Server::start(self).await
    }

    /// Starts the app and returns a router that serves all of it, to nest in a larger axum
    /// application.
    pub async fn into_router(self) -> Result<Router, StartError> {
        Ok(self.start().await?.router())
    }

    /// Serves the app on `addr` until the process receives Ctrl-C or SIGTERM.
    pub async fn serve(self, addr: SocketAddr) -> Result<(), StartError> {
        self.serve_with_shutdown(addr, shutdown_signal()).await
    }

    /// Serves the app on `addr` until `shutdown` completes. Does not install signal handlers.
    pub async fn serve_with_shutdown(
        self,
        addr: SocketAddr,
        shutdown: impl Future<Output = ()> + Send + 'static,
    ) -> Result<(), StartError> {
        let prerender = self.config.prerender_on_start;
        let server = Server::start(self).await?;
        let listener = tokio::net::TcpListener::bind(addr)
            .await
            .map_err(|e| StartError(format!("cannot listen on {addr}: {e}")))?;
        tracing::info!(
            "listening on http://{}",
            listener
                .local_addr()
                .map(|a| a.to_string())
                .unwrap_or_default()
        );
        if prerender {
            let s = server.clone();
            tokio::spawn(async move { s.prerender().await });
        }
        let served = axum::serve(
            listener,
            with_body_limit(server.router()).into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(server.stop_after(shutdown))
        .await
        .map_err(|e| StartError(e.to_string()));
        server.shutdown().await;
        served
    }

    /// Serves the app on a Unix socket until the process receives Ctrl-C or SIGTERM, like
    /// adapter-node's `SOCKET_PATH`.
    #[cfg(unix)]
    pub async fn serve_unix(self, path: impl AsRef<std::path::Path>) -> Result<(), StartError> {
        self.serve_unix_with_shutdown(path, shutdown_signal()).await
    }

    /// [`serve_with_shutdown`](Self::serve_with_shutdown) on a Unix socket.
    #[cfg(unix)]
    pub async fn serve_unix_with_shutdown(
        self,
        path: impl AsRef<std::path::Path>,
        shutdown: impl Future<Output = ()> + Send + 'static,
    ) -> Result<(), StartError> {
        let path = path.as_ref();
        let _ = std::fs::remove_file(path);
        let server = Server::start(self).await?;
        let listener = tokio::net::UnixListener::bind(path)
            .map_err(|e| StartError(format!("cannot listen on {}: {e}", path.display())))?;
        tracing::info!("listening on {}", path.display());
        let served = axum::serve(
            listener,
            with_body_limit(server.router()).into_make_service(),
        )
        .with_graceful_shutdown(server.stop_after(shutdown))
        .await
        .map_err(|e| StartError(e.to_string()));
        server.shutdown().await;
        served
    }

    /// The entry point for `main`. `codegen [DIR]` writes the TypeScript types. Any other command
    /// serves the app on `HOST`:`PORT`, which is `127.0.0.1:3000` by default.
    pub async fn run(self) {
        init_tracing();
        if cfg!(debug_assertions) {
            crate::env::load_dotenv(&project_root(), "development");
        }
        let args: Vec<String> = std::env::args().skip(1).collect();
        if args.first().map(String::as_str) == Some("codegen") {
            let root = args.get(1).map(PathBuf::from).unwrap_or_else(project_root);
            match self.codegen(&root) {
                Ok(files) => println!(
                    "svelterust: wrote {} files under {}",
                    files.len(),
                    root.join(".svelterust/types").display()
                ),
                Err(e) => {
                    eprintln!("svelterust: type generation failed: {e}");
                    std::process::exit(1);
                }
            }
            return;
        }
        if args.first().map(String::as_str) == Some("export") {
            let Some(out) = args.get(1).map(PathBuf::from) else {
                eprintln!("svelterust: usage: export DIR [--fallback FILE]");
                std::process::exit(2);
            };
            let fallback = args
                .iter()
                .position(|a| a == "--fallback")
                .and_then(|i| args.get(i + 1))
                .cloned();
            let build = std::env::var_os("SVELTERUST_BUILD_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| project_root().join("build"));
            crate::prerender::set_building(true);
            let server = match self.start().await {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("svelterust: {e}");
                    std::process::exit(1);
                }
            };
            server.prerender().await;
            match crate::prerender::export(
                &server,
                &build.join("client"),
                &out,
                fallback.as_deref(),
            ) {
                Ok(n) => println!(
                    "svelterust: wrote a static site with {n} pages into {}",
                    out.display()
                ),
                Err(e) => {
                    eprintln!("svelterust: {e}");
                    std::process::exit(1);
                }
            }
            return;
        }
        if args.first().map(String::as_str) == Some("prerender") {
            let dir = args
                .get(1)
                .map(PathBuf::from)
                .unwrap_or_else(|| project_root().join("build"));
            crate::prerender::set_building(true);
            let server = match self.start().await {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("svelterust: {e}");
                    std::process::exit(1);
                }
            };
            server.prerender().await;
            match crate::prerender::write(&server, &dir) {
                Ok(n) => println!(
                    "svelterust: prerendered {n} responses into {}",
                    dir.join(crate::prerender::DIR).display()
                ),
                Err(e) => {
                    eprintln!("svelterust: writing prerendered pages failed: {e}");
                    std::process::exit(1);
                }
            }
            return;
        }
        if cfg!(debug_assertions)
            && let Err(e) = self.codegen(project_root())
        {
            tracing::warn!("type generation failed: {e}");
        }
        #[cfg(unix)]
        if let Some(path) = crate::env::var("SOCKET_PATH").filter(|p| !p.is_empty()) {
            if let Err(e) = self.serve_unix(PathBuf::from(path)).await {
                eprintln!("svelterust: {e}");
                std::process::exit(1);
            }
            return;
        }
        let host = crate::env::var("HOST").unwrap_or_else(|| "127.0.0.1".into());
        let port: u16 = crate::env::var("PORT")
            .and_then(|p| p.parse().ok())
            .unwrap_or(3000);
        let addr: SocketAddr = match format!("{host}:{port}").parse() {
            Ok(a) => a,
            Err(e) => {
                eprintln!("svelterust: invalid HOST/PORT: {e}");
                std::process::exit(1);
            }
        };
        if let Err(e) = self.serve(addr).await {
            eprintln!("svelterust: {e}");
            std::process::exit(1);
        }
    }
}

/// `BODY_SIZE_LIMIT` works as in adapter-node: bytes with an optional `K`, `M` or `G` suffix, or
/// `Infinity`.
pub(crate) fn with_body_limit(router: Router) -> Router {
    match body_size_limit() {
        None => router.layer(axum::extract::DefaultBodyLimit::disable()),
        Some(n) => router.layer(axum::extract::DefaultBodyLimit::max(n)),
    }
}

pub(crate) fn body_size_limit() -> Option<usize> {
    match crate::env::var("BODY_SIZE_LIMIT")
        .as_deref()
        .map(parse_size)
    {
        Some(Some(limit)) => limit,
        Some(None) => {
            tracing::warn!("BODY_SIZE_LIMIT is not a size, ignoring it");
            Some(DEFAULT_BODY_LIMIT)
        }
        None => Some(DEFAULT_BODY_LIMIT),
    }
}

/// Matches axum's own default.
const DEFAULT_BODY_LIMIT: usize = 2 * 1024 * 1024;

fn parse_size(value: &str) -> Option<Option<usize>> {
    let value = value.trim();
    if value.eq_ignore_ascii_case("infinity") {
        return Some(None);
    }
    let (number, multiplier) = match value.chars().last()?.to_ascii_uppercase() {
        'K' => (&value[..value.len() - 1], 1024),
        'M' => (&value[..value.len() - 1], 1024 * 1024),
        'G' => (&value[..value.len() - 1], 1024 * 1024 * 1024),
        _ => (value, 1),
    };
    number
        .trim()
        .parse::<usize>()
        .ok()
        .map(|n| Some(n * multiplier))
}

pub(crate) fn project_root() -> PathBuf {
    std::env::var_os("SVELTERUST_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

pub(crate) fn init_tracing() {
    use tracing_subscriber::EnvFilter;
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .try_init();
}

pub(crate) async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}

/// Why the server could not start.
#[derive(Debug)]
pub struct StartError(pub String);

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for StartError {}

pub(crate) struct Runtime {
    pub(crate) manifest: Manifest,
    pub(crate) routes: Vec<Route>,
    pub(crate) pool: JsPool,
    pub(crate) node_loads: Vec<Option<ErasedLoad>>,
    pub(crate) node_options: Vec<PageOptions>,
    pub(crate) node_entries: Vec<bool>,
    pub(crate) env: BTreeMap<String, String>,
    pub(crate) manifest_hash: u64,
}

pub(crate) struct Inner {
    pub(crate) bindings: Bindings,
    pub(crate) assets: Arc<dyn Assets>,
    pub(crate) state: http::Extensions,
    pub(crate) config: Config,
    pub(crate) runtime: RwLock<Option<Arc<Runtime>>>,
    pub(crate) next_request_id: AtomicU64,
    pub(crate) requests: Mutex<HashMap<u64, Weak<crate::context::RequestContext>>>,
    pub(crate) functions: HashMap<String, RustFunction>,
    pub(crate) prerendered: Mutex<HashMap<String, crate::respond::CachedResponse>>,
    /// Allows unbounded cache keys while `prerender_all` runs. Requests must not grow the cache
    /// without a limit.
    pub(crate) prerendering: std::sync::atomic::AtomicBool,
    pub(crate) last_check: Mutex<Instant>,
    pub(crate) reloading: tokio::sync::Mutex<()>,
    pub(crate) reloads: tokio::sync::broadcast::Sender<()>,
    pub(crate) stopping: tokio::sync::watch::Sender<bool>,
    pub(crate) body_limit: Option<usize>,
}

/// A started app. Cheap to clone.
#[derive(Clone)]
pub struct Server {
    pub(crate) inner: Arc<Inner>,
}

impl Server {
    pub(crate) async fn start(app: App) -> Result<Self, StartError> {
        let inner = Arc::new(Inner {
            bindings: app.bindings,
            assets: app.assets,
            state: app.state,
            config: app.config,
            runtime: RwLock::new(None),
            next_request_id: AtomicU64::new(1),
            requests: Mutex::new(HashMap::new()),
            functions: app.functions.table(),
            prerendered: Mutex::new(HashMap::new()),
            prerendering: std::sync::atomic::AtomicBool::new(false),
            last_check: Mutex::new(Instant::now()),
            reloading: tokio::sync::Mutex::new(()),
            reloads: tokio::sync::broadcast::channel(16).0,
            stopping: tokio::sync::watch::channel(false).0,
            body_limit: body_size_limit(),
        });
        let runtime = load_runtime(&inner).await?;
        *inner.runtime.write().unwrap() = Some(Arc::new(runtime));
        if let Some(init) = inner.bindings.init.clone() {
            init().await;
        }
        let server = Self { inner };
        if server.inner.config.dev {
            let watcher = server.clone();
            let stopped = server.stopped();
            tokio::spawn(async move {
                tokio::pin!(stopped);
                loop {
                    tokio::select! {
                        _ = tokio::time::sleep(DEV_POLL) => watcher.maybe_reload().await,
                        _ = &mut stopped => return,
                    }
                }
            });
            tracing::info!("development mode: watching build/ and reloading pages when it changes");
        }
        Ok(server)
    }

    /// A router that sends every request to this app.
    pub fn router(&self) -> Router {
        let server = self.clone();
        Router::new().fallback(move |req: Request| {
            let server = server.clone();
            async move { server.handle(req).await }
        })
    }

    /// Stops the app. Closes open sockets and live queries, answers further requests with 503, and
    /// waits for the JavaScript engine threads to exit.
    pub async fn shutdown(&self) {
        self.inner.stopping.send_replace(true);
        let runtime = self.inner.runtime.read().unwrap().clone();
        if let Some(runtime) = runtime {
            runtime.pool.stop().await;
        }
    }

    pub(crate) fn is_stopping(&self) -> bool {
        *self.inner.stopping.borrow()
    }

    pub(crate) fn stopped(&self) -> impl Future<Output = ()> + Send + 'static {
        let mut stopping = self.inner.stopping.subscribe();
        async move {
            let _ = stopping.wait_for(|stopping| *stopping).await;
        }
    }

    /// Open sockets and live queries would otherwise hold up a graceful shutdown.
    fn stop_after(
        &self,
        shutdown: impl Future<Output = ()> + Send + 'static,
    ) -> impl Future<Output = ()> + Send + 'static {
        let stopping = self.inner.stopping.clone();
        async move {
            shutdown.await;
            stopping.send_replace(true);
        }
    }

    /// Renders every page that opts into prerendering, following links between them, and keeps
    /// the results in memory.
    pub async fn prerender(&self) {
        self.prerender_all().await;
    }

    pub(crate) fn runtime(&self) -> Arc<Runtime> {
        self.inner
            .runtime
            .read()
            .unwrap()
            .clone()
            .expect("the runtime is loaded before serving")
    }

    pub(crate) async fn maybe_reload(&self) {
        if !self.inner.assets.live() {
            return;
        }
        {
            let mut last = self.inner.last_check.lock().unwrap();
            if last.elapsed() < DEV_POLL {
                return;
            }
            *last = Instant::now();
        }
        let Some(bytes) = self.inner.assets.get("manifest.json") else {
            return;
        };
        let hash = fnv(&bytes.data);
        if hash == self.runtime().manifest_hash {
            return;
        }
        let _guard = self.inner.reloading.lock().await;
        if hash == self.runtime().manifest_hash {
            return;
        }
        match load_runtime(&self.inner).await {
            Ok(rt) => {
                tracing::info!("build output changed, reloaded the server bundle");
                *self.inner.runtime.write().unwrap() = Some(Arc::new(rt));
                self.inner.prerendered.lock().unwrap().clear();
                let _ = self.inner.reloads.send(());
            }
            Err(e) => tracing::error!("cannot reload the build output: {e}"),
        }
    }
}

async fn load_runtime(inner: &Arc<Inner>) -> Result<Runtime, StartError> {
    let manifest_bytes = inner.assets.get("manifest.json").ok_or_else(|| {
        StartError("build/manifest.json is missing. Run `vite build` first.".into())
    })?;
    let manifest_hash = fnv(&manifest_bytes.data);
    let (manifest, routes) = Manifest::parse(&manifest_bytes.data).map_err(StartError)?;
    crate::env::set_public_env(
        &manifest.public_prefix,
        manifest
            .public_env
            .iter()
            .chain(manifest.static_public_env.keys())
            .cloned(),
    );
    let all_vars = crate::env::vars();
    let env: BTreeMap<String, String> = manifest
        .public_env
        .iter()
        .filter_map(|k| all_vars.get(k).map(|v| (k.clone(), v.clone())))
        .collect();
    let (pool, js_options) = if crate::js::HAS_ENGINE {
        let ssr = inner.assets.get(&manifest.ssr).ok_or_else(|| {
            StartError(format!(
                "build/{} is missing. Run `vite build` again.",
                manifest.ssr
            ))
        })?;
        let source: Arc<str> = String::from_utf8(ssr.data.into_owned())
            .map_err(|_| StartError("the server bundle is not UTF-8".into()))?
            .into();
        let host: Arc<dyn crate::js::Host> = Arc::new(crate::respond::HostImpl {
            inner: Arc::downgrade(inner),
        });
        let pool = JsPool::start(
            crate::js::Bundle::Source(source),
            inner.config.js_workers,
            serde_json::to_value(&env).unwrap_or(Value::Null),
            host,
            inner.config.render_timeout,
        )
        .await
        .map_err(|e: JsError| StartError(format!("the server bundle failed to start: {e}")))?;
        let js_options: Vec<serde_json::Map<String, Value>> = pool
            .call("node_options", "null".into())
            .await
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        (pool, js_options)
    } else {
        let js_options = manifest
            .nodes
            .iter()
            .map(|node| node.options.clone().unwrap_or_default())
            .collect();
        (JsPool::empty(), js_options)
    };

    let bindings = &inner.bindings;
    let mut node_loads = Vec::with_capacity(manifest.nodes.len());
    let mut node_options = Vec::with_capacity(manifest.nodes.len());
    let mut node_entries = Vec::with_capacity(manifest.nodes.len());
    for node in &manifest.nodes {
        let (load, rust_options) = match node.kind {
            NodeKind::Layout => (
                bindings.layout_loads.get(node.id.as_str()),
                bindings.layout_options.get(node.id.as_str()),
            ),
            NodeKind::Page => (
                bindings.page_loads.get(node.id.as_str()),
                bindings.page_options.get(node.id.as_str()),
            ),
            NodeKind::Error => (None, None),
        };
        if node.server.is_some()
            && load.is_none()
            && !bindings.actions.contains_key(node.id.as_str())
            && rust_options.is_none()
        {
            tracing::warn!(
                "{} has a server file but the binary has no code for it. Rebuild with cargo.",
                node.id
            );
        }
        node_loads.push(load.cloned());
        let mut options = js_page_options(js_options.get(node.index));
        if let Some(r) = rust_options {
            options.merge(r);
        }
        node_options.push(options);
        node_entries.push(
            js_options
                .get(node.index)
                .and_then(|o| o.get("entries"))
                .and_then(Value::as_bool)
                .unwrap_or(false),
        );
    }

    for id in bindings.page_loads.keys().chain(bindings.endpoints.keys()) {
        if !routes.iter().any(|r| r.def.id == *id) && !manifest.nodes.iter().any(|n| n.id == *id) {
            tracing::warn!(
                "{id} has Rust code but no route in the build output. Run `vite build` again."
            );
        }
    }

    if !crate::js::HAS_ENGINE {
        let needs = engine_needs(&manifest, &routes, &node_options);
        if !needs.is_empty() {
            return Err(StartError(format!(
                "the app needs a JavaScript engine and this build has none:\n  {}\nChange these, or enable the `quickjs` or `v8` feature of svelterust.",
                needs.join("\n  ")
            )));
        }
    }

    let prerendered = crate::prerender::read(inner.assets.as_ref());
    if !prerendered.is_empty() {
        let mut cache = inner.prerendered.lock().unwrap();
        cache.clear();
        cache.extend(prerendered);
    }

    Ok(Runtime {
        manifest,
        routes,
        pool,
        node_loads,
        node_options,
        node_entries,
        env,
        manifest_hash,
    })
}

/// The deepest declaration wins.
pub(crate) fn merged_options(node_options: &[PageOptions], route: &Route) -> PageOptions {
    let mut options = PageOptions::default();
    for node in route.chain().into_iter().flatten() {
        if let Some(o) = node_options.get(node) {
            options.merge(o);
        }
    }
    options
}

fn engine_needs(
    manifest: &Manifest,
    routes: &[Route],
    node_options: &[PageOptions],
) -> Vec<String> {
    let mut needs = Vec::new();
    for node in &manifest.nodes {
        if node.universal.is_some() && node.options.is_none() {
            needs.push(format!(
                "the build does not record the page options of {}. Build it again with this version of the Vite plugin.",
                node.id
            ));
        } else if node.options_dynamic {
            needs.push(format!(
                "{} computes a page option. Export `ssr`, `csr`, `prerender` and `trailingSlash` as literals.",
                node.id
            ));
        }
    }
    for route in routes {
        if route.def.page.is_some() {
            let options = merged_options(node_options, route);
            if options.ssr.unwrap_or(true) {
                needs.push(format!(
                    "{} renders on the server. Set `ssr` to false for it or a layout above it.",
                    route.def.id
                ));
            }
            if options.prerender.unwrap_or(false) {
                needs.push(format!("{} is prerendered.", route.def.id));
            }
        }
        for param in &route.def.params {
            if let Some(matcher) = &param.matcher {
                needs.push(format!(
                    "{} uses the parameter matcher {matcher}.",
                    route.def.id
                ));
            }
        }
    }
    if manifest.reroute {
        needs.push("the universal hooks export `reroute`.".into());
    }
    for remote in &manifest.js_remotes {
        needs.push(format!(
            "{} is a remote function written in JavaScript.",
            remote.id
        ));
    }
    for id in &manifest.remote_schemas {
        needs.push(format!("{id} validates its argument with a schema."));
    }
    needs
}

fn js_page_options(raw: Option<&serde_json::Map<String, Value>>) -> PageOptions {
    let Some(raw) = raw else {
        return PageOptions::default();
    };
    PageOptions {
        ssr: raw.get("ssr").and_then(Value::as_bool),
        csr: raw.get("csr").and_then(Value::as_bool),
        prerender: raw.get("prerender").and_then(|v| match v {
            Value::Bool(b) => Some(*b),
            Value::String(s) if s == "auto" => Some(true),
            _ => None,
        }),
        trailing_slash: raw
            .get("trailingSlash")
            .and_then(|v| serde_json::from_value(v.clone()).ok()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_size_limits_read_like_adapter_node() {
        assert_eq!(parse_size("512K"), Some(Some(512 * 1024)));
        assert_eq!(parse_size("2m"), Some(Some(2 * 1024 * 1024)));
        assert_eq!(parse_size("1000"), Some(Some(1000)));
        assert_eq!(parse_size("Infinity"), Some(None));
        assert_eq!(parse_size("lots"), None);
    }
}
