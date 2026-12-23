use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::{ConnectInfo, Request};
use axum::response::{IntoResponse, Response};
use futures::future::BoxFuture;
use http::header::{self, HeaderValue};
use http::{Method, StatusCode};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::sync::mpsc;

use crate::app::StartError;
use crate::assets::Assets;
use crate::error::Error;
use crate::functions::{Functions, RustFunction, TYPES_FILE, call_function};
use crate::js::{Bundle, Host, HostFetchRequest, HostFetchResponse, JsPool};

const BRIDGE_PATH: &str = "/__svelterust/call/";

/// The contents of `kit.json`, which the adapter writes.
#[derive(serde::Deserialize, Default)]
struct KitManifest {
    entry: String,
    #[serde(default)]
    base: String,
    #[serde(default)]
    app_path: String,
    #[serde(default)]
    pages: BTreeMap<String, String>,
    #[serde(default)]
    assets: BTreeMap<String, String>,
    #[serde(default)]
    redirects: BTreeMap<String, KitRedirect>,
}

#[derive(serde::Deserialize)]
struct KitRedirect {
    status: u16,
    location: String,
}

/// A SvelteKit application that is built with `svelterust/adapter` and runs with its own server
/// inside the binary.
///
/// Server code calls the registered Rust functions through a generated TypeScript module,
/// `src/lib/rust.server.ts`. In this example, it calls `await rust.add([1, 2])`.
///
/// ```ignore
/// #[tokio::main]
/// async fn main() {
///     svelterust::KitApp::new(svelterust::assets!())
///         .function("add", |(a, b): (i64, i64)| async move { Ok(a + b) })
///         .run()
///         .await;
/// }
/// ```
pub struct KitApp {
    assets: Arc<dyn Assets>,
    functions: Functions,
    routes: Router,
    js_workers: usize,
    render_timeout: Duration,
}

