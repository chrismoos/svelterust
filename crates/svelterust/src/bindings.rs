use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;

use axum::extract::Request;
use axum::response::Response;
use axum::routing::MethodRouter;
use bytes::Bytes;
use futures::future::BoxFuture;
use serde::Serialize;
use serde_json::Value;

use crate::handler::{Action, ErasedAction, ErasedLoad, Load};
use crate::remote::{ErasedRemote, LiveRemote, Remote, RemoteKind};
use crate::socket::{ErasedSocket, SocketRemote};

/// A route directory. Paths are relative to the project root.
#[derive(Debug, Clone, Copy)]
pub struct RouteFiles {
    pub id: &'static str,
    pub page: Option<&'static str>,
    pub page_universal: Option<&'static str>,
    pub page_server: Option<&'static str>,
    pub layout: Option<&'static str>,
    pub layout_universal: Option<&'static str>,
    pub layout_server: Option<&'static str>,
    pub error: Option<&'static str>,
    pub endpoint: Option<&'static str>,
    pub layout_reset: Option<&'static str>,
    pub page_reset: Option<&'static str>,
    pub params: &'static [RouteParamInfo],
}

impl RouteFiles {
    pub const EMPTY: RouteFiles = RouteFiles {
        id: "/",
        page: None,
        page_universal: None,
        page_server: None,
        layout: None,
        layout_universal: None,
        layout_server: None,
        error: None,
        endpoint: None,
        layout_reset: None,
        page_reset: None,
        params: &[],
    };
}

/// A `*.remote.rs` file, for type generation.
#[derive(Debug, Clone, Copy)]
pub struct RemoteFile {
    /// Path relative to the project root, such as `src/routes/blog/data.remote.rs`.
    pub path: &'static str,
    /// The prefix of its remote ids, such as `routes/blog/data`.
    pub id: &'static str,
}

/// A parameter in a route id.
#[derive(Debug, Clone, Copy)]
pub struct RouteParamInfo {
    pub name: &'static str,
    pub matcher: Option<&'static str>,
    pub optional: bool,
    pub rest: bool,
}

/// How a route treats a trailing slash, like SvelteKit's `trailingSlash` option.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TrailingSlash {
    /// Redirect `/about/` to `/about`.
    #[default]
    Never,
    /// Redirect `/about` to `/about/`.
    Always,
    /// Serve both.
    Ignore,
}

/// Page options declared as `pub const SSR: bool`, `CSR`, `PRERENDER` and `TRAILING_SLASH`. A page
/// inherits from its layouts, and the nearest declaration wins.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PageOptions {
    pub ssr: Option<bool>,
    pub csr: Option<bool>,
    pub prerender: Option<bool>,
    pub trailing_slash: Option<TrailingSlash>,
}

impl PageOptions {
    pub(crate) fn merge(&mut self, child: &PageOptions) {
        if child.ssr.is_some() {
            self.ssr = child.ssr;
        }
        if child.csr.is_some() {
            self.csr = child.csr;
        }
        if child.prerender.is_some() {
            self.prerender = child.prerender;
        }
        if child.trailing_slash.is_some() {
            self.trailing_slash = child.trailing_slash;
        }
    }
}

/// The `resolve` half of the `handle` hook: renders the request as usual.
#[derive(Clone)]
pub struct Resolve {
    pub(crate) inner: Arc<dyn Fn(Request) -> BoxFuture<'static, Response> + Send + Sync>,
}

impl Resolve {
    /// Handles the request: routing, loads, rendering.
    pub async fn run(self, request: Request) -> Response {
        (self.inner)(request).await
    }
}

/// An unexpected error, as `handle_error` receives it.
#[derive(Debug, Clone)]
pub struct UnexpectedError {
    pub message: String,
    pub details: String,
    pub status: u16,
    pub method: String,
    pub url: String,
    pub route_id: Option<String>,
}

/// The default fetch of the `handle_fetch` hook.
#[derive(Clone)]
pub struct Fetch {
    pub(crate) inner: Arc<
        dyn Fn(http::Request<Bytes>) -> BoxFuture<'static, http::Response<Bytes>> + Send + Sync,
    >,
}

impl Fetch {
    /// Performs the request. Requests to the app's own URLs do not use the network.
    pub async fn run(self, request: http::Request<Bytes>) -> http::Response<Bytes> {
        (self.inner)(request).await
    }
}

pub(crate) type HandleHook =
    Arc<dyn Fn(Request, Resolve) -> BoxFuture<'static, Response> + Send + Sync>;