impl KitApp {
    /// The adapter's output, usually [`assets!`](macro@crate::assets) over `build/`.
    pub fn new(assets: impl Assets) -> Self {
        Self {
            assets: Arc::new(assets),
            functions: Functions::new(),
            routes: Router::new(),
            js_workers: std::env::var("SVELTERUST_JS_WORKERS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(1),
            render_timeout: Duration::from_secs(30),
        }
    }

    /// Registers a Rust function that server code calls as `await rust.<name>(args)`, with `rust`
    /// from the generated `#lib/rust.server.ts`. An `Err` rejects the call.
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

    /// Mounts axum routes in front of the app. Requests they do not match go to SvelteKit.
    pub fn routes(mut self, router: Router) -> Self {
        self.routes = self.routes.merge(router);
        self
    }

    /// How many JavaScript engines run SvelteKit. The default is one. Each engine has its own
    /// module state, so requests share that state only with a single engine.
    pub fn js_workers(mut self, n: usize) -> Self {
        self.js_workers = n.max(1);
        self
    }

    /// The TypeScript module that [`codegen`](Self::codegen) writes.
    pub fn types(&self) -> String {
        self.functions.module()
    }

    /// Writes [`types`](Self::types) to `file`, leaving it untouched when nothing changed.
    pub fn codegen(&self, file: impl AsRef<Path>) -> std::io::Result<()> {
        self.functions.write(file.as_ref())
    }

    /// A router that only answers calls to the registered functions. `vite dev` uses it.
    pub fn functions_router(&self) -> Router {
        let functions = Arc::new(self.functions.table());
        Router::new().route(
            &format!("{BRIDGE_PATH}{{name}}"),
            axum::routing::post(
                move |axum::extract::Path(name): axum::extract::Path<String>,
                      body: axum::body::Bytes| {
                    let functions = functions.clone();
                    async move {
                        let args: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                        axum::Json(call_function(functions.get(&name).cloned(), &name, args).await)
                    }
                },
            ),
        )
    }

    /// How long SvelteKit may take to produce a response's status and headers. The default is 30
    /// seconds.
    pub fn render_timeout(mut self, timeout: Duration) -> Self {
        self.render_timeout = timeout;
        self
    }

    /// Starts the engines and initializes SvelteKit with the process environment.
    pub async fn start(self) -> Result<KitServer, StartError> {
        let manifest: KitManifest = match self.assets.get("kit.json") {
            Some(a) => serde_json::from_slice(&a.data)
                .map_err(|e| StartError(format!("invalid kit.json: {e}")))?,
            None => {
                return Err(StartError(
                    "build/kit.json is missing. Build the app with svelterust/adapter.".into(),
                ));
            }
        };

        let shared = Arc::new(Shared {
            assets: self.assets.clone(),
            functions: self.functions.table(),
            streams: Mutex::new(HashMap::new()),
            inner: OnceLock::new(),
            routes: self.routes.clone(),
            runtime: tokio::runtime::Handle::current(),
            bodies: Mutex::new(HashMap::new()),
        });
        let host: Arc<dyn Host> = Arc::new(KitHost {
            shared: shared.clone(),
        });
        let env: BTreeMap<String, String> = std::env::vars().collect();
        let pool = JsPool::start(
            Bundle::Modules {
                assets: self.assets.clone(),
                entry: manifest.entry.clone(),
            },
            self.js_workers,
            serde_json::to_value(&env).unwrap_or(Value::Null),
            host,
            self.render_timeout,
        )
        .await
        .map_err(|e| StartError(format!("the SvelteKit server failed to load: {e}")))?;
        pool.call_all("init", serde_json::to_string(&env).unwrap_or_default())
            .await
            .map_err(|e| StartError(format!("SvelteKit failed to initialize: {e}")))?;

        let server = KitServer {
            inner: Arc::new(KitInner {
                manifest,
                pool,
                shared: shared.clone(),
                next_id: AtomicU64::new(1),
                body_limit: crate::app::body_size_limit(),
            }),
            routes: self.routes,
        };
        let _ = shared.inner.set(Arc::downgrade(&server.inner));
        Ok(server)
    }

    /// The entry point for `main`. `codegen [FILE]` writes the TypeScript for the functions,
    /// `functions` serves only the functions for `vite dev`, and any other command serves the app.
    /// The address is `HOST`:`PORT`, which is `127.0.0.1:3000` by default.
    pub async fn run(self) {
        crate::app::init_tracing();
        let args: Vec<String> = std::env::args().skip(1).collect();
        let types_file = || crate::app::project_root().join(TYPES_FILE);
        match args.first().map(String::as_str) {
            Some("codegen") => {
                let file = args.get(1).map(PathBuf::from).unwrap_or_else(types_file);
                if let Err(e) = self.codegen(&file) {
                    eprintln!("svelterust: writing {} failed: {e}", file.display());
                    std::process::exit(1);
                }
                println!("svelterust: wrote {}", file.display());
                return;
            }
            Some("functions") => {
                if cfg!(debug_assertions) {
                    let _ = self.codegen(types_file());
                }
                let router = self.functions_router();
                serve(router, "functions for vite dev").await;
                return;
            }
            _ => {}
        }
        if cfg!(debug_assertions)
            && let Err(e) = self.codegen(types_file())
        {
            tracing::warn!("writing {TYPES_FILE} failed: {e}");
        }
        let server = match self.start().await {
            Ok(s) => s,
            Err(e) => {
                eprintln!("svelterust: {e}");
                std::process::exit(1);
            }
        };
        serve(server.router(), "the app").await;
        server.shutdown().await;
    }
}

async fn serve(router: Router, what: &str) {
    let host = std::env::var("HOST").unwrap_or_else(|_| "127.0.0.1".into());
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(3000);
    let addr: SocketAddr = match format!("{host}:{port}").parse() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("svelterust: invalid HOST/PORT: {e}");
            std::process::exit(1);
        }
    };
    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(l) => l,
        Err(e) => {
            eprintln!("svelterust: cannot listen on {addr}: {e}");
            std::process::exit(1);
        }
    };
    tracing::info!("serving {what} on http://{addr}");
    let app =
        crate::app::with_body_limit(router).into_make_service_with_connect_info::<SocketAddr>();
    if let Err(e) = axum::serve(listener, app)
        .with_graceful_shutdown(crate::app::shutdown_signal())
        .await
    {
        eprintln!("svelterust: {e}");
        std::process::exit(1);
    }
}

struct Shared {
    assets: Arc<dyn Assets>,
    functions: HashMap<String, RustFunction>,
    streams: Mutex<HashMap<u64, mpsc::UnboundedSender<Result<bytes::Bytes, std::io::Error>>>>,
    inner: OnceLock<Weak<KitInner>>,
    routes: Router,
    runtime: tokio::runtime::Handle,
    bodies: Mutex<HashMap<u64, Vec<u8>>>,
}

struct KitHost {
    shared: Arc<Shared>,
}

impl Host for KitHost {
    fn fetch(&self, _request: HostFetchRequest) -> BoxFuture<'static, HostFetchResponse> {
        // SvelteKit performs its own fetches, so the native renderer's bridge is unused here.
        Box::pin(async {
            HostFetchResponse {
                status: 500,
                status_text: String::new(),
                headers: vec![],
                body: String::new(),
                inline: false,
                inline_headers: Default::default(),
            }
        })
    }

    fn read_asset(&self, path: &str) -> Option<Vec<u8>> {
        let path = path.trim_start_matches('/');
        if path.split('/').any(|s| s == "..") {
            return None;
        }
        ["client", "prerendered"]
            .iter()
            .find_map(|dir| self.shared.assets.get(&format!("{dir}/{path}")))
            .map(|a| a.data.into_owned())
    }

    fn body_chunk(&self, id: u64, chunk: Vec<u8>) {
        if let Some(tx) = self.shared.streams.lock().unwrap().get(&id) {
            let _ = tx.send(Ok(bytes::Bytes::from(chunk)));
        }
    }

    fn body_end(&self, id: u64, error: Option<String>) {
        let tx = self.shared.streams.lock().unwrap().remove(&id);
        if let (Some(tx), Some(error)) = (tx, error) {
            let _ = tx.send(Err(std::io::Error::other(error)));
        }
    }

    fn loopback(
        &self,
        request: String,
        body: Option<Vec<u8>>,
    ) -> BoxFuture<'static, (String, Vec<u8>)> {
        let router = self
            .shared
            .inner
            .get()
            .and_then(Weak::upgrade)
            .map(|inner| {
                KitServer {
                    inner,
                    routes: self.shared.routes.clone(),
                }
                .router()
            });
        let runtime = self.shared.runtime.clone();
        Box::pin(async move {
            let Some(router) = router else {
                let error = serde_json::json!({ "error": "the server is still starting" });
                return (error.to_string(), Vec::new());
            };
            // Answering the request can need this engine, so it runs on the server's runtime and
            // not on this thread.
            let task = runtime
                .spawn(async move { loopback(router, &request, body.unwrap_or_default()).await });
            match task.await.map_err(|e| e.to_string()).and_then(|r| r) {
                Ok((meta, bytes)) => (meta.to_string(), bytes),
                Err(e) => (serde_json::json!({ "error": e }).to_string(), Vec::new()),
            }
        })
    }

    fn take_request_body(&self, id: u64) -> Option<Vec<u8>> {
        self.shared.bodies.lock().unwrap().remove(&id)
    }

    fn rust_call(
        &self,
        _request_id: u64,
        name: String,
        args: String,
    ) -> BoxFuture<'static, String> {
        let function = self.shared.functions.get(&name).cloned();
        Box::pin(async move {
            let args: Value = serde_json::from_str(&args).unwrap_or(Value::Null);
            call_function(function, &name, args).await.to_string()
        })
    }
}

struct KitInner {
    manifest: KitManifest,
    pool: JsPool,
    shared: Arc<Shared>,
    next_id: AtomicU64,
    body_limit: Option<usize>,
}

/// A started SvelteKit app. Cheap to clone.
#[derive(Clone)]
pub struct KitServer {
    inner: Arc<KitInner>,
    routes: Router,
}

impl KitServer {
    /// Ends the JavaScript engine threads and waits for them to exit.
    pub async fn shutdown(&self) {
        self.inner.pool.stop().await;
    }

    /// A router serving the whole app, with the mounted Rust routes first.
    pub fn router(&self) -> Router {
        let server = self.clone();
        self.routes.clone().fallback(move |req: Request| {
            let server = server.clone();
            async move { server.handle(req).await }
        })
    }

    /// Handles one request.
    pub async fn handle(&self, req: Request) -> Response {
        if matches!(*req.method(), Method::GET | Method::HEAD)
            && let Some(resp) = self.serve_file(&req)
        {
            return resp;
        }
        self.respond(req).await
    }