pub(crate) type HandleErrorHook = Arc<dyn Fn(&UnexpectedError) -> Option<Value> + Send + Sync>;
pub(crate) type HandleFetchHook = Arc<
    dyn Fn(http::Request<Bytes>, Fetch) -> BoxFuture<'static, http::Response<Bytes>> + Send + Sync,
>;
pub(crate) type InitHook = Arc<dyn Fn() -> BoxFuture<'static, ()> + Send + Sync>;
pub(crate) type EntriesFn = Arc<dyn Fn() -> BoxFuture<'static, Vec<Value>> + Send + Sync>;

/// The Rust half of an app, produced by the generated `routes::bindings()`.
#[derive(Clone)]
pub struct Bindings {
    pub(crate) routes_dir: &'static str,
    pub(crate) tree: &'static [RouteFiles],
    pub(crate) page_loads: HashMap<&'static str, ErasedLoad>,
    pub(crate) layout_loads: HashMap<&'static str, ErasedLoad>,
    pub(crate) actions: HashMap<&'static str, Vec<(&'static str, ErasedAction)>>,
    pub(crate) entries: HashMap<&'static str, EntriesFn>,
    pub(crate) page_options: HashMap<&'static str, PageOptions>,
    pub(crate) layout_options: HashMap<&'static str, PageOptions>,
    pub(crate) endpoints: HashMap<&'static str, MethodRouter>,
    pub(crate) endpoint_prerender: HashMap<&'static str, bool>,
    pub(crate) remote_files: &'static [RemoteFile],
    pub(crate) remotes: HashMap<&'static str, ErasedRemote>,
    pub(crate) remote_forms: HashMap<&'static str, ErasedAction>,
    pub(crate) sockets: HashMap<&'static str, ErasedSocket>,
    pub(crate) handle: Option<HandleHook>,
    pub(crate) handle_error: Option<HandleErrorHook>,
    pub(crate) handle_fetch: Option<HandleFetchHook>,
    pub(crate) init: Option<InitHook>,
}

impl Bindings {
    pub fn new(routes_dir: &'static str, tree: &'static [RouteFiles]) -> Self {
        Self {
            routes_dir,
            tree,
            page_loads: HashMap::new(),
            layout_loads: HashMap::new(),
            actions: HashMap::new(),
            entries: HashMap::new(),
            page_options: HashMap::new(),
            layout_options: HashMap::new(),
            endpoints: HashMap::new(),
            endpoint_prerender: HashMap::new(),
            remote_files: &[],
            remotes: HashMap::new(),
            remote_forms: HashMap::new(),
            sockets: HashMap::new(),
            handle: None,
            handle_error: None,
            handle_fetch: None,
            init: None,
        }
    }

    pub fn page_load<L: Load<A>, A>(&mut self, route: &'static str, load: L) -> &mut Self {
        self.page_loads.insert(route, ErasedLoad::new(load));
        self
    }

    pub fn layout_load<L: Load<A>, A>(&mut self, route: &'static str, load: L) -> &mut Self {
        self.layout_loads.insert(route, ErasedLoad::new(load));
        self
    }

    pub fn page_action<H: Action<A>, A>(
        &mut self,
        route: &'static str,
        name: &'static str,
        action: H,
    ) -> &mut Self {
        self.actions
            .entry(route)
            .or_default()
            .push((name, ErasedAction::new(action)));
        self
    }