    fn serve_file(&self, req: &Request) -> Option<Response> {
        let manifest = &self.inner.manifest;
        let path = req.uri().path();
        let decoded = percent_encoding::percent_decode_str(path)
            .decode_utf8()
            .ok()?
            .into_owned();
        if !crate::assets::is_relative_file_path(decoded.trim_start_matches('/')) {
            return None;
        }
        if let Some(r) = manifest.redirects.get(&decoded) {
            let mut resp = Response::new(Body::empty());
            *resp.status_mut() = StatusCode::from_u16(r.status).unwrap_or(StatusCode::FOUND);
            resp.headers_mut()
                .insert(header::LOCATION, HeaderValue::from_str(&r.location).ok()?);
            return Some(resp);
        }
        let assets = &self.inner.shared.assets;
        if !manifest.pages.contains_key(&decoded) {
            let other = match decoded.strip_suffix('/') {
                Some(trimmed) => trimmed.to_owned(),
                None => format!("{decoded}/"),
            };
            if manifest.pages.contains_key(&other) {
                let location = match req.uri().query() {
                    Some(q) => format!("{other}?{q}"),
                    None => other,
                };
                let mut resp = Response::new(Body::empty());
                *resp.status_mut() = StatusCode::PERMANENT_REDIRECT;
                resp.headers_mut()
                    .insert(header::LOCATION, HeaderValue::from_str(&location).ok()?);
                return Some(resp);
            }
        }
        let (asset, html) = if let Some(file) = manifest.pages.get(&decoded) {
            // Page files are relative to the base path, under which they were written.
            let file = format!(
                "prerendered{}/{}",
                manifest.base,
                file.trim_start_matches('/')
            );
            (assets.get(&file)?, true)
        } else if !decoded.ends_with('/') {
            // The adapter API does not list endpoint output, so every prerendered file is served,
            // as in adapter-node.
            let asset = assets
                .get(&format!("prerendered{decoded}"))
                .or_else(|| assets.get(&format!("client{decoded}")))?;
            (asset, false)
        } else {
            return None;
        };
        let mut resp = Response::new(Body::from(asset.data.into_owned()));
        let mime = if html {
            "text/html".to_owned()
        } else {
            manifest.assets.get(&decoded).cloned().unwrap_or_else(|| {
                mime_guess::from_path(&decoded)
                    .first_or_octet_stream()
                    .essence_str()
                    .to_owned()
            })
        };
        let headers = resp.headers_mut();
        headers.insert(header::CONTENT_TYPE, HeaderValue::from_str(&mime).ok()?);
        let immutable = format!("{}/{}/immutable/", manifest.base, manifest.app_path);
        if decoded.starts_with(&immutable) {
            headers.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=31536000, immutable"),
            );
        } else if let Ok(v) = HeaderValue::from_str(&format!("\"{}\"", asset.etag)) {
            headers.insert(header::ETAG, v);
        }
        Some(resp)
    }

    async fn respond(&self, req: Request) -> Response {
        let id = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        let client_address = client_address(&req);
        let url = request_url(&req);
        let (parts, body) = req.into_parts();
        let limit = self.inner.body_limit.unwrap_or(usize::MAX);
        let bytes = match axum::body::to_bytes(body, limit).await {
            Ok(b) => b,
            Err(e) => {
                let e = e.into_inner();
                let status = if e.is::<http_body_util::LengthLimitError>() {
                    StatusCode::PAYLOAD_TOO_LARGE
                } else {
                    StatusCode::BAD_REQUEST
                };
                return (status, e.to_string()).into_response();
            }
        };
        let headers: Vec<(String, String)> = parts
            .headers
            .iter()
            .filter_map(|(k, v)| {
                v.to_str()
                    .ok()
                    .map(|v| (k.as_str().to_owned(), v.to_owned()))
            })
            .collect();
        let input = serde_json::json!({
            "request_id": id,
            "url": url,
            "method": parts.method.as_str(),
            "headers": headers,
            "has_body": !bytes.is_empty(),
            "client_address": client_address,
        });

        let (tx, rx) = mpsc::unbounded_channel();
        self.inner.shared.streams.lock().unwrap().insert(id, tx);
        if !bytes.is_empty() {
            self.inner
                .shared
                .bodies
                .lock()
                .unwrap()
                .insert(id, bytes.to_vec());
        }
        let result = self.inner.pool.call("respond", input.to_string()).await;
        self.inner.shared.bodies.lock().unwrap().remove(&id);
        let raw = match result {
            Ok(raw) => raw,
            Err(e) => {
                self.inner.shared.streams.lock().unwrap().remove(&id);
                tracing::error!("SvelteKit failed to respond: {e}");
                return (StatusCode::INTERNAL_SERVER_ERROR, "Internal Error").into_response();
            }
        };
        let out: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
        let status = out["status"]
            .as_u64()
            .and_then(|s| StatusCode::from_u16(s as u16).ok())
            .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let body = if out["stream"].as_bool() == Some(true) {
            Body::from_stream(tokio_stream_from(rx))
        } else {
            self.inner.shared.streams.lock().unwrap().remove(&id);
            Body::empty()
        };
        let mut resp = Response::new(body);
        *resp.status_mut() = status;
        if let Some(list) = out["headers"].as_array() {
            for pair in list {
                if let (Some(k), Some(v)) = (pair[0].as_str(), pair[1].as_str())
                    && let (Ok(name), Ok(value)) = (
                        http::HeaderName::from_bytes(k.as_bytes()),
                        HeaderValue::from_str(v),
                    )
                {
                    resp.headers_mut().append(name, value);
                }
            }
        }
        resp
    }
}

async fn loopback(
    router: Router,
    request: &str,
    body: Vec<u8>,
) -> Result<(Value, Vec<u8>), String> {
    use tower::ServiceExt as _;
    let input: Value = serde_json::from_str(request).map_err(|e| e.to_string())?;
    let url = input["url"].as_str().unwrap_or("/");
    let uri: http::Uri = url
        .parse()
        .map_err(|e: http::uri::InvalidUri| e.to_string())?;
    let mut builder = http::Request::builder()
        .method(input["method"].as_str().unwrap_or("GET"))
        .uri(uri.path_and_query().map(|p| p.as_str()).unwrap_or("/"));
    if let Some(authority) = uri.authority() {
        builder = builder.header(header::HOST, authority.as_str());
    }
    for pair in input["headers"].as_array().into_iter().flatten() {
        if let (Some(k), Some(v)) = (pair[0].as_str(), pair[1].as_str())
            && !k.eq_ignore_ascii_case("host")
        {
            builder = builder.header(k, v);
        }
    }
    let req = builder.body(Body::from(body)).map_err(|e| e.to_string())?;
    let resp = router.oneshot(req).await.map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    let headers: Vec<(String, String)> = resp
        .headers()
        .iter()
        .filter_map(|(k, v)| {
            v.to_str()
                .ok()
                .map(|v| (k.as_str().to_owned(), v.to_owned()))
        })
        .collect();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .map_err(|e| e.to_string())?;
    Ok((
        serde_json::json!({ "status": status, "headers": headers }),
        bytes.to_vec(),
    ))
}

fn tokio_stream_from(
    mut rx: mpsc::UnboundedReceiver<Result<bytes::Bytes, std::io::Error>>,
) -> impl futures::Stream<Item = Result<bytes::Bytes, std::io::Error>> + Send + 'static {
    futures::stream::poll_fn(move |cx| rx.poll_recv(cx))
}

fn request_url(req: &Request) -> String {
    let path = req
        .uri()
        .path_and_query()
        .map(|p| p.as_str())
        .unwrap_or("/");
    if let Some(origin) = std::env::var("ORIGIN").ok().filter(|o| !o.is_empty()) {
        return format!("{}{path}", origin.trim_end_matches('/'));
    }
    let header = |var: &str| {
        std::env::var(var).ok().and_then(|name| {
            req.headers()
                .get(name.as_str())
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned)
        })
    };
    let host = header("HOST_HEADER")
        .or_else(|| {
            req.headers()
                .get(header::HOST)
                .and_then(|h| h.to_str().ok())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "localhost".into());
    let protocol = header("PROTOCOL_HEADER").unwrap_or_else(|| "http".into());
    format!("{protocol}://{host}{path}")
}

fn client_address(req: &Request) -> Option<String> {
    if let Some(name) = std::env::var("ADDRESS_HEADER")
        .ok()
        .filter(|h| !h.is_empty())
    {
        let value = req.headers().get(name.as_str())?.to_str().ok()?;
        if name.eq_ignore_ascii_case("x-forwarded-for") {
            let depth: usize = std::env::var("XFF_DEPTH")
                .ok()
                .and_then(|d| d.parse().ok())
                .unwrap_or(1);
            let list: Vec<&str> = value.split(',').map(str::trim).collect();
            return list
                .len()
                .checked_sub(depth.max(1))
                .map(|i| list[i].to_owned());
        }
        return Some(value.trim().to_owned());
    }
    req.extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip().to_string())
}