    /// Prerender entries for a dynamic route: `pub async fn entries() -> Vec<Params>`.
    pub fn page_entries<F, Fut, P>(&mut self, route: &'static str, entries: F) -> &mut Self
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Vec<P>> + Send + 'static,
        P: Serialize,
    {
        let f = Arc::new(entries);
        self.entries.insert(
            route,
            Arc::new(move || {
                let f = f.clone();
                Box::pin(async move {
                    f().await
                        .iter()
                        .filter_map(|p| serde_json::to_value(p).ok())
                        .collect()
                })
            }),
        );
        self
    }

    pub fn page_options(&mut self, route: &'static str, options: PageOptions) -> &mut Self {
        self.page_options.insert(route, options);
        self
    }

    pub fn layout_options(&mut self, route: &'static str, options: PageOptions) -> &mut Self {
        self.layout_options.insert(route, options);
        self
    }

    pub fn endpoint(&mut self, route: &'static str, router: MethodRouter) -> &mut Self {
        self.endpoints.insert(route, router);
        self
    }

    pub fn endpoint_prerender(&mut self, route: &'static str, prerender: bool) -> &mut Self {
        self.endpoint_prerender.insert(route, prerender);
        self
    }

    pub fn remote_files(&mut self, files: &'static [RemoteFile]) -> &mut Self {
        self.remote_files = files;
        self
    }

    /// A remote query: called from components, cached per argument, refreshable.
    pub fn remote_query<F: Remote<A>, A>(&mut self, id: &'static str, f: F) -> &mut Self {
        self.remotes
            .insert(id, ErasedRemote::new(RemoteKind::Query, f));
        self
    }

    /// A batched remote query: `pub async fn f(Arg(args): Arg<Vec<T>>, ...) -> Result<Vec<R>>`,
    /// returning one result per argument, in order.
    pub fn remote_query_batch<F, Args, A, D>(&mut self, id: &'static str, f: F) -> &mut Self
    where
        F: Remote<Args, Arg = Vec<A>, Data = Vec<D>>,
        A: ts_rs::TS + 'static,
        D: ts_rs::TS + 'static,
    {
        self.remotes.insert(id, ErasedRemote::batch(f));
        self
    }

    /// A remote command: a mutation called from event handlers.
    pub fn remote_command<F: Remote<A>, A>(&mut self, id: &'static str, f: F) -> &mut Self {
        self.remotes
            .insert(id, ErasedRemote::new(RemoteKind::Command, f));
        self
    }

    /// A remote prerender function: like a query, but computed once per argument and cached.
    pub fn remote_prerender<F: Remote<A>, A>(&mut self, id: &'static str, f: F) -> &mut Self {
        self.remotes
            .insert(id, ErasedRemote::new(RemoteKind::Prerender, f));
        self
    }

    /// A live remote query: `pub async fn f(...) -> Result<Live<T>>`, whose values stream to the
    /// browser as they are produced, like SvelteKit's `query.live`.
    pub fn remote_query_live<F: LiveRemote<A>, A>(&mut self, id: &'static str, f: F) -> &mut Self {
        self.remotes.insert(id, ErasedRemote::live(f));
        self
    }

    /// A remote socket: `pub async fn f(socket: Socket<In, Out>, ...) -> Result<()>`, a WebSocket
    /// the browser opens with `f.connect()`.
    pub fn remote_socket<F: SocketRemote<A>, A>(&mut self, id: &'static str, f: F) -> &mut Self {
        self.sockets.insert(id, ErasedSocket::new(id, f));
        self
    }

    /// A remote form: spread onto a `<form>`, works with and without JavaScript.
    pub fn remote_form<H: Action<A>, A>(&mut self, id: &'static str, action: H) -> &mut Self {
        self.remote_forms.insert(id, ErasedAction::new(action));
        self
    }

    /// The `handle` hook: `pub async fn handle(request: Request, resolve: Resolve) -> Response`.
    pub fn handle<F, Fut>(&mut self, f: F) -> &mut Self
    where
        F: Fn(Request, Resolve) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Response> + Send + 'static,
    {
        self.handle = Some(Arc::new(move |req, resolve| Box::pin(f(req, resolve))));
        self
    }

    /// The `handle_error` hook: `pub fn handle_error(error: &UnexpectedError) -> Option<T>` where
    /// `T` serializes to the `App.Error` shown to the visitor.
    pub fn handle_error<F, T>(&mut self, f: F) -> &mut Self
    where
        F: Fn(&UnexpectedError) -> Option<T> + Send + Sync + 'static,
        T: Serialize,
    {
        self.handle_error = Some(Arc::new(move |e| {
            f(e).and_then(|v| serde_json::to_value(v).ok())
        }));
        self
    }

    /// The `handle_fetch` hook, which receives every `fetch` that a universal load makes during
    /// server rendering: `pub async fn handle_fetch(request, fetch: Fetch) -> Response`.
    pub fn handle_fetch<F, Fut>(&mut self, f: F) -> &mut Self
    where
        F: Fn(http::Request<Bytes>, Fetch) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = http::Response<Bytes>> + Send + 'static,
    {
        self.handle_fetch = Some(Arc::new(move |req, fetch| Box::pin(f(req, fetch))));
        self
    }

    /// The `init` hook, awaited once before the server accepts requests.
    pub fn init<F, Fut>(&mut self, f: F) -> &mut Self
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.init = Some(Arc::new(move || Box::pin(f())));
        self
    }

    /// The route directories, for tooling.
    pub fn tree(&self) -> &'static [RouteFiles] {
        self.tree
    }
}
