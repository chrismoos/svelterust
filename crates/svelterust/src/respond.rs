use std::collections::BTreeMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, Weak};

use axum::body::Body;
use axum::extract::Request;
use axum::response::{IntoResponse, Response};
use base64::Engine as _;
use bytes::Bytes;
use futures::future::{BoxFuture, Shared};
use futures::{FutureExt, StreamExt};
use http::header::{self, HeaderMap, HeaderValue};
use http::request::Parts;
use http::{Method, StatusCode};
use http_body_util::BodyExt;
use serde::Serialize;
use serde_json::{Map, Value, json};
use tower::ServiceExt;

use crate::app::{CspMode, Inner, Runtime, Server};
use crate::bindings::{Fetch, PageOptions, Resolve, TrailingSlash, UnexpectedError};
use crate::context::{NodeContext, NodeData, RequestContext, Uses};
use crate::cookies::CookieJar;
use crate::error::Error;
use crate::handler::{ActionOutcome, clone_error};
use crate::html::{PageParts, render_error_template, render_page};
use crate::js::{Host, HostFetchRequest, HostFetchResponse};
use crate::manifest::{JsRemoteKind, Route};
use crate::remote::{LiveStream, RemoteKind, RemotePayload};
use crate::socket::ErasedSocket;
use crate::sse::Event;
use crate::stream::PendingStream;

const DATA_SUFFIX: &str = "/__data.json";
const TRAILING_SLASH_PARAM: &str = "x-sveltekit-trailing-slash";
const INVALIDATED_PARAM: &str = "x-sveltekit-invalidated";
const ACTION_HEADER: &str = "x-sveltekit-action";
const IMMUTABLE_PREFIX: &str = "/_app/immutable/";
const IMMUTABLE_CACHE: &str = "public, max-age=31536000, immutable";
const MAX_INTERNAL_FETCH_DEPTH: u32 = 10;
/// RFC 3986 unreserved characters are not escaped.
const PATH_SEGMENT: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');
const STREAM_CONTENT_TYPE: &str = "text/sveltekit-data";
const LIVE_RELOAD_PATH: &str = "/_svelterust/live";
const REMOTE_PREFIX: &str = "/_app/remote/";
const REMOTE_FORM_PARAM: &str = "__remote";

#[derive(Clone)]
pub(crate) struct CachedResponse {
    pub(crate) status: StatusCode,
    pub(crate) headers: HeaderMap,
    pub(crate) body: Bytes,
}

#[derive(Clone, Copy)]
struct PrerenderPass;

/// A prerendered page is shared by every visitor, so it must not see the visitor's cookies,
/// credentials, host or language.
fn prerender_request(req: &Request) -> Request {
    let uri: http::Uri = uri_cache_key(req.uri())
        .parse()
        .unwrap_or_else(|_| req.uri().clone());
    let mut builder = Request::builder().method(Method::GET).uri(uri);
    if let Some(v) = req.headers().get(header::ACCEPT) {
        builder = builder.header(header::ACCEPT, v);
    }
    let mut clean = builder.body(Body::empty()).expect("a valid request");
    clean.extensions_mut().insert(PrerenderPass);
    clean
}

/// SvelteKit's placeholder origin for prerendering when `ORIGIN` is not set.
const PRERENDER_ORIGIN: &str = "http://sveltekit-prerender";

/// Stops a load that fetches its own page from recursing without a limit.
#[derive(Clone, Copy)]
struct FetchDepth(u32);

impl Server {
    /// Boxed, because `handle` can call itself.
    fn handle_boxed(&self, req: Request) -> BoxFuture<'static, Response> {
        let server = self.clone();
        async move { server.handle(req).await }.boxed()
    }

    /// Handles one request, including the `handle` hook.
    pub async fn handle(&self, mut req: Request) -> Response {
        if self.is_stopping() {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
        self.maybe_reload().await;
        if self.inner.config.dev && req.uri().path() == LIVE_RELOAD_PATH {
            return self.live_reload();
        }
        let rt = self.runtime();
        // Static files and prerendered pages are the same for everyone, so they skip the hooks.
        if matches!(*req.method(), Method::GET | Method::HEAD) {
            if let Some(path) = strip_base(req.uri().path(), &rt.manifest.base)
                && let Some(resp) = self.serve_asset(&rt, &path, req.headers())
            {
                return resp;
            }
            let key = cache_key(&req);
            let cached = self.inner.prerendered.lock().unwrap().get(&key).cloned();
            if let Some(cached) = cached {
                return self.with_cached_csp(&key, cached).into_response();
            }
        }
        let inner = self.inner.clone();
        let url = request_url(&inner, &req);
        let secure_default = url.scheme() == "https"
            || !matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "::1"));
        let fetch_depth = req
            .extensions()
            .get::<FetchDepth>()
            .map(|d| d.0)
            .unwrap_or(0);
        let ctx = Arc::new(RequestContext {
            id: inner.next_request_id.fetch_add(1, Ordering::Relaxed),
            url,
            route_id: Mutex::new(None),
            params: Mutex::new(BTreeMap::new()),
            cookies: CookieJar::from_headers(req.headers(), secure_default),
            headers: Mutex::new(HeaderMap::new()),
            assets: inner.assets.clone(),
            base: rt.manifest.base.clone(),
            fetch_depth,
        });
        inner
            .requests
            .lock()
            .unwrap()
            .insert(ctx.id, Arc::downgrade(&ctx));
        let _registration = Registration {
            inner: inner.clone(),
            id: ctx.id,
        };

        req.extensions_mut().extend(inner.state.clone());
        req.extensions_mut().insert(ctx.clone());
        // With hashed CSP, the nonce is not sent. It marks the framework's scripts, so that a
        // script injected into the page is not hashed.
        let nonce = inner.config.csp.is_some().then(random_token);
        if let Some(n) = &nonce {
            req.extensions_mut().insert(Nonce(n.clone()));
        }
        let nonce_header = (inner.config.csp_mode == CspMode::Nonce
            && req.extensions().get::<PrerenderPass>().is_none())
        .then_some(nonce)
        .flatten();

        let server = self.clone();
        let resolve = Resolve {
            inner: Arc::new(move |req: Request| {
                let server = server.clone();
                let rt = rt.clone();
                Box::pin(async move { server.resolve(rt, req).await })
            }),
        };
        let handled = async move {
            match inner.bindings.handle.clone() {
                Some(handle) => handle(req, resolve).await,
                None => resolve.run(req).await,
            }
        };
        let mut response = crate::event::CURRENT.scope(ctx.clone(), handled).await;
        let inner = self.inner.clone();

        for value in ctx.cookies.set_cookie_headers() {
            response.headers_mut().append(header::SET_COOKIE, value);
        }
        if let (Some(policy), Some(nonce)) = (&inner.config.csp, &nonce_header)
            && !response
                .headers()
                .contains_key(header::CONTENT_SECURITY_POLICY)
            && is_html(&response)
            && let Ok(v) =
                HeaderValue::from_str(&policy.replace("'nonce'", &format!("'nonce-{nonce}'")))
        {
            response
                .headers_mut()
                .insert(header::CONTENT_SECURITY_POLICY, v);
        }
        response
    }

    async fn resolve(&self, rt: Arc<Runtime>, req: Request) -> Response {
        let ctx = req
            .extensions()
            .get::<Arc<RequestContext>>()
            .cloned()
            .expect("request context");
        let method = req.method().clone();
        let path = req.uri().path().to_owned();
        let base = rt.manifest.base.clone();

        let Some(path) = strip_base(&path, &base) else {
            return self.not_found(&rt, clone_request_head(&req).0, &ctx).await;
        };

        if let Some(id) = path.strip_prefix(REMOTE_PREFIX) {
            let id = percent_encoding::percent_decode_str(id)
                .decode_utf8_lossy()
                .into_owned();
            // The argument is in the path, `<id>/~<base64url JSON>`, because a static host ignores
            // query strings.
            let (id, path_payload) = match id.split_once("/~") {
                Some((id, encoded)) => (id.to_owned(), Some(decode_path_payload(encoded))),
                None => (id, None),
            };
            return self.remote(&id, path_payload, req, &ctx).await;
        }

        let (route_path, is_data) = match path.strip_suffix(DATA_SUFFIX) {
            Some(p) => {
                let trailing = ctx
                    .url
                    .query_pairs()
                    .any(|(k, _)| k == TRAILING_SLASH_PARAM);
                let p = if p.is_empty() {
                    "/".to_owned()
                } else if trailing {
                    format!("{p}/")
                } else {
                    p.to_owned()
                };
                (p, true)
            }
            None => (path.clone(), false),
        };
        let ctx = if is_data {
            self.data_context(&ctx, &route_path, &base)
        } else {
            ctx
        };
        let mut req = req;
        req.extensions_mut().insert(ctx.clone());

        let routed_path = match self.reroute(&rt, &ctx).await {
            Some(p) => p,
            None => route_path.clone(),
        };
        let decoded = decode_pathname(&routed_path);
        let Some((route, params)) = self.match_route(&rt, &decoded).await else {
            if is_data {
                return json_response(
                    StatusCode::NOT_FOUND,
                    &json!({ "type": "error", "status": 404, "error": { "message": format!("Not found: {route_path}") } }),
                );
            }
            return self.not_found(&rt, clone_request_head(&req).0, &ctx).await;
        };
        *ctx.route_id.lock().unwrap() = Some(route.def.id.clone());
        *ctx.params.lock().unwrap() = params.clone();

        let options = merged_options(&rt, &route);
        if !is_data
            && let Some(redirect) = trailing_slash_redirect(
                &route_path,
                &ctx.url,
                options.trailing_slash.unwrap_or_default(),
                &base,
            )
        {
            return redirect;
        }

        let is_get = matches!(method, Method::GET | Method::HEAD);
        let prerender_endpoint = route.def.page.is_none()
            && self
                .inner
                .bindings
                .endpoint_prerender
                .get(route.def.id.as_str())
                .copied()
                .unwrap_or(false);
        if is_get
            && (options.prerender == Some(true) || prerender_endpoint)
            && req.extensions().get::<PrerenderPass>().is_none()
        {
            return self.handle_boxed(prerender_request(&req)).await;
        }

        let has_page = route.def.page.is_some();
        let endpoint = self
            .inner
            .bindings
            .endpoints
            .get(route.def.id.as_str())
            .cloned();
        let actions = self
            .inner
            .bindings
            .actions
            .get(route.def.id.as_str())
            .cloned();

        if is_data {
            if !has_page {
                return json_response(
                    StatusCode::NOT_FOUND,
                    &json!({ "type": "error", "status": 404, "error": { "message": "Not found" } }),
                );
            }
            let (parts, _) = req.into_parts();
            let response = self.data_response(&rt, &route, &parts, &ctx).await;
            return self.finish(
                response,
                &ctx,
                options.prerender == Some(true),
                route.def.params.is_empty(),
                cache_key_from_parts(&parts, &ctx),
            );
        }

        let wants_page =
            has_page && (is_get && (endpoint.is_none() || accepts_html(req.headers())));
        let remote_form = (has_page && method == Method::POST)
            .then(|| {
                ctx.url
                    .query_pairs()
                    .find_map(|(k, v)| (k == REMOTE_FORM_PARAM).then(|| v.into_owned()))
            })
            .flatten();
        if let Some(id) = remote_form {
            if self.inner.config.check_origin && !same_origin(req.headers(), &ctx.url) {
                return self.forbidden_cross_site(&req);
            }
            return self.remote_form_page(&rt, &route, &id, req, &ctx).await;
        }
        let wants_action = has_page
            && method == Method::POST
            && actions.is_some()
            && (endpoint.is_none() || is_form_content_type(req.headers()));

        if wants_page {
            let key = cache_key(&req);
            let (parts, _) = req.into_parts();
            let response = self
                .render_route(&rt, &route, &parts, &ctx, PageState::default())
                .await;
            return self.finish(
                response,
                &ctx,
                options.prerender == Some(true),
                route.def.params.is_empty(),
                key,
            );
        }
        if wants_action {
            if self.inner.config.check_origin && !same_origin(req.headers(), &ctx.url) {
                return self.forbidden_cross_site(&req);
            }
            return self
                .run_action(&rt, &route, req, &ctx, actions.unwrap_or_default())
                .await;
        }
        if let Some(endpoint) = endpoint {
            if self.inner.config.check_origin
                && !matches!(method, Method::GET | Method::HEAD | Method::OPTIONS)
                && is_form_content_type(req.headers())
                && !same_origin(req.headers(), &ctx.url)
            {
                return self.forbidden_cross_site(&req);
            }
            let prerender = self
                .inner
                .bindings
                .endpoint_prerender
                .get(route.def.id.as_str())
                .copied()
                .unwrap_or(false);
            let key = cache_key(&req);
            let mut response = endpoint.oneshot(req).await.into_response();
            apply_headers(&mut response, &ctx);
            return self.finish(
                response,
                &ctx,
                prerender && is_get,
                route.def.params.is_empty(),
                key,
            );
        }
        if has_page && method == Method::POST {
            return self.no_actions(&req);
        }
        let mut allow = vec!["GET", "HEAD"];
        if actions.is_some() {
            allow.push("POST");
        }
        let mut resp = (
            StatusCode::METHOD_NOT_ALLOWED,
            format!("{method} method not allowed"),
        )
            .into_response();
        resp.headers_mut().insert(
            header::ALLOW,
            HeaderValue::from_str(&allow.join(", ")).unwrap(),
        );
        resp
    }

    fn live_reload(&self) -> Response {
        let rx = self.inner.reloads.subscribe();
        let events = futures::stream::unfold(rx, |mut rx| async move {
            let event =
                match tokio::time::timeout(std::time::Duration::from_secs(15), rx.recv()).await {
                    Ok(Ok(())) | Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => {
                        "event: reload\ndata: {}\n\n"
                    }
                    Ok(Err(tokio::sync::broadcast::error::RecvError::Closed)) => return None,
                    Err(_) => ": keepalive\n\n",
                };
            Some((
                Ok::<_, std::convert::Infallible>(Bytes::from_static(event.as_bytes())),
                rx,
            ))
        });
        let mut resp = Response::new(Body::from_stream(events));
        resp.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/event-stream"),
        );
        resp.headers_mut()
            .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        resp
    }

    /// `bounded` means that the key is one of a fixed set. Other keys are cached only while
    /// `prerender_all` runs.
    fn finish(
        &self,
        response: Response,
        ctx: &RequestContext,
        prerender: bool,
        bounded: bool,
        key: String,
    ) -> Response {
        use http_body::Body as _;
        if !prerender
            || !(bounded || self.inner.prerendering.load(Ordering::Relaxed))
            || response.status() != StatusCode::OK
            || !ctx.cookies.set_cookie_headers().is_empty()
            || response.body().size_hint().exact().is_none()
        {
            return response;
        }
        let (parts, body) = response.into_parts();
        let inner = self.inner.clone();
        let bytes = match body_bytes_now(body) {
            Some(b) => b,
            None => return Response::from_parts(parts, Body::empty()),
        };
        inner.prerendered.lock().unwrap().insert(
            key,
            CachedResponse {
                status: parts.status,
                headers: parts.headers.clone(),
                body: bytes.clone(),
            },
        );
        Response::from_parts(parts, Body::from(bytes))
    }

    fn data_context(
        &self,
        ctx: &Arc<RequestContext>,
        route_path: &str,
        base: &str,
    ) -> Arc<RequestContext> {
        let mut url = ctx.url.clone();
        url.set_path(&format!("{base}{route_path}"));
        let pairs: Vec<(String, String)> = ctx
            .url
            .query_pairs()
            .filter(|(k, _)| k != TRAILING_SLASH_PARAM && k != INVALIDATED_PARAM)
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        if pairs.is_empty() {
            url.set_query(None);
        } else {
            url.query_pairs_mut().clear().extend_pairs(pairs);
        }
        let new = Arc::new(RequestContext {
            id: ctx.id,
            url,
            route_id: Mutex::new(None),
            params: Mutex::new(BTreeMap::new()),
            cookies: CookieJar::from_headers(&HeaderMap::new(), ctx.cookies.secure_default()),
            headers: Mutex::new(HeaderMap::new()),
            assets: ctx.assets.clone(),
            base: ctx.base.clone(),
            fetch_depth: ctx.fetch_depth,
        });
        for (name, value) in ctx.cookies.all() {
            new.cookies.add_original(name, value);
        }
        new
    }

    async fn reroute(&self, rt: &Runtime, ctx: &RequestContext) -> Option<String> {
        if !rt.manifest.reroute {
            return None;
        }
        let result = rt
            .pool
            .call("reroute", Value::String(ctx.url.to_string()).to_string())
            .await;
        match result {
            Ok(s) => serde_json::from_str::<Option<String>>(&s)
                .ok()
                .flatten()
                .map(|p| {
                    let base = &rt.manifest.base;
                    strip_base(&p, base).unwrap_or(p)
                }),
            Err(e) => {
                tracing::error!("reroute hook failed: {e}");
                None
            }
        }
    }

    async fn match_route(
        &self,
        rt: &Runtime,
        path: &str,
    ) -> Option<(Route, BTreeMap<String, String>)> {
        'routes: for route in &rt.routes {
            let Some(params) = route.captures(path) else {
                continue;
            };
            for p in &route.def.params {
                let (Some(matcher), Some(value)) = (&p.matcher, params.get(&p.name)) else {
                    continue;
                };
                if value.is_empty() && p.rest {
                    continue;
                }
                let arg = json!([matcher, value]).to_string();
                match rt.pool.call("match_param", arg).await {
                    Ok(s) if s == "true" => {}
                    Ok(_) => continue 'routes,
                    Err(e) => {
                        tracing::error!("parameter matcher {matcher} failed: {e}");
                        continue 'routes;
                    }
                }
            }
            return Some((route.clone(), params));
        }
        None
    }

    fn serve_asset(&self, rt: &Runtime, path: &str, headers: &HeaderMap) -> Option<Response> {
        if path.ends_with('/') || path.contains("/../") || path.contains('\\') {
            return None;
        }
        let file = format!("client{path}");
        let asset = self.inner.assets.get(&file)?;
        let etag = format!("\"{}\"", asset.etag);
        let immutable = path.starts_with(IMMUTABLE_PREFIX);
        if !immutable
            && let Some(inm) = headers
                .get(header::IF_NONE_MATCH)
                .and_then(|v| v.to_str().ok())
            && inm.split(',').any(|t| t.trim() == etag)
        {
            return Some((StatusCode::NOT_MODIFIED, [(header::ETAG, etag)]).into_response());
        }
        let mime = mime_guess::from_path(path).first_or_octet_stream();
        let mut resp = Response::new(Body::from(asset.data.into_owned()));
        let h = resp.headers_mut();
        h.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_str(mime.essence_str())
                .unwrap_or(HeaderValue::from_static("application/octet-stream")),
        );
        if immutable {
            h.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static(IMMUTABLE_CACHE),
            );
        } else {
            h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
            if let Ok(v) = HeaderValue::from_str(&etag) {
                h.insert(header::ETAG, v);
            }
        }
        if path == "/service-worker.js" {
            h.insert(
                "service-worker-allowed",
                HeaderValue::from_str(if rt.manifest.base.is_empty() {
                    "/"
                } else {
                    &rt.manifest.base
                })
                .unwrap(),
            );
        }
        Some(resp)
    }

    /// A position that is not set in `run` only runs when a later load awaits its `Parent`.
    async fn run_server_loads(
        &self,
        rt: &Runtime,
        chain: &[Option<usize>],
        parts: &Parts,
        run: &[bool],
    ) -> (Vec<NodeOutcome>, Vec<PendingStream>) {
        type LoadFuture =
            Shared<BoxFuture<'static, Result<(Arc<NodeData>, Uses), crate::context::SharedError>>>;
        let mut futures: Vec<Option<LoadFuture>> = Vec::with_capacity(chain.len());
        let mut node_streams: Vec<Arc<Mutex<Vec<PendingStream>>>> = Vec::with_capacity(chain.len());
        for node in chain {
            let streams = Arc::new(Mutex::new(Vec::new()));
            node_streams.push(streams.clone());
            let Some(load) = node.and_then(|n| rt.node_loads.get(n).cloned().flatten()) else {
                futures.push(None);
                continue;
            };
            let previous: Vec<LoadFuture> = futures.iter().flatten().cloned().collect();
            let parent = async move {
                let mut merged = Map::new();
                for p in previous {
                    let (data, _) = p.await?;
                    merged.extend(data.map().clone());
                }
                Ok(merged)
            }
            .boxed()
            .shared();
            let uses = Arc::new(Mutex::new(Uses::default()));
            let mut node_parts = parts.clone();
            node_parts.extensions.insert(NodeContext {
                uses: uses.clone(),
                parent: Some(parent),
            });
            let fut = async move {
                let (json, pending) = (load.call)(node_parts)
                    .await
                    .map_err(|e| Arc::new(Mutex::new(e)))?;
                streams.lock().unwrap().extend(pending);
                let uses = uses.lock().unwrap().clone();
                Ok((Arc::new(NodeData::new(json)), uses))
            }
            .boxed()
            .shared();
            futures.push(Some(fut));
        }

        let wanted = futures.iter().enumerate().filter_map(|(i, f)| match f {
            Some(f) if run.get(i).copied().unwrap_or(true) => Some(f.clone()),
            _ => None,
        });
        let results = futures::future::join_all(wanted).await;
        let mut results = results.into_iter();
        let mut streams = Vec::new();
        let outcomes = futures
            .iter()
            .enumerate()
            .map(|(i, f)| match f {
                None => NodeOutcome::None,
                Some(_) if !run.get(i).copied().unwrap_or(true) => NodeOutcome::Skip,
                Some(_) => match results.next().expect("one result per wanted load") {
                    Ok((data, uses)) => {
                        streams.append(&mut node_streams[i].lock().unwrap());
                        NodeOutcome::Data(data, uses)
                    }
                    Err(e) => NodeOutcome::Error(e),
                },
            })
            .collect();
        (outcomes, streams)
    }

    fn stream_chunks(
        &self,
        streams: Vec<PendingStream>,
        parts: &Parts,
        ctx: Arc<RequestContext>,
    ) -> impl futures::Stream<Item = (u32, Value)> + Send + 'static {
        let server = self.clone();
        let parts = parts.clone();
        streams
            .into_iter()
            .map(move |(id, future)| {
                let server = server.clone();
                let parts = parts.clone();
                let ctx = ctx.clone();
                crate::event::CURRENT.scope(ctx.clone(), async move {
                    let chunk = match future.await {
                        Ok(data) => json!({ "data": data }),
                        Err(e) => {
                            let (status, body) = server.error_body(&e, &parts, &ctx);
                            json!({ "error": body, "status": status.as_u16() })
                        }
                    };
                    (id, chunk)
                })
            })
            .collect::<futures::stream::FuturesUnordered<_>>()
    }

    async fn data_response(
        &self,
        rt: &Runtime,
        route: &Route,
        parts: &Parts,
        ctx: &RequestContext,
    ) -> Response {
        let chain = route.chain();
        let flags: Vec<bool> = match ctx_query(parts, INVALIDATED_PARAM) {
            Some(s) => {
                let mut v: Vec<bool> = s.chars().map(|c| c == '1').collect();
                v.resize(chain.len(), false);
                v
            }
            None => vec![true; chain.len()],
        };
        let (outcomes, streams) = self.run_server_loads(rt, &chain, parts, &flags).await;
        let mut nodes = Vec::with_capacity(outcomes.len());
        for outcome in &outcomes {
            nodes.push(match outcome {
                NodeOutcome::None => DataNode::Value(Value::Null),
                NodeOutcome::Skip => DataNode::Value(json!({ "type": "skip" })),
                NodeOutcome::Data(data, uses) => DataNode::Data {
                    kind: "data",
                    data: data.json(),
                    uses,
                },
                NodeOutcome::Error(e) => {
                    let e = clone_error(&e.lock().unwrap());
                    if let Error::Redirect { location, .. } = e {
                        let mut resp = json_response(
                            StatusCode::OK,
                            &json!({ "type": "redirect", "location": location }),
                        );
                        apply_headers(&mut resp, ctx);
                        return resp;
                    }
                    let (status, body) = self.error_body(&e, parts, ctx);
                    DataNode::Value(
                        json!({ "type": "error", "status": status.as_u16(), "error": body }),
                    )
                }
            });
        }
        let first = serde_json::to_string(&DataResponse {
            kind: "data",
            nodes,
        })
        .unwrap_or_default();
        let mut resp = if streams.is_empty() {
            let mut resp = Response::new(Body::from(first));
            resp.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            );
            resp
        } else {
            let ctx_arc = parts
                .extensions
                .get::<Arc<RequestContext>>()
                .cloned()
                .expect("request context");
            let chunks = self
                .stream_chunks(streams, parts, ctx_arc)
                .map(|(id, mut chunk)| {
                    chunk["type"] = json!("chunk");
                    chunk["id"] = json!(id);
                    Ok::<_, std::convert::Infallible>(Bytes::from(format!("{chunk}\n")))
                });
            let body =
                futures::stream::once(std::future::ready(Ok(Bytes::from(format!("{first}\n")))))
                    .chain(chunks);
            let mut resp = Response::new(Body::from_stream(body));
            resp.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static(STREAM_CONTENT_TYPE),
            );
            resp
        };
        resp.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-store"),
        );
        apply_headers(&mut resp, ctx);
        resp
    }

    async fn render_route(
        &self,
        rt: &Runtime,
        route: &Route,
        parts: &Parts,
        ctx: &RequestContext,
        state: PageState,
    ) -> Response {
        let chain = route.chain();
        let options = merged_options(rt, route);
        let csr = options.csr.unwrap_or(true);

        if !options.ssr.unwrap_or(true) {
            let payload = json!({
                "ssr": false,
                "node_ids": [],
                "data": [],
                "form": Value::Null,
                "error": Value::Null,
                "status": 200,
                "params": ctx.params(),
                "route": { "id": route.def.id },
                "fetched": [],
                "env": rt.env,
                "paths": page_paths(rt, &ctx.url).json,
            });
            let paths = page_paths(rt, &ctx.url);
            let html = render_page(
                &rt.manifest,
                &PageParts {
                    head: "",
                    body: "",
                    nodes: &[],
                    payload: Some(&payload.to_string()),
                    nonce: nonce_of(parts),
                    env: &rt.env,
                    dev: self.inner.config.dev,
                    assets: &paths.assets,
                    vite: self.inner.config.vite.as_deref(),
                },
            );
            let mut resp = html_response(StatusCode::OK, html);
            apply_headers(&mut resp, ctx);
            return self.finish_hashed(resp, parts);
        }

        let (outcomes, streams) = self
            .run_server_loads(rt, &chain, parts, &vec![true; chain.len()])
            .await;
        if let Some((pos, err)) = outcomes.iter().enumerate().find_map(|(i, o)| match o {
            NodeOutcome::Error(e) => Some((i, clone_error(&e.lock().unwrap()))),
            _ => None,
        }) {
            if let Error::Redirect { status, location } = err {
                return redirect_response(status, &location, ctx);
            }
            let (status, body) = self.error_body(&err, parts, ctx);
            return self
                .render_error_branch(rt, route, parts, ctx, &outcomes, pos, status, body, csr)
                .await;
        }

        let nodes: Vec<RenderNode> = chain
            .iter()
            .zip(&outcomes)
            .filter_map(|(n, o)| n.map(|n| RenderNode::from_outcome(n, o)))
            .collect();
        let positions: Vec<usize> = chain
            .iter()
            .enumerate()
            .filter(|(_, n)| n.is_some())
            .map(|(i, _)| i)
            .collect();

        match self
            .render_js(
                rt,
                ctx,
                parts,
                route,
                &nodes,
                state.status.unwrap_or(StatusCode::OK),
                Value::Null,
                &state,
                csr,
            )
            .await
        {
            JsOutcome::Page(resp) if streams.is_empty() || !csr => self.finish_hashed(resp, parts),
            JsOutcome::Page(resp) if self.hashed_csp(parts) => {
                self.inline_streams(resp, streams, parts).await
            }
            JsOutcome::Page(resp) => self.stream_page(resp, streams, parts),
            JsOutcome::Redirect(status, location) => redirect_response(status, &location, ctx),
            JsOutcome::Error {
                position,
                status,
                body,
            } => {
                let pos = positions.get(position).copied().unwrap_or(chain.len() - 1);
                self.render_error_branch(rt, route, parts, ctx, &outcomes, pos, status, body, csr)
                    .await
            }
        }
    }

    /// Pages from an earlier `prerender` run have that run's headers, so the current CSP is added
    /// on first use.
    fn with_cached_csp(&self, key: &str, mut cached: CachedResponse) -> CachedResponse {
        let Some(policy) = &self.inner.config.csp else {
            return cached;
        };
        let html = cached
            .headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|ct| ct.starts_with("text/html"));
        if !html || cached.headers.contains_key(header::CONTENT_SECURITY_POLICY) {
            return cached;
        }
        // A page from an earlier run without CSP has no marked scripts, so all are hashed.
        let hashes = inline_script_hashes(&String::from_utf8_lossy(&cached.body), None)
            .iter()
            .map(|h| format!("'sha256-{h}'"))
            .collect::<Vec<_>>()
            .join(" ");
        if let Ok(v) = HeaderValue::from_str(&policy.replace("'nonce'", &hashes)) {
            cached.headers.insert(header::CONTENT_SECURITY_POLICY, v);
            self.inner
                .prerendered
                .lock()
                .unwrap()
                .insert(key.to_owned(), cached.clone());
        }
        cached
    }

    fn hashed_csp(&self, parts: &Parts) -> bool {
        self.inner.config.csp.is_some()
            && (self.inner.config.csp_mode == CspMode::Hash
                || parts.extensions.get::<PrerenderPass>().is_some())
    }

    fn apply_hashed_csp(&self, resp: Response, html: &str, parts: &Parts) -> Response {
        let (Some(policy), Some(marker)) = (&self.inner.config.csp, nonce_of(parts)) else {
            return resp;
        };
        let hashes = inline_script_hashes(html, Some(marker))
            .iter()
            .map(|h| format!("'sha256-{h}'"))
            .collect::<Vec<_>>()
            .join(" ");
        let (mut head, _) = resp.into_parts();
        if let Ok(v) = HeaderValue::from_str(&policy.replace("'nonce'", &hashes)) {
            head.headers.insert(header::CONTENT_SECURITY_POLICY, v);
        }
        head.headers.remove(header::CONTENT_LENGTH);
        let html = html.replace(&format!(" nonce=\"{marker}\""), "");
        Response::from_parts(head, Body::from(html))
    }

    fn finish_hashed(&self, resp: Response, parts: &Parts) -> Response {
        if !self.hashed_csp(parts) {
            return resp;
        }
        let (head, body) = resp.into_parts();
        let Some(bytes) = body_bytes_now(body) else {
            return Response::from_parts(head, Body::empty());
        };
        let html = String::from_utf8_lossy(&bytes).into_owned();
        self.apply_hashed_csp(Response::from_parts(head, Body::empty()), &html, parts)
    }

    /// Scripts that are added after the headers cannot be allowed by hash, so the streamed values
    /// are awaited.
    async fn inline_streams(
        &self,
        resp: Response,
        streams: Vec<PendingStream>,
        parts: &Parts,
    ) -> Response {
        let (head, body) = resp.into_parts();
        let Some(html) = body_bytes_now(body) else {
            return Response::from_parts(head, Body::empty());
        };
        let mut html = String::from_utf8_lossy(&html).into_owned();
        let ctx = parts
            .extensions
            .get::<Arc<RequestContext>>()
            .cloned()
            .expect("request context");
        let nonce = nonce_of(parts)
            .map(|n| format!(" nonce=\"{n}\""))
            .unwrap_or_default();
        let chunks: Vec<(u32, Value)> = self.stream_chunks(streams, parts, ctx).collect().await;
        let scripts: String = chunks
            .iter()
            .map(|(id, chunk)| {
                format!(
                    "<script{nonce}>__svelterust.resolve({id}, {})</script>",
                    crate::html::script_json(&chunk.to_string())
                )
            })
            .collect();
        let split = html.rfind("</body>").unwrap_or(html.len());
        html.insert_str(split, &scripts);
        self.apply_hashed_csp(Response::from_parts(head, Body::empty()), &html, parts)
    }

    fn stream_page(&self, resp: Response, streams: Vec<PendingStream>, parts: &Parts) -> Response {
        let (head, body) = resp.into_parts();
        let Some(html) = body_bytes_now(body) else {
            return Response::from_parts(head, Body::empty());
        };
        let html = String::from_utf8_lossy(&html).into_owned();
        let split = html.rfind("</body>").unwrap_or(html.len());
        let (before, after) = html.split_at(split);
        let (before, after) = (before.to_owned(), after.to_owned());
        let nonce = nonce_of(parts)
            .map(|n| format!(" nonce=\"{n}\""))
            .unwrap_or_default();
        let ctx = parts
            .extensions
            .get::<Arc<RequestContext>>()
            .cloned()
            .expect("request context");
        let scripts = self
            .stream_chunks(streams, parts, ctx)
            .map(move |(id, chunk)| {
                Ok::<_, std::convert::Infallible>(Bytes::from(format!(
                    "<script{nonce}>__svelterust.resolve({id}, {})</script>",
                    crate::html::script_json(&chunk.to_string())
                )))
            });
        let body = futures::stream::once(std::future::ready(Ok(Bytes::from(before))))
            .chain(scripts)
            .chain(futures::stream::once(std::future::ready(Ok(Bytes::from(
                after,
            )))));
        let mut resp = Response::from_parts(head, Body::from_stream(body));
        resp.headers_mut().remove(header::CONTENT_LENGTH);
        resp
    }

    /// `failed` is a position in the page chain.
    #[allow(clippy::too_many_arguments)]
    async fn render_error_branch(
        &self,
        rt: &Runtime,
        route: &Route,
        parts: &Parts,
        ctx: &RequestContext,
        outcomes: &[NodeOutcome],
        failed: usize,
        status: StatusCode,
        body: Value,
        csr: bool,
    ) -> Response {
        let levels = route.def.layouts.len();
        let mut level = if failed >= levels {
            levels as isize - 1
        } else {
            failed as isize - 1
        };
        while level >= 0 && route.def.errors[level as usize].is_none() {
            level -= 1;
        }
        if level < 0 {
            return self.static_error(rt, status, &body, ctx);
        }
        let level = level as usize;
        let mut nodes: Vec<RenderNode> = route.def.layouts[..=level]
            .iter()
            .zip(outcomes)
            .filter_map(|(layout, outcome)| layout.map(|n| RenderNode::from_outcome(n, outcome)))
            .collect();
        nodes.push(RenderNode::empty(
            route.def.errors[level].expect("checked above"),
        ));
        match self
            .render_js(
                rt,
                ctx,
                parts,
                route,
                &nodes,
                status,
                body.clone(),
                &PageState::default(),
                csr,
            )
            .await
        {
            JsOutcome::Page(resp) => self.finish_hashed(resp, parts),
            JsOutcome::Redirect(status, location) => redirect_response(status, &location, ctx),
            JsOutcome::Error {
                body: inner,
                status: inner_status,
                ..
            } => {
                tracing::error!("rendering the error page failed: {inner}");
                self.static_error(rt, inner_status, &body, ctx)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn render_js(
        &self,
        rt: &Runtime,
        ctx: &RequestContext,
        parts: &Parts,
        route: &Route,
        nodes: &[RenderNode],
        status: StatusCode,
        error: Value,
        state: &PageState,
        csr: bool,
    ) -> JsOutcome {
        let form = &state.form;
        let paths = page_paths(rt, &ctx.url);
        let params = ctx.params();
        let route_id = json!({ "id": route.def.id });
        let input = RenderInput {
            request_id: ctx.id,
            url: ctx.url.as_str(),
            route: &route_id,
            params: &params,
            nodes: nodes
                .iter()
                .map(|n| RenderInputNode {
                    index: n.index,
                    server: n.data.as_ref().map(|d| ServerData { data: d.json() }),
                })
                .collect(),
            status: status.as_u16(),
            error: &error,
            form,
            remote_form: &state.remote_form,
            env: &rt.env,
            paths: &paths.json,
        };
        let input = serde_json::to_string(&input).unwrap_or_default();
        let raw = match rt.pool.call("render", input).await {
            Ok(s) => s,
            Err(e) => {
                let (status, body) = self.unexpected(&e.0, "", parts, ctx);
                return JsOutcome::Error {
                    position: nodes.len().saturating_sub(1),
                    status,
                    body,
                };
            }
        };
        let out: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
        match out.get("type").and_then(Value::as_str) {
            Some("page") => {
                let head = out.get("head").and_then(Value::as_str).unwrap_or("");
                let body = out.get("body").and_then(Value::as_str).unwrap_or("");
                let node_ids: Vec<usize> = nodes.iter().map(|n| n.index).collect();
                let empty_list = json!([]);
                let empty_map = json!({});
                let payload = csr.then(|| {
                    serde_json::to_string(&Hydration {
                        ssr: true,
                        node_ids: &node_ids,
                        data: nodes
                            .iter()
                            .map(|n| match &n.data {
                                Some(d) => DataNode::Data {
                                    kind: "data",
                                    data: d.json(),
                                    uses: &n.uses,
                                },
                                None => DataNode::Value(Value::Null),
                            })
                            .collect(),
                        form,
                        error: &error,
                        status: status.as_u16(),
                        params: &params,
                        route: &route_id,
                        fetched: out.get("fetched").unwrap_or(&empty_list),
                        remote: out.get("remote").unwrap_or(&empty_map),
                        remote_form: &state.remote_form,
                        env: &rt.env,
                        paths: &paths.json,
                    })
                    .unwrap_or_default()
                });
                let html = render_page(
                    &rt.manifest,
                    &PageParts {
                        head,
                        body,
                        nodes: &node_ids,
                        payload: payload.as_deref(),
                        nonce: nonce_of(parts),
                        env: &rt.env,
                        dev: self.inner.config.dev,
                        assets: &paths.assets,
                        vite: self.inner.config.vite.as_deref(),
                    },
                );
                let mut resp = html_response(status, html);
                if let Some(headers) = out.get("headers").and_then(Value::as_object) {
                    for (k, v) in headers {
                        if let (Ok(name), Some(Ok(value))) = (
                            http::HeaderName::from_bytes(k.as_bytes()),
                            v.as_str().map(HeaderValue::from_str),
                        ) {
                            resp.headers_mut().insert(name, value);
                        }
                    }
                }
                apply_headers(&mut resp, ctx);
                JsOutcome::Page(resp)
            }
            Some("redirect") => JsOutcome::Redirect(
                StatusCode::from_u16(out["status"].as_u64().unwrap_or(302) as u16)
                    .unwrap_or(StatusCode::FOUND),
                out["location"].as_str().unwrap_or("/").to_owned(),
            ),
            Some("error") => {
                let position = out["position"].as_u64().unwrap_or(0) as usize;
                if out["unexpected"].as_bool() == Some(true) {
                    let (status, body) = self.unexpected(
                        out["message"].as_str().unwrap_or("Error"),
                        out["stack"].as_str().unwrap_or(""),
                        parts,
                        ctx,
                    );
                    JsOutcome::Error {
                        position,
                        status,
                        body,
                    }
                } else {
                    JsOutcome::Error {
                        position,
                        status: StatusCode::from_u16(out["status"].as_u64().unwrap_or(500) as u16)
                            .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
                        body: out["error"].clone(),
                    }
                }
            }
            _ => {
                let (status, body) = self.unexpected(
                    "the server bundle returned an invalid render result",
                    &raw,
                    parts,
                    ctx,
                );
                JsOutcome::Error {
                    position: nodes.len().saturating_sub(1),
                    status,
                    body,
                }
            }
        }
    }

    async fn not_found(&self, rt: &Runtime, parts: Parts, ctx: &RequestContext) -> Response {
        let status = StatusCode::NOT_FOUND;
        let body = json!({ "message": format!("Not Found: {}", ctx.url.path()) });
        if !crate::js::HAS_ENGINE {
            return self.static_error(rt, status, &body, ctx);
        }
        let root = Route::synthetic_root();
        let (outcomes, _) = self.run_server_loads(rt, &[Some(0)], &parts, &[true]).await;
        let layout = match &outcomes[0] {
            NodeOutcome::Error(e) => {
                let e = clone_error(&e.lock().unwrap());
                let (s, b) = self.error_body(&e, &parts, ctx);
                return self.static_error(rt, s, &b, ctx);
            }
            o => RenderNode::from_outcome(0, o),
        };
        let csr = rt.node_options.first().and_then(|o| o.csr).unwrap_or(true);
        match self
            .render_js(
                rt,
                ctx,
                &parts,
                &root,
                &[layout, RenderNode::empty(1)],
                status,
                body.clone(),
                &PageState::default(),
                csr,
            )
            .await
        {
            JsOutcome::Page(resp) => self.finish_hashed(resp, &parts),
            JsOutcome::Redirect(status, location) => redirect_response(status, &location, ctx),
            JsOutcome::Error { .. } => self.static_error(rt, status, &body, ctx),
        }
    }

    fn static_error(
        &self,
        rt: &Runtime,
        status: StatusCode,
        body: &Value,
        ctx: &RequestContext,
    ) -> Response {
        let message = body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("Internal Error");
        let mut resp = html_response(
            status,
            render_error_template(&rt.manifest, status.as_u16(), message, &rt.env),
        );
        apply_headers(&mut resp, ctx);
        resp
    }

    async fn run_action(
        &self,
        rt: &Runtime,
        route: &Route,
        req: Request,
        ctx: &RequestContext,
        actions: Vec<(&'static str, crate::handler::ErasedAction)>,
    ) -> Response {
        let enhanced = req
            .headers()
            .get(ACTION_HEADER)
            .and_then(|v| v.to_str().ok())
            == Some("true");
        let name = ctx
            .url
            .query_pairs()
            .find_map(|(k, _)| k.strip_prefix('/').map(str::to_owned))
            .unwrap_or_else(|| "default".into());
        let named = actions.iter().any(|(n, _)| *n != "default");
        let found = actions
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, a)| a.clone());
        let (head, _) = clone_request_head(&req);

        let outcome = match found {
            Some(action) => (action.call)(req).await.issues_as_failure(),
            None if name == "default" && named => ActionOutcome::Error(crate::error::error(
                400,
                "When using named actions, the default action cannot be used. Post to ?/name instead",
            )),
            None => ActionOutcome::Error(crate::error::error(
                404,
                format!("No action with name '{name}' found"),
            )),
        };

        if enhanced {
            let mut resp = match outcome {
                ActionOutcome::Success(data) => json_response(
                    StatusCode::OK,
                    &json!({ "type": "success", "status": 200, "data": data }),
                ),
                ActionOutcome::Failure(status, data) => json_response(
                    StatusCode::OK,
                    &json!({ "type": "failure", "status": status.as_u16(), "data": data }),
                ),
                ActionOutcome::Error(Error::Redirect { status, location }) => json_response(
                    StatusCode::OK,
                    &json!({ "type": "redirect", "status": status.as_u16(), "location": location }),
                ),
                ActionOutcome::Invalid(_) => {
                    unreachable!("page actions turn issues into a failure")
                }
                ActionOutcome::Error(e) => {
                    let (status, body) = self.error_body(&e, &head, ctx);
                    json_response(
                        status,
                        &json!({ "type": "error", "status": status.as_u16(), "error": body }),
                    )
                }
            };
            apply_headers(&mut resp, ctx);
            return resp;
        }

        match outcome {
            ActionOutcome::Invalid(_) => unreachable!("page actions turn issues into a failure"),
            ActionOutcome::Error(Error::Redirect { status, location }) => {
                redirect_response(status, &location, ctx)
            }
            ActionOutcome::Success(data) => {
                self.render_route(
                    rt,
                    route,
                    &head,
                    ctx,
                    PageState {
                        form: data,
                        ..Default::default()
                    },
                )
                .await
            }
            ActionOutcome::Failure(status, data) => {
                self.render_route(
                    rt,
                    route,
                    &head,
                    ctx,
                    PageState {
                        form: data,
                        status: Some(status),
                        ..Default::default()
                    },
                )
                .await
            }
            ActionOutcome::Error(e) => {
                let (status, body) = self.error_body(&e, &head, ctx);
                let chain = route.chain();
                let (outcomes, _) = self
                    .run_server_loads(rt, &chain, &head, &vec![true; chain.len()])
                    .await;
                let csr = merged_options(rt, route).csr.unwrap_or(true);
                self.render_error_branch(
                    rt,
                    route,
                    &head,
                    ctx,
                    &outcomes,
                    route.def.layouts.len(),
                    status,
                    body,
                    csr,
                )
                .await
            }
        }
    }

    async fn remote(
        &self,
        id: &str,
        path_payload: Option<Value>,
        req: Request,
        ctx: &RequestContext,
    ) -> Response {
        let key = cache_key(&req);
        let method = req.method().clone();
        if method == Method::POST
            && self.inner.config.check_origin
            && !same_origin(req.headers(), &ctx.url)
        {
            return self.forbidden_cross_site(&req);
        }
        let rt = self.runtime();
        if let Some(kind) = rt.manifest.js_remote(id) {
            return self.js_remote(&rt, id, kind, path_payload, req, ctx).await;
        }
        if let Some(socket) = self.inner.bindings.sockets.get(id).cloned() {
            return self.remote_socket(id, socket, req, ctx).await;
        }
        let (head, _) = clone_request_head(&req);
        if let Some(form) = self.inner.bindings.remote_forms.get(id).cloned() {
            if method != Method::POST {
                return remote_json(
                    StatusCode::METHOD_NOT_ALLOWED,
                    json!({ "type": "error", "status": 405, "error": { "message": "Remote forms only accept POST" } }),
                    ctx,
                );
            }
            let (req, input) = match buffer_form(req, self.inner.body_limit).await {
                Ok(buffered) => buffered,
                Err((status, message)) => {
                    return remote_json(
                        status,
                        json!({ "type": "error", "status": status.as_u16(), "error": { "message": message } }),
                        ctx,
                    );
                }
            };
            let req = match self.validate_form(id, req, input).await {
                Ok(req) => req,
                Err(issues) => {
                    return remote_json(
                        StatusCode::OK,
                        json!({ "type": "result", "result": { "type": "invalid", "status": 400, "issues": issues } }),
                        ctx,
                    );
                }
            };
            let result = match (form.call)(req).await {
                ActionOutcome::Success(data) => {
                    json!({ "type": "success", "status": 200, "data": data })
                }
                ActionOutcome::Failure(status, data) => {
                    json!({ "type": "failure", "status": status.as_u16(), "data": data })
                }
                ActionOutcome::Invalid(issues) => {
                    json!({ "type": "invalid", "status": 400, "issues": issues })
                }
                ActionOutcome::Error(e) => return self.remote_error(e, &head, ctx),
            };
            return remote_json(
                StatusCode::OK,
                json!({ "type": "result", "result": result }),
                ctx,
            );
        }
        let Some(remote) = self.inner.bindings.remotes.get(id).cloned() else {
            return remote_json(
                StatusCode::NOT_FOUND,
                json!({ "type": "error", "status": 404, "error": { "message": format!("No remote function {id}") } }),
                ctx,
            );
        };
        if remote.kind == RemoteKind::Prerender
            && matches!(method, Method::GET | Method::HEAD)
            && req.extensions().get::<PrerenderPass>().is_none()
        {
            return self.handle_boxed(prerender_request(&req)).await;
        }
        let (mut parts, body) = req.into_parts();
        let payload = match (remote.kind, &method) {
            (
                RemoteKind::Query
                | RemoteKind::QueryBatch
                | RemoteKind::Prerender
                | RemoteKind::QueryLive,
                &Method::GET | &Method::HEAD,
            ) => match (
                path_payload,
                ctx_query(&parts, "payload").filter(|p| !p.is_empty()),
            ) {
                (Some(p), _) => p,
                (None, Some(p)) => serde_json::from_str(&p).unwrap_or(Value::Null),
                (None, None) => Value::Null,
            },
            (RemoteKind::Command, &Method::POST) => {
                let bytes = match read_body(body, self.inner.body_limit).await {
                    Ok(bytes) => bytes,
                    Err((status, message)) => {
                        return remote_json(
                            status,
                            json!({ "type": "error", "status": status.as_u16(), "error": { "message": message } }),
                            ctx,
                        );
                    }
                };
                serde_json::from_slice::<Value>(&bytes)
                    .ok()
                    .and_then(|v| v.get("payload").cloned())
                    .unwrap_or(Value::Null)
            }
            _ => {
                let allowed = if remote.kind == RemoteKind::Command {
                    "POST"
                } else {
                    "GET"
                };
                let mut resp = remote_json(
                    StatusCode::METHOD_NOT_ALLOWED,
                    json!({ "type": "error", "status": 405, "error": { "message": format!("Use {allowed} for this remote function") } }),
                    ctx,
                );
                resp.headers_mut()
                    .insert(header::ALLOW, HeaderValue::from_static(allowed));
                return resp;
            }
        };
        let payload = match self.validate_payload(id, remote.kind, payload).await {
            Ok(value) => value,
            Err(issues) => {
                return remote_json(
                    StatusCode::BAD_REQUEST,
                    json!({ "type": "error", "status": 400, "error": { "message": "Invalid argument", "issues": issues } }),
                    ctx,
                );
            }
        };
        if remote.kind == RemoteKind::Prerender {
            let key = key.clone();
            if let Some(cached) = self.inner.prerendered.lock().unwrap().get(&key).cloned() {
                return cached.into_response();
            }
            let bounded = payload.is_null();
            parts.extensions.insert(RemotePayload(payload));
            return match (remote.call)(parts.clone()).await {
                Ok(result) => {
                    let resp = remote_json(
                        StatusCode::OK,
                        json!({ "type": "result", "result": result }),
                        ctx,
                    );
                    self.finish(resp, ctx, true, bounded, key)
                }
                Err(e) => self.remote_error(e, &parts, ctx),
            };
        }
        if let (RemoteKind::QueryLive, Some(live)) = (remote.kind, remote.live.clone())
            && accepts_event_stream(parts.headers.get(header::ACCEPT))
        {
            parts.extensions.insert(RemotePayload(payload));
            return match live(parts.clone()).await {
                Ok(values) => self.live_response(values, parts, ctx),
                Err(e) => self.remote_error(e, &parts, ctx),
            };
        }
        let expected = match (&remote.kind, &payload) {
            (RemoteKind::QueryBatch, Value::Array(args)) => Some(args.len()),
            (RemoteKind::QueryBatch, _) => {
                return remote_json(
                    StatusCode::BAD_REQUEST,
                    json!({ "type": "error", "status": 400, "error": { "message": "A batch query takes an array of arguments" } }),
                    ctx,
                );
            }
            _ => None,
        };
        parts.extensions.insert(RemotePayload(payload));
        match (remote.call)(parts.clone()).await {
            Ok(result) if expected.is_some_and(|n| result.as_array().map(Vec::len) != Some(n)) => {
                let message = format!("batch query {id} must return one result per argument");
                let (status, body) = self.unexpected(&message, "", &parts, ctx);
                remote_json(
                    status,
                    json!({ "type": "error", "status": status.as_u16(), "error": body }),
                    ctx,
                )
            }
            Ok(result) => remote_json(
                StatusCode::OK,
                json!({ "type": "result", "result": result }),
                ctx,
            ),
            Err(e) => self.remote_error(e, &parts, ctx),
        }
    }

    async fn js_remote(
        &self,
        rt: &Runtime,
        id: &str,
        kind: JsRemoteKind,
        path_payload: Option<Value>,
        req: Request,
        ctx: &RequestContext,
    ) -> Response {
        let key = cache_key(&req);
        let method = req.method().clone();
        let allowed = match kind {
            JsRemoteKind::Command | JsRemoteKind::Form => Method::POST,
            _ => Method::GET,
        };
        if method != allowed && !(allowed == Method::GET && method == Method::HEAD) {
            let mut resp = remote_json(
                StatusCode::METHOD_NOT_ALLOWED,
                json!({ "type": "error", "status": 405, "error": { "message": format!("Use {allowed} for this remote function") } }),
                ctx,
            );
            if let Ok(value) = HeaderValue::from_str(allowed.as_str()) {
                resp.headers_mut().insert(header::ALLOW, value);
            }
            return resp;
        }
        if kind == JsRemoteKind::Prerender && req.extensions().get::<PrerenderPass>().is_none() {
            return self.handle_boxed(prerender_request(&req)).await;
        }
        if kind == JsRemoteKind::Prerender
            && let Some(cached) = self.inner.prerendered.lock().unwrap().get(&key).cloned()
        {
            return cached.into_response();
        }
        let (parts, payload, fields) = match kind {
            JsRemoteKind::Form => {
                let (req, fields) = match buffer_form(req, self.inner.body_limit).await {
                    Ok(buffered) => buffered,
                    Err((status, message)) => {
                        return remote_json(
                            status,
                            json!({ "type": "error", "status": status.as_u16(), "error": { "message": message } }),
                            ctx,
                        );
                    }
                };
                (req.into_parts().0, None, Some(fields))
            }
            JsRemoteKind::Command => {
                let (parts, body) = req.into_parts();
                let bytes = match read_body(body, self.inner.body_limit).await {
                    Ok(bytes) => bytes,
                    Err((status, message)) => {
                        return remote_json(
                            status,
                            json!({ "type": "error", "status": status.as_u16(), "error": { "message": message } }),
                            ctx,
                        );
                    }
                };
                let payload = serde_json::from_slice::<Value>(&bytes)
                    .ok()
                    .and_then(|v| v.get("payload").cloned());
                (parts, payload, None)
            }
            _ => {
                let parts = req.into_parts().0;
                let payload = path_payload.or_else(|| {
                    ctx_query(&parts, "payload")
                        .filter(|p| !p.is_empty())
                        .map(|p| serde_json::from_str(&p).unwrap_or(Value::Null))
                });
                (parts, payload, None)
            }
        };
        let bounded = payload.is_none();
        match self
            .call_js_remote(rt, id, &parts, ctx, payload, fields)
            .await
        {
            Ok(outcome) => {
                let mut body = json!({ "type": "result", "result": outcome.result });
                if outcome.refreshes.as_object().is_some_and(|r| !r.is_empty()) {
                    body["refreshes"] = outcome.refreshes;
                }
                let resp = remote_json(StatusCode::OK, body, ctx);
                if kind == JsRemoteKind::Prerender {
                    self.finish(resp, ctx, true, bounded, key)
                } else {
                    resp
                }
            }
            Err(e) => self.remote_error(e, &parts, ctx),
        }
    }

    async fn call_js_remote(
        &self,
        rt: &Runtime,
        id: &str,
        parts: &Parts,
        ctx: &RequestContext,
        payload: Option<Value>,
        fields: Option<Value>,
    ) -> Result<JsRemoteOutcome, Error> {
        let headers: Vec<(&str, &str)> = parts
            .headers
            .iter()
            .filter_map(|(k, v)| v.to_str().ok().map(|v| (k.as_str(), v)))
            .collect();
        let mut input = json!({
            "request_id": ctx.id,
            "id": id,
            "url": ctx.url.to_string(),
            "method": parts.method.as_str(),
            "headers": headers,
            "cookies": ctx.cookies.all(),
            "secure_cookies": ctx.cookies.secure_default(),
            "client_address": crate::extract::configured_client_address(parts)
                .map(|ip| ip.to_string())
                .unwrap_or_default(),
        });
        if let Some(payload) = payload {
            input["payload"] = payload;
        }
        if let Some(fields) = fields {
            input["fields"] = fields;
        }
        let out: Value = match rt.pool.call("call_remote", input.to_string()).await {
            Ok(s) => serde_json::from_str(&s).unwrap_or(Value::Null),
            Err(e) => return Err(Error::Unexpected(Box::new(e))),
        };
        for cookie in out["cookies"].as_array().into_iter().flatten() {
            if let Some(Ok(cookie)) = cookie.as_str().map(|c| cookie::Cookie::parse(c.to_owned())) {
                ctx.cookies.add(cookie);
            }
        }
        for (name, value) in out["headers"].as_object().into_iter().flatten() {
            if let (Ok(name), Some(Ok(value))) = (
                header::HeaderName::from_bytes(name.as_bytes()),
                value.as_str().map(HeaderValue::from_str),
            ) {
                ctx.headers.lock().unwrap().insert(name, value);
            }
        }
        let status = |fallback: StatusCode| {
            out["status"]
                .as_u64()
                .and_then(|s| u16::try_from(s).ok())
                .and_then(|s| StatusCode::from_u16(s).ok())
                .unwrap_or(fallback)
        };
        match out["type"].as_str() {
            Some("result") => Ok(JsRemoteOutcome {
                result: out["result"].clone(),
                input: out.get("input").cloned().unwrap_or(json!({})),
                refreshes: out.get("refreshes").cloned().unwrap_or(json!({})),
            }),
            Some("redirect") => Err(Error::Redirect {
                status: status(StatusCode::SEE_OTHER),
                location: out["location"].as_str().unwrap_or("/").to_owned(),
            }),
            Some("error") => Err(Error::Http {
                status: status(StatusCode::INTERNAL_SERVER_ERROR),
                body: out["error"].clone(),
            }),
            _ => Err(Error::Unexpected(Box::new(JsRemoteError {
                message: out["message"]
                    .as_str()
                    .unwrap_or("remote function failed")
                    .to_owned(),
                stack: out["stack"].as_str().unwrap_or_default().to_owned(),
            }))),
        }
    }

    /// The schema's output replaces the value. For a batch query, each argument is validated.
    async fn validate_payload(
        &self,
        id: &str,
        kind: RemoteKind,
        payload: Value,
    ) -> Result<Value, Value> {
        let rt = self.runtime();
        if !rt.manifest.remote_schemas.iter().any(|s| s == id) {
            return Ok(payload);
        }
        match (kind, payload) {
            (RemoteKind::QueryBatch, Value::Array(args)) => {
                let mut out = Vec::with_capacity(args.len());
                for arg in args {
                    out.push(self.run_schema(&rt, id, arg).await?);
                }
                Ok(Value::Array(out))
            }
            (_, payload) => self.run_schema(&rt, id, payload).await,
        }
    }

    async fn validate_form(
        &self,
        id: &str,
        mut req: Request,
        input: Value,
    ) -> Result<Request, Value> {
        let rt = self.runtime();
        if rt.manifest.remote_schemas.iter().any(|s| s == id) {
            let output = self.run_schema(&rt, id, input).await?;
            req.extensions_mut()
                .insert(crate::extract::ValidatedInput(output));
        }
        Ok(req)
    }

    async fn run_schema(&self, rt: &Runtime, id: &str, value: Value) -> Result<Value, Value> {
        let input = json!({ "id": id, "value": value }).to_string();
        let out: Value = match rt.pool.call("validate_remote", input).await {
            Ok(s) => serde_json::from_str(&s).unwrap_or(Value::Null),
            Err(e) => {
                return Err(json!([{ "path": [], "message": format!("validation failed: {e}") }]));
            }
        };
        match out.get("issues") {
            Some(issues) => Err(issues.clone()),
            None => Ok(out.get("value").cloned().unwrap_or(Value::Null)),
        }
    }

    /// Uses the events of SvelteKit's `query.live`: `result`, `redirect` and `error`.
    fn live_response(&self, values: LiveStream, parts: Parts, ctx: &RequestContext) -> Response {
        let server = self.clone();
        let error_ctx = parts.extensions.get::<Arc<RequestContext>>().cloned();
        let mut last: Option<String> = None;
        let events = values
            .take_until(self.stopped())
            .scan(false, |failed, item| {
                let item = if *failed { None } else { Some(item) };
                *failed |= matches!(item, Some(Err(_)));
                std::future::ready(item)
            })
            .filter_map(move |item| {
                let event = match item {
                    Ok(value) => {
                        let result = value.to_string();
                        if last.as_deref() == Some(result.as_str()) {
                            None
                        } else {
                            last = Some(result);
                            Some(json!({ "type": "result", "result": value }))
                        }
                    }
                    Err(Error::Redirect { status, location }) => Some(
                        json!({ "type": "redirect", "status": status.as_u16(), "location": location }),
                    ),
                    Err(e) => {
                        let (status, body) = match &error_ctx {
                            Some(ctx) => server.error_body(&e, &parts, ctx),
                            None => (StatusCode::INTERNAL_SERVER_ERROR, json!({ "message": "Internal Error" })),
                        };
                        Some(json!({ "type": "error", "status": status.as_u16(), "error": body }))
                    }
                };
                std::future::ready(event.map(|e| Event::default().data(e.to_string())))
            });
        let mut resp = crate::sse::sse(events);
        resp.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-store"),
        );
        apply_headers(&mut resp, ctx);
        resp
    }

    /// Browsers do not apply CORS to WebSocket handshakes, so a cross-site `Origin` must be
    /// refused here.
    async fn remote_socket(
        &self,
        id: &str,
        socket: ErasedSocket,
        req: Request,
        ctx: &RequestContext,
    ) -> Response {
        if self.inner.config.check_origin && !same_origin(req.headers(), &ctx.url) {
            return json_response(
                StatusCode::FORBIDDEN,
                &json!({ "type": "error", "status": 403, "error": { "message": "Cross-site WebSocket connections are forbidden" } }),
            );
        }
        let (mut parts, _) = req.into_parts();
        if parts.method != Method::GET {
            let mut resp = remote_json(
                StatusCode::METHOD_NOT_ALLOWED,
                json!({ "type": "error", "status": 405, "error": { "message": "Use GET to open a remote socket" } }),
                ctx,
            );
            resp.headers_mut()
                .insert(header::ALLOW, HeaderValue::from_static("GET"));
            return resp;
        }
        let payload = ctx_query(&parts, "payload")
            .filter(|p| !p.is_empty())
            .map(|p| serde_json::from_str(&p).unwrap_or(Value::Null))
            .unwrap_or(Value::Null);
        let payload = match self.validate_payload(id, RemoteKind::Query, payload).await {
            Ok(value) => value,
            Err(issues) => {
                return remote_json(
                    StatusCode::BAD_REQUEST,
                    json!({ "type": "error", "status": 400, "error": { "message": "Invalid argument", "issues": issues } }),
                    ctx,
                );
            }
        };
        parts.extensions.insert(RemotePayload(payload));
        parts
            .extensions
            .insert(crate::socket::Stopped::new(self.stopped()));
        match (socket.upgrade)(parts.clone()).await {
            Ok(mut resp) => {
                apply_headers(&mut resp, ctx);
                resp
            }
            Err(e) => self.remote_error(e, &parts, ctx),
        }
    }

    fn remote_error(&self, e: Error, parts: &Parts, ctx: &RequestContext) -> Response {
        if let Error::Redirect { status, location } = e {
            return remote_json(
                StatusCode::OK,
                json!({ "type": "redirect", "status": status.as_u16(), "location": location }),
                ctx,
            );
        }
        let (status, body) = self.error_body(&e, parts, ctx);
        remote_json(
            status,
            json!({ "type": "error", "status": status.as_u16(), "error": body }),
            ctx,
        )
    }

    async fn remote_form_page(
        &self,
        rt: &Runtime,
        route: &Route,
        id: &str,
        req: Request,
        ctx: &RequestContext,
    ) -> Response {
        let (head, _) = clone_request_head(&req);
        if rt.manifest.js_remote(id) == Some(JsRemoteKind::Form) {
            return self.js_remote_form_page(rt, route, id, req, ctx).await;
        }
        let Some(form) = self.inner.bindings.remote_forms.get(id).cloned() else {
            return (StatusCode::NOT_FOUND, format!("No remote form {id}")).into_response();
        };
        let (req, input) = match buffer_form(req, self.inner.body_limit).await {
            Ok(buffered) => buffered,
            Err((status, message)) => return (status, message).into_response(),
        };
        let validated = self.validate_form(id, req, input.clone()).await;
        let (result, status) = match validated {
            Err(issues) => (
                json!({ "type": "invalid", "status": 400, "issues": issues }),
                StatusCode::BAD_REQUEST,
            ),
            Ok(req) => match (form.call)(req).await {
                ActionOutcome::Success(data) => (
                    json!({ "type": "success", "status": 200, "data": data }),
                    StatusCode::OK,
                ),
                ActionOutcome::Failure(status, data) => (
                    json!({ "type": "failure", "status": status.as_u16(), "data": data }),
                    status,
                ),
                ActionOutcome::Invalid(issues) => (
                    json!({ "type": "invalid", "status": 400, "issues": issues }),
                    StatusCode::BAD_REQUEST,
                ),
                ActionOutcome::Error(Error::Redirect { status, location }) => {
                    return redirect_response(status, &location, ctx);
                }
                ActionOutcome::Error(e) => {
                    return self.remote_form_error(rt, route, &head, ctx, e).await;
                }
            },
        };
        let state = PageState {
            status: Some(status),
            // Submitted values come back only when they need correcting, as an enhanced form
            // resets after a success.
            remote_form: json!({
                "id": id,
                "input": if result["type"] == "success" { json!({}) } else { input },
                "result": result,
            }),
            ..Default::default()
        };
        self.render_route(rt, route, &head, ctx, state).await
    }

    async fn js_remote_form_page(
        &self,
        rt: &Runtime,
        route: &Route,
        id: &str,
        req: Request,
        ctx: &RequestContext,
    ) -> Response {
        let (req, fields) = match buffer_form(req, self.inner.body_limit).await {
            Ok(buffered) => buffered,
            Err((status, message)) => return (status, message).into_response(),
        };
        let head = req.into_parts().0;
        let outcome = match self
            .call_js_remote(rt, id, &head, ctx, None, Some(fields))
            .await
        {
            Ok(outcome) => outcome,
            Err(Error::Redirect { status, location }) => {
                return redirect_response(status, &location, ctx);
            }
            Err(e) => return self.remote_form_error(rt, route, &head, ctx, e).await,
        };
        let status = outcome.result["status"]
            .as_u64()
            .and_then(|s| u16::try_from(s).ok())
            .and_then(|s| StatusCode::from_u16(s).ok())
            .unwrap_or(StatusCode::OK);
        let success = outcome.result["type"] == "success";
        let state = PageState {
            status: Some(status),
            remote_form: json!({
                "id": id,
                "input": if success { json!({}) } else { outcome.input },
                "result": outcome.result,
            }),
            ..Default::default()
        };
        self.render_route(rt, route, &head, ctx, state).await
    }

    async fn remote_form_error(
        &self,
        rt: &Runtime,
        route: &Route,
        head: &Parts,
        ctx: &RequestContext,
        e: Error,
    ) -> Response {
        let (status, body) = self.error_body(&e, head, ctx);
        let chain = route.chain();
        let (outcomes, _) = self
            .run_server_loads(rt, &chain, head, &vec![true; chain.len()])
            .await;
        let csr = merged_options(rt, route).csr.unwrap_or(true);
        self.render_error_branch(
            rt,
            route,
            head,
            ctx,
            &outcomes,
            route.def.layouts.len(),
            status,
            body,
            csr,
        )
        .await
    }

    fn no_actions(&self, req: &Request) -> Response {
        let enhanced = req
            .headers()
            .get(ACTION_HEADER)
            .and_then(|v| v.to_str().ok())
            == Some("true");
        let message = "POST method not allowed. No form actions exist for this page";
        if enhanced {
            return json_response(
                StatusCode::METHOD_NOT_ALLOWED,
                &json!({ "type": "error", "status": 405, "error": { "message": message } }),
            );
        }
        let mut resp = (StatusCode::METHOD_NOT_ALLOWED, message).into_response();
        resp.headers_mut()
            .insert(header::ALLOW, HeaderValue::from_static("GET, HEAD"));
        resp
    }

    fn forbidden_cross_site(&self, req: &Request) -> Response {
        let message = format!("Cross-site {} form submissions are forbidden", req.method());
        if req.headers().get(ACTION_HEADER).is_some() || !accepts_html(req.headers()) {
            return json_response(
                StatusCode::FORBIDDEN,
                &json!({ "type": "error", "status": 403, "error": { "message": message } }),
            );
        }
        (StatusCode::FORBIDDEN, message).into_response()
    }

    fn error_body(&self, e: &Error, parts: &Parts, ctx: &RequestContext) -> (StatusCode, Value) {
        match e {
            Error::Http { status, body } => (*status, body.clone()),
            Error::Redirect { status, .. } => (*status, json!({ "message": "Redirect" })),
            Error::Response(r) => {
                let status = r.status();
                let message = status.canonical_reason().unwrap_or("Error");
                if status.is_server_error() {
                    self.unexpected(message, "", parts, ctx)
                } else {
                    (status, json!({ "message": message }))
                }
            }
            Error::Unexpected(inner) => {
                self.unexpected(&inner.to_string(), &format!("{inner:?}"), parts, ctx)
            }
        }
    }

    fn unexpected(
        &self,
        message: &str,
        details: &str,
        parts: &Parts,
        ctx: &RequestContext,
    ) -> (StatusCode, Value) {
        let status = StatusCode::INTERNAL_SERVER_ERROR;
        let info = UnexpectedError {
            message: message.to_owned(),
            details: details.to_owned(),
            status: status.as_u16(),
            method: parts.method.to_string(),
            url: ctx.url.to_string(),
            route_id: ctx.route_id(),
        };
        let body = match &self.inner.bindings.handle_error {
            Some(hook) => hook(&info),
            None => {
                tracing::error!(url = %info.url, route = ?info.route_id, "{message}\n{details}");
                None
            }
        };
        (
            status,
            body.unwrap_or_else(|| json!({ "message": "Internal Error" })),
        )
    }

    /// Links are absolute, because a static host serves this page at every depth.
    pub(crate) fn fallback_page(&self) -> String {
        let rt = self.runtime();
        let payload = json!({
            "ssr": false,
            "node_ids": [],
            "data": [],
            "form": Value::Null,
            "error": Value::Null,
            "status": 200,
            "params": {},
            "route": { "id": Value::Null },
            "fetched": [],
            "env": rt.env,
        });
        render_page(
            &rt.manifest,
            &PageParts {
                head: "",
                body: "",
                nodes: &[],
                payload: Some(&payload.to_string()),
                nonce: None,
                env: &rt.env,
                dev: false,
                assets: crate::html::assets_base(&rt.manifest),
                vite: None,
            },
        )
    }

    pub(crate) fn unprerenderable_routes(&self) -> Vec<String> {
        let rt = self.runtime();
        let rendered = self.inner.prerendered.lock().unwrap();
        rt.routes
            .iter()
            .filter(|r| r.def.page.is_some())
            .filter(|r| {
                merged_options(&rt, r).prerender != Some(true)
                    || (!r.def.params.is_empty()
                        && !rendered
                            .keys()
                            .any(|k| r.captures(&decode_pathname(k)).is_some()))
            })
            .map(|r| r.def.id.clone())
            .collect()
    }

    async fn prerenderable(&self, rt: &Runtime, path: &str) -> bool {
        let Some(path) = strip_base(path, &rt.manifest.base) else {
            return false;
        };
        match self.match_route(rt, &decode_pathname(&path)).await {
            Some((route, _)) => {
                route.def.page.is_some() && merged_options(rt, &route).prerender == Some(true)
            }
            None => false,
        }
    }

    pub(crate) async fn prerender_all(&self) {
        self.inner.prerendering.store(true, Ordering::Relaxed);
        self.crawl_prerendered().await;
        self.inner.prerendering.store(false, Ordering::Relaxed);
        tracing::info!(
            "prerendered {} pages",
            self.inner.prerendered.lock().unwrap().len()
        );
    }

    async fn crawl_prerendered(&self) {
        let rt = self.runtime();
        let mut queue: Vec<String> = Vec::new();
        for route in &rt.routes {
            if route.def.page.is_none() || merged_options(&rt, route).prerender != Some(true) {
                continue;
            }
            if route.def.params.is_empty() {
                queue.push(format!(
                    "{}{}",
                    rt.manifest.base,
                    fill_route(&route.def.id, &BTreeMap::new()).unwrap_or_default()
                ));
            } else {
                let mut all = Vec::new();
                if let Some(entries) = self.inner.bindings.entries.get(route.def.id.as_str()) {
                    all.extend(entries().await);
                }
                if let Some(page) = route
                    .def
                    .page
                    .filter(|p| rt.node_entries.get(*p).copied().unwrap_or(false))
                {
                    match rt.pool.call("entries", page.to_string()).await {
                        Ok(s) => {
                            all.extend(serde_json::from_str::<Vec<Value>>(&s).unwrap_or_default())
                        }
                        Err(e) => tracing::error!("entries() of {} failed: {e}", route.def.id),
                    }
                }
                for params in all {
                    let map: BTreeMap<String, String> =
                        serde_json::from_value(params).unwrap_or_default();
                    if let Some(path) = fill_route(&route.def.id, &map) {
                        queue.push(format!("{}{path}", rt.manifest.base));
                    }
                }
            }
        }
        let mut seen = std::collections::HashSet::new();
        while let Some(path) = queue.pop() {
            if !seen.insert(path.clone()) || !self.prerenderable(&rt, &path).await {
                continue;
            }
            let Ok(req) = Request::builder()
                .uri(&path)
                .header(header::ACCEPT, "text/html")
                .body(Body::empty())
            else {
                continue;
            };
            let resp = self.handle(req).await;
            if resp.status() != StatusCode::OK {
                continue;
            }
            let Ok(bytes) = resp.into_body().collect().await.map(|b| b.to_bytes()) else {
                continue;
            };
            let data_path = format!("{}{DATA_SUFFIX}", path.trim_end_matches('/'));
            if let Ok(data_req) = Request::builder().uri(&data_path).body(Body::empty()) {
                let _ = self.handle(data_req).await.into_body().collect().await;
            }
            let html = String::from_utf8_lossy(&bytes);
            for href in find_links(&html) {
                if href.starts_with('/')
                    && !href.starts_with("//")
                    && !href.starts_with(&format!("{}/_app/", rt.manifest.base))
                {
                    let href = href.split(['#', '?']).next().unwrap_or("").to_owned();
                    if !seen.contains(&href) {
                        queue.push(href);
                    }
                }
            }
        }
    }
}

enum NodeOutcome {
    None,
    Skip,
    Data(Arc<NodeData>, Uses),
    Error(crate::context::SharedError),
}

struct RenderNode {
    index: usize,
    data: Option<Arc<NodeData>>,
    uses: Uses,
}

#[derive(Serialize)]
struct RenderInput<'a> {
    request_id: u64,
    url: &'a str,
    route: &'a Value,
    params: &'a BTreeMap<String, String>,
    nodes: Vec<RenderInputNode<'a>>,
    status: u16,
    error: &'a Value,
    form: &'a Value,
    remote_form: &'a Value,
    env: &'a BTreeMap<String, String>,
    paths: &'a Value,
}

#[derive(Serialize)]
struct RenderInputNode<'a> {
    index: usize,
    server: Option<ServerData<'a>>,
}

#[derive(Serialize)]
struct ServerData<'a> {
    data: &'a serde_json::value::RawValue,
}

#[derive(Serialize)]
struct Hydration<'a> {
    ssr: bool,
    node_ids: &'a [usize],
    data: Vec<DataNode<'a>>,
    form: &'a Value,
    error: &'a Value,
    status: u16,
    params: &'a BTreeMap<String, String>,
    route: &'a Value,
    fetched: &'a Value,
    remote: &'a Value,
    remote_form: &'a Value,
    env: &'a BTreeMap<String, String>,
    paths: &'a Value,
}

#[derive(Serialize)]
#[serde(untagged)]
enum DataNode<'a> {
    Data {
        #[serde(rename = "type")]
        kind: &'static str,
        data: &'a serde_json::value::RawValue,
        uses: &'a Uses,
    },
    Value(Value),
}

#[derive(Serialize)]
struct DataResponse<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    nodes: Vec<DataNode<'a>>,
}

impl RenderNode {
    fn from_outcome(index: usize, o: &NodeOutcome) -> Self {
        match o {
            NodeOutcome::Data(d, uses) => Self {
                index,
                data: Some(d.clone()),
                uses: uses.clone(),
            },
            _ => Self::empty(index),
        }
    }

    fn empty(index: usize) -> Self {
        Self {
            index,
            data: None,
            uses: Uses::default(),
        }
    }
}

enum JsOutcome {
    Page(Response),
    Redirect(StatusCode, String),
    Error {
        position: usize,
        status: StatusCode,
        body: Value,
    },
}

#[derive(Default)]
struct PageState {
    form: Value,
    status: Option<StatusCode>,
    /// `{ id, result }`.
    remote_form: Value,
}

#[derive(Clone)]
struct Nonce(String);

struct PagePaths {
    assets: String,
    json: Value,
}

fn page_paths(rt: &Runtime, url: &url::Url) -> PagePaths {
    let manifest = &rt.manifest;
    let absolute_assets = crate::html::assets_base(manifest).to_owned();
    if !manifest.relative {
        return PagePaths {
            assets: absolute_assets,
            json: Value::Null,
        };
    }
    let rel = relative_root(url.path(), &manifest.base);
    let external =
        manifest.assets.starts_with("http://") || manifest.assets.starts_with("https://");
    let assets = if external {
        absolute_assets
    } else {
        rel.clone()
    };
    PagePaths {
        json: json!({ "base": rel, "assets": assets }),
        assets,
    }
}

/// `.` for `/about` and `..` for `/blog/a`.
fn relative_root(path: &str, base: &str) -> String {
    let inside = strip_base(path, base).unwrap_or_else(|| path.to_owned());
    let depth = inside.matches('/').count().saturating_sub(1);
    if depth == 0 {
        ".".to_owned()
    } else {
        vec![".."; depth].join("/")
    }
}

fn is_html(resp: &Response) -> bool {
    resp.headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.starts_with("text/html"))
}

/// Base64 SHA-256 of each inline script. With `marker`, only scripts with that nonce are included.
fn inline_script_hashes(html: &str, marker: Option<&str>) -> Vec<String> {
    let marker = marker.map(|m| format!(" nonce=\"{m}\""));
    use sha2::Digest;
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(start) = rest.find("<script") {
        let after = &rest[start..];
        let Some(tag_end) = after.find('>') else {
            break;
        };
        let tag = &after[..tag_end];
        let content_start = tag_end + 1;
        let Some(close) = after[content_start..].find("</script>") else {
            break;
        };
        let marked = marker.as_deref().is_none_or(|m| tag.contains(m));
        if marked && !tag.contains(" src=") {
            let content = &after[content_start..content_start + close];
            out.push(
                base64::engine::general_purpose::STANDARD
                    .encode(sha2::Sha256::digest(content.as_bytes())),
            );
        }
        rest = &after[content_start + close + "</script>".len()..];
    }
    out
}

fn nonce_of(parts: &Parts) -> Option<&str> {
    parts.extensions.get::<Nonce>().map(|n| n.0.as_str())
}

struct Registration {
    inner: Arc<Inner>,
    id: u64,
}

impl Drop for Registration {
    fn drop(&mut self) {
        self.inner.requests.lock().unwrap().remove(&self.id);
    }
}

impl CachedResponse {
    fn into_response(self) -> Response {
        let mut resp = Response::new(Body::from(self.body));
        *resp.status_mut() = self.status;
        *resp.headers_mut() = self.headers;
        resp
    }
}

impl Route {
    fn synthetic_root() -> Route {
        Route {
            def: crate::manifest::ManifestRoute {
                id: String::new(),
                pattern: "^$".into(),
                params: vec![],
                layouts: vec![Some(0)],
                errors: vec![Some(1)],
                page: None,
            },
            regex: regex::Regex::new("^$").expect("valid regex"),
        }
    }
}

fn merged_options(rt: &Runtime, route: &Route) -> PageOptions {
    crate::app::merged_options(&rt.node_options, route)
}

fn request_url(inner: &Inner, req: &Request) -> url::Url {
    let prerender = req.extensions().get::<PrerenderPass>().is_some();
    let origin = inner.config.origin.clone().unwrap_or_else(|| {
        if prerender {
            return PRERENDER_ORIGIN.to_owned();
        }
        let header_value = |var: &str| {
            crate::env::var(var).and_then(|name| {
                req.headers()
                    .get(name.as_str())
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_owned)
            })
        };
        let host = header_value("HOST_HEADER")
            .or_else(|| {
                req.headers()
                    .get(header::HOST)
                    .and_then(|h| h.to_str().ok())
                    .map(str::to_owned)
            })
            .or_else(|| req.uri().authority().map(|a| a.as_str().to_owned()))
            .unwrap_or_else(|| "localhost".into());
        let protocol = header_value("PROTOCOL_HEADER").unwrap_or_else(|| "http".into());
        format!("{protocol}://{host}")
    });
    let path_and_query = req
        .uri()
        .path_and_query()
        .map(|p| p.as_str())
        .unwrap_or("/");
    url::Url::parse(&format!(
        "{}{}",
        origin.trim_end_matches('/'),
        path_and_query
    ))
    .unwrap_or_else(|_| url::Url::parse("http://localhost/").expect("valid fallback URL"))
}

fn strip_base(path: &str, base: &str) -> Option<String> {
    if base.is_empty() {
        return Some(path.to_owned());
    }
    let rest = path.strip_prefix(base)?;
    if rest.is_empty() {
        Some("/".into())
    } else if rest.starts_with('/') {
        Some(rest.to_owned())
    } else {
        None
    }
}

fn decode_pathname(path: &str) -> String {
    path.split("%25")
        .map(|s| {
            percent_encoding::percent_decode_str(s)
                .decode_utf8_lossy()
                .replace('%', "%25")
        })
        .collect::<Vec<_>>()
        .join("%25")
}

fn trailing_slash_redirect(
    path: &str,
    url: &url::Url,
    mode: TrailingSlash,
    base: &str,
) -> Option<Response> {
    if path == "/" {
        return None;
    }
    let target = match mode {
        TrailingSlash::Never if path.ends_with('/') => path[..path.len() - 1].to_owned(),
        TrailingSlash::Always
            if !path.ends_with('/') && !path.rsplit('/').next().unwrap_or("").contains('.') =>
        {
            format!("{path}/")
        }
        _ => return None,
    };
    let mut location = format!("{base}{target}");
    // A location starting with `//` is protocol-relative, so `//evil.com/` would leave the site.
    if location.starts_with("//") {
        location.insert_str(0, &url.origin().ascii_serialization());
    }
    if let Some(q) = url.query() {
        location.push('?');
        location.push_str(q);
    }
    Some(
        (
            StatusCode::PERMANENT_REDIRECT,
            [(header::LOCATION, location)],
        )
            .into_response(),
    )
}

fn accepts_html(headers: &HeaderMap) -> bool {
    let accept = headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("*/*");
    let mut html_q = -1.0f32;
    let mut other_q = -1.0f32;
    for part in accept.split(',') {
        let mut it = part.trim().split(';');
        let media = it.next().unwrap_or("").trim();
        let q = it
            .find_map(|p| {
                p.trim()
                    .strip_prefix("q=")
                    .and_then(|q| q.parse::<f32>().ok())
            })
            .unwrap_or(1.0);
        match media {
            "text/html" => html_q = html_q.max(q),
            "*/*" => other_q = other_q.max(q),
            _ => {}
        }
    }
    html_q >= 0.0 && html_q >= other_q
}

fn is_form_content_type(headers: &HeaderMap) -> bool {
    let ct = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    ct.starts_with("application/x-www-form-urlencoded")
        || ct.starts_with("multipart/form-data")
        || ct.starts_with("text/plain")
}

fn accepts_event_stream(accept: Option<&HeaderValue>) -> bool {
    accept
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("text/event-stream"))
}

/// SvelteKit's CSRF rule. A form submission without an `Origin` header is refused too.
fn same_origin(headers: &HeaderMap, url: &url::Url) -> bool {
    match headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
        None => !is_form_content_type(headers),
        Some(origin) => origin == url.origin().ascii_serialization(),
    }
}

fn ctx_query(parts: &Parts, name: &str) -> Option<String> {
    parts.uri.query().and_then(|q| {
        form_urlencoded::parse(q.as_bytes())
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.into_owned())
    })
}

fn cache_key(req: &Request) -> String {
    uri_cache_key(req.uri())
}

/// Prerendered pages cannot read the query string, so it is not part of the key.
fn uri_cache_key(uri: &http::Uri) -> String {
    let path = uri.path();
    if !path.contains(REMOTE_PREFIX) {
        return path.to_owned();
    }
    let payload = uri.query().and_then(|q| {
        form_urlencoded::parse(q.as_bytes())
            .find(|(k, v)| k == "payload" && !v.is_empty())
            .map(|(_, v)| v.into_owned())
    });
    match payload {
        Some(p) => format!(
            "{path}?{}",
            serde_urlencoded::to_string([("payload", p)]).unwrap_or_default()
        ),
        None => path.to_owned(),
    }
}

fn cache_key_from_parts(parts: &Parts, _ctx: &RequestContext) -> String {
    uri_cache_key(&parts.uri)
}

fn clone_request_head(req: &Request) -> (Parts, ()) {
    let mut builder = Request::builder()
        .method(req.method().clone())
        .uri(req.uri().clone())
        .version(req.version());
    for (k, v) in req.headers() {
        builder = builder.header(k, v);
    }
    let mut r = builder.body(()).expect("cloning a valid request head");
    *r.extensions_mut() = req.extensions().clone();
    r.into_parts()
}

fn apply_headers(resp: &mut Response, ctx: &RequestContext) {
    for (k, v) in ctx.headers.lock().unwrap().iter() {
        resp.headers_mut().insert(k.clone(), v.clone());
    }
}

async fn read_body(body: Body, limit: Option<usize>) -> Result<Bytes, (StatusCode, String)> {
    axum::body::to_bytes(body, limit.unwrap_or(usize::MAX))
        .await
        .map_err(|e| {
            let e = e.into_inner();
            let status = if e.is::<http_body_util::LengthLimitError>() {
                StatusCode::PAYLOAD_TOO_LARGE
            } else {
                StatusCode::BAD_REQUEST
            };
            (status, e.to_string())
        })
}

/// Fields that start with `_`, such as `_password`, are never sent back, as in SvelteKit.
async fn buffer_form(
    req: Request,
    limit: Option<usize>,
) -> Result<(Request, Value), (StatusCode, String)> {
    use axum::extract::FromRequest;
    let (parts, body) = req.into_parts();
    let bytes = read_body(body, limit).await?;
    let content_type = parts
        .headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mut fields: Vec<(String, String)> = Vec::new();
    if content_type.starts_with("multipart/form-data") {
        let copy = Request::from_parts(parts.clone(), Body::from(bytes.clone()));
        if let Ok(mut multipart) = axum::extract::Multipart::from_request(copy, &()).await {
            while let Ok(Some(field)) = multipart.next_field().await {
                let Some(name) = field.name().map(str::to_owned) else {
                    continue;
                };
                if field.file_name().is_some() {
                    continue;
                }
                if let Ok(text) = field.text().await {
                    fields.push((name, text));
                }
            }
        }
    } else {
        fields = form_urlencoded::parse(&bytes)
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
    }
    let mut input = Map::new();
    for (name, value) in fields {
        if name.starts_with('_') {
            continue;
        }
        match input.get_mut(&name) {
            Some(Value::Array(values)) => values.push(Value::String(value)),
            Some(existing) => *existing = json!([existing.take(), value]),
            None => {
                input.insert(name, Value::String(value));
            }
        }
    }
    Ok((
        Request::from_parts(parts, Body::from(bytes)),
        Value::Object(input),
    ))
}

/// `-` means no argument. Any other value is base64url JSON.
fn decode_path_payload(encoded: &str) -> Value {
    use base64::Engine as _;
    if encoded == "-" {
        return Value::Null;
    }
    base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(encoded.trim_end_matches('='))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or(Value::Null)
}

fn remote_json(status: StatusCode, value: Value, ctx: &RequestContext) -> Response {
    let mut resp = json_response(status, &value);
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    apply_headers(&mut resp, ctx);
    resp
}

fn json_response(status: StatusCode, value: &Value) -> Response {
    let mut resp = Response::new(Body::from(value.to_string()));
    *resp.status_mut() = status;
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    resp
}

fn html_response(status: StatusCode, html: String) -> Response {
    let mut resp = Response::new(Body::from(html));
    *resp.status_mut() = status;
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    resp
}

fn redirect_response(status: StatusCode, location: &str, ctx: &RequestContext) -> Response {
    let mut resp = Response::new(Body::empty());
    *resp.status_mut() = status;
    if let Ok(v) = HeaderValue::from_str(location) {
        resp.headers_mut().insert(header::LOCATION, v);
    }
    apply_headers(&mut resp, ctx);
    resp
}

fn body_bytes_now(body: Body) -> Option<Bytes> {
    body.collect().now_or_never()?.ok().map(|c| c.to_bytes())
}

fn random_token() -> String {
    let mut buf = [0u8; 16];
    getrandom::fill(&mut buf).expect("OS randomness unavailable");
    base64::engine::general_purpose::STANDARD.encode(buf)
}

pub(crate) fn fill_route(id: &str, params: &BTreeMap<String, String>) -> Option<String> {
    let mut out = String::new();
    for segment in id.split('/').filter(|s| !s.is_empty()) {
        if segment.starts_with('(') && segment.ends_with(')') {
            continue;
        }
        if let Some(name) = segment
            .strip_prefix("[...")
            .and_then(|s| s.strip_suffix(']'))
        {
            let name = name.split('=').next().unwrap_or(name);
            if let Some(v) = params.get(name).filter(|v| !v.is_empty()) {
                out.push('/');
                out.push_str(v);
            }
            continue;
        }
        if let Some(name) = segment
            .strip_prefix("[[")
            .and_then(|s| s.strip_suffix("]]"))
        {
            let name = name.split('=').next().unwrap_or(name);
            if let Some(v) = params.get(name) {
                out.push('/');
                out.push_str(&percent_encoding::utf8_percent_encode(v, PATH_SEGMENT).to_string());
            }
            continue;
        }
        out.push('/');
        let mut rest = segment;
        while let Some(start) = rest.find('[') {
            out.push_str(&rest[..start]);
            let end = rest[start..].find(']')? + start;
            let name = rest[start + 1..end].split('=').next().unwrap_or("");
            let v = params.get(name)?;
            out.push_str(&percent_encoding::utf8_percent_encode(v, PATH_SEGMENT).to_string());
            rest = &rest[end + 1..];
        }
        out.push_str(rest);
    }
    Some(if out.is_empty() { "/".into() } else { out })
}

fn find_links(html: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(i) = rest.find("href=\"") {
        rest = &rest[i + 6..];
        if let Some(end) = rest.find('"') {
            out.push(rest[..end].replace("&amp;", "&"));
            rest = &rest[end..];
        }
    }
    out
}

struct JsRemoteOutcome {
    result: Value,
    input: Value,
    refreshes: Value,
}

struct JsRemoteError {
    message: String,
    stack: String,
}

impl std::fmt::Debug for JsRemoteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.stack)
    }
}

impl std::fmt::Display for JsRemoteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for JsRemoteError {}

pub(crate) struct HostImpl {
    pub(crate) inner: Weak<Inner>,
}

impl Host for HostImpl {
    fn rust_call(
        &self,
        _request_id: u64,
        name: String,
        args: String,
    ) -> BoxFuture<'static, String> {
        let function = self
            .inner
            .upgrade()
            .and_then(|inner| inner.functions.get(&name).cloned());
        Box::pin(async move {
            let args: Value = serde_json::from_str(&args).unwrap_or(Value::Null);
            crate::functions::call_function(function, &name, args)
                .await
                .to_string()
        })
    }

    fn fetch(&self, request: HostFetchRequest) -> BoxFuture<'static, HostFetchResponse> {
        let inner = self.inner.clone();
        Box::pin(async move {
            let Some(inner) = inner.upgrade() else {
                return error_fetch_response(503, "the server is shutting down");
            };
            let server = Server {
                inner: inner.clone(),
            };
            let origin_ctx = inner
                .requests
                .lock()
                .unwrap()
                .get(&request.request_id)
                .and_then(Weak::upgrade);
            let body = request
                .body
                .as_deref()
                .and_then(|b| base64::engine::general_purpose::STANDARD.decode(b).ok())
                .unwrap_or_default();
            let mut builder = http::Request::builder()
                .method(request.method.as_str())
                .uri(&request.url);
            for (k, v) in &request.headers {
                builder = builder.header(k, v);
            }
            let Ok(mut http_request) = builder.body(Bytes::from(body)) else {
                return error_fetch_response(400, "invalid fetch request");
            };
            if let Some(ctx) = &origin_ctx {
                http_request
                    .extensions_mut()
                    .insert(FetchDepth(ctx.fetch_depth));
            }
            let origin_ctx_for_fetch = origin_ctx.clone();
            let server_for_fetch = server.clone();
            let fetch = Fetch {
                inner: Arc::new(move |req| {
                    let server = server_for_fetch.clone();
                    let ctx = origin_ctx_for_fetch.clone();
                    Box::pin(async move { default_fetch(server, ctx, req).await })
                }),
            };
            let response = match inner.bindings.handle_fetch.clone() {
                Some(hook) => hook(http_request, fetch).await,
                None => fetch.run(http_request).await,
            };
            let same_origin = origin_ctx
                .as_ref()
                .and_then(|c| {
                    url::Url::parse(&request.url)
                        .ok()
                        .map(|u| u.origin() == c.url.origin())
                })
                .unwrap_or(false);
            let status = response.status();
            let headers: Vec<(String, String)> = response
                .headers()
                .iter()
                .filter_map(|(k, v)| {
                    v.to_str()
                        .ok()
                        .map(|v| (k.as_str().to_owned(), v.to_owned()))
                })
                .collect();
            let mut inline_headers = Map::new();
            if let Some(ct) = response
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
            {
                inline_headers.insert("content-type".into(), Value::String(ct.to_owned()));
            }
            let text_like = response
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .map(|ct| {
                    ct.starts_with("text/")
                        || ct.contains("json")
                        || ct.contains("xml")
                        || ct.contains("javascript")
                })
                .unwrap_or(true);
            let body = response.into_body();
            let inline = (same_origin || request.credentials.as_deref() != Some("include"))
                && text_like
                && std::str::from_utf8(&body).is_ok();
            HostFetchResponse {
                status: status.as_u16(),
                status_text: status.canonical_reason().unwrap_or("").to_owned(),
                headers,
                body: base64::engine::general_purpose::STANDARD.encode(&body),
                inline,
                inline_headers,
            }
        })
    }
}

async fn default_fetch(
    server: Server,
    ctx: Option<Arc<RequestContext>>,
    req: http::Request<Bytes>,
) -> http::Response<Bytes> {
    let url = match url::Url::parse(&req.uri().to_string()) {
        Ok(u) => u,
        Err(_) => return error_http_response(400, "fetch needs an absolute URL"),
    };
    let same_origin = ctx
        .as_ref()
        .map(|c| c.url.origin() == url.origin())
        .unwrap_or(false);
    if same_origin {
        let depth = req
            .extensions()
            .get::<FetchDepth>()
            .map(|d| d.0)
            .unwrap_or(0);
        if depth >= MAX_INTERNAL_FETCH_DEPTH {
            return error_http_response(508, "fetch recursion is too deep");
        }
        let (mut parts, body) = req.into_parts();
        let path = url[url::Position::BeforePath..].to_owned();
        parts.uri = path.parse().unwrap_or_else(|_| http::Uri::from_static("/"));
        if let Some(ctx) = &ctx {
            if !parts.headers.contains_key(header::COOKIE)
                && let Some(cookie) = ctx.cookies.header_value()
                && let Ok(v) = HeaderValue::from_str(&cookie)
            {
                parts.headers.insert(header::COOKIE, v);
            }
            if let Some(host) = ctx.url.host_str() {
                let host = match ctx.url.port() {
                    Some(p) => format!("{host}:{p}"),
                    None => host.to_owned(),
                };
                if let Ok(v) = HeaderValue::from_str(&host) {
                    parts.headers.insert(header::HOST, v);
                }
            }
        }
        if !parts.headers.contains_key(header::ACCEPT) {
            parts
                .headers
                .insert(header::ACCEPT, HeaderValue::from_static("*/*"));
        }
        parts.extensions.insert(FetchDepth(depth + 1));
        let request = Request::from_parts(parts, Body::from(body));
        let response = server.handle_boxed(request).await;
        if let Some(ctx) = &ctx {
            for v in response.headers().get_all(header::SET_COOKIE) {
                if let Ok(s) = v.to_str()
                    && let Ok(c) = cookie::Cookie::parse_encoded(s.to_owned())
                {
                    ctx.cookies.add(c.into_owned());
                }
            }
        }
        let (parts, body) = response.into_parts();
        let bytes = body
            .collect()
            .await
            .map(|c| c.to_bytes())
            .unwrap_or_default();
        return http::Response::from_parts(parts, bytes);
    }
    external_fetch(req).await
}

#[cfg(feature = "external-fetch")]
pub(crate) async fn external_fetch(req: http::Request<Bytes>) -> http::Response<Bytes> {
    use std::sync::OnceLock;
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    let client = CLIENT.get_or_init(reqwest::Client::new);
    let (parts, body) = req.into_parts();
    let Ok(method) = reqwest::Method::from_bytes(parts.method.as_str().as_bytes()) else {
        return error_http_response(400, "invalid method");
    };
    let mut builder = client.request(method, parts.uri.to_string()).body(body);
    for (k, v) in &parts.headers {
        builder = builder.header(k.as_str(), v.as_bytes());
    }
    match builder.send().await {
        Ok(resp) => {
            let status = resp.status().as_u16();
            let mut out = http::Response::builder().status(status);
            for (k, v) in resp.headers() {
                out = out.header(k.as_str(), v.as_bytes());
            }
            let bytes = resp.bytes().await.unwrap_or_default();
            out.body(bytes)
                .unwrap_or_else(|_| error_http_response(502, "invalid upstream response"))
        }
        Err(e) => error_http_response(502, &format!("fetch failed: {e}")),
    }
}

#[cfg(not(feature = "external-fetch"))]
pub(crate) async fn external_fetch(_req: http::Request<Bytes>) -> http::Response<Bytes> {
    error_http_response(
        502,
        "fetching other origins during server rendering needs the external-fetch feature",
    )
}

fn error_http_response(status: u16, message: &str) -> http::Response<Bytes> {
    http::Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Bytes::from(message.to_owned()))
        .expect("a valid response")
}

fn error_fetch_response(status: u16, message: &str) -> HostFetchResponse {
    HostFetchResponse {
        status,
        status_text: String::new(),
        headers: vec![("content-type".into(), "text/plain".into())],
        body: base64::engine::general_purpose::STANDARD.encode(message),
        inline: false,
        inline_headers: Map::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_route_handles_every_segment_kind() {
        let params = BTreeMap::from([
            ("slug".to_string(), "a b".to_string()),
            ("lang".to_string(), "en".to_string()),
            ("path".to_string(), "x/y".to_string()),
        ]);
        assert_eq!(
            fill_route("/(app)/[[lang]]/blog/[slug]/[...path]", &params).as_deref(),
            Some("/en/blog/a%20b/x/y")
        );
        assert_eq!(fill_route("/", &BTreeMap::new()).as_deref(), Some("/"));
        assert_eq!(fill_route("/blog/[slug]", &BTreeMap::new()), None);
    }

    #[test]
    fn accept_header_negotiation_prefers_explicit_html() {
        let mut h = HeaderMap::new();
        h.insert(
            header::ACCEPT,
            HeaderValue::from_static("text/html,application/xhtml+xml,*/*;q=0.8"),
        );
        assert!(accepts_html(&h));
        h.insert(header::ACCEPT, HeaderValue::from_static("application/json"));
        assert!(!accepts_html(&h));
        h.insert(header::ACCEPT, HeaderValue::from_static("*/*"));
        assert!(!accepts_html(&h));
    }

    #[test]
    fn trailing_slash_modes_redirect_the_right_way() {
        let url = url::Url::parse("http://x/a/?q=1").unwrap();
        let r = trailing_slash_redirect("/a/", &url, TrailingSlash::Never, "").unwrap();
        assert_eq!(r.headers()[header::LOCATION], "/a?q=1");
        assert!(trailing_slash_redirect("/a/", &url, TrailingSlash::Ignore, "").is_none());
        let url = url::Url::parse("http://x/a").unwrap();
        let r = trailing_slash_redirect("/a", &url, TrailingSlash::Always, "/base").unwrap();
        assert_eq!(r.headers()[header::LOCATION], "/base/a/");
        assert!(trailing_slash_redirect("/file.txt", &url, TrailingSlash::Always, "").is_none());
    }

    #[test]
    fn form_submissions_without_an_origin_are_cross_site() {
        let url = url::Url::parse("http://x/").unwrap();
        let mut h = HeaderMap::new();
        assert!(same_origin(&h, &url));
        h.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/x-www-form-urlencoded"),
        );
        assert!(!same_origin(&h, &url));
        h.insert(header::ORIGIN, HeaderValue::from_static("http://x"));
        assert!(same_origin(&h, &url));
        h.insert(header::ORIGIN, HeaderValue::from_static("http://evil"));
        assert!(!same_origin(&h, &url));
    }

    #[test]
    fn hashed_csp_covers_only_the_marked_scripts() {
        let html = r#"<script nonce="m">a()</script><script>injected()</script><script nonce="m" src="x.js"></script>"#;
        assert_eq!(inline_script_hashes(html, Some("m")).len(), 1);
        assert_eq!(inline_script_hashes(html, None).len(), 2);
    }

    #[test]
    fn prerender_cache_keys_drop_the_query_but_keep_remote_payloads() {
        let key = |u: &str| uri_cache_key(&u.parse().unwrap());
        assert_eq!(key("/about?ref=1"), "/about");
        assert_eq!(
            key("/blog/a/__data.json?x-sveltekit-invalidated=01"),
            "/blog/a/__data.json"
        );
        assert_eq!(
            key("/_app/remote/r/f?payload=1&x=2"),
            "/_app/remote/r/f?payload=1"
        );
        assert_eq!(key("/_app/remote/r/f?x=2"), "/_app/remote/r/f");
    }

    #[test]
    fn trailing_slash_redirects_stay_on_the_site() {
        let url = url::Url::parse("http://x//evil.com/").unwrap();
        let r = trailing_slash_redirect("//evil.com/", &url, TrailingSlash::Never, "").unwrap();
        assert_eq!(r.headers()[header::LOCATION], "http://x//evil.com");
        let url = url::Url::parse("http://x//2130706433").unwrap();
        let r = trailing_slash_redirect("//2130706433", &url, TrailingSlash::Always, "").unwrap();
        assert_eq!(r.headers()[header::LOCATION], "http://x//2130706433/");
    }

    #[test]
    fn prerender_paths_carry_base64url_json() {
        assert_eq!(decode_path_payload("-"), Value::Null);
        assert_eq!(decode_path_payload("eyJhIjoxfQ"), json!({ "a": 1 }));
        assert_eq!(decode_path_payload("not json"), Value::Null);
    }

    #[test]
    fn relative_roots_climb_one_level_per_directory() {
        assert_eq!(relative_root("/", ""), ".");
        assert_eq!(relative_root("/about", ""), ".");
        assert_eq!(relative_root("/blog/a", ""), "..");
        assert_eq!(relative_root("/blog/a/", ""), "../..");
        assert_eq!(relative_root("/app/blog/a", "/app"), "..");
        assert_eq!(relative_root("/app", "/app"), ".");
    }

    #[test]
    fn base_paths_are_stripped_only_on_segment_boundaries() {
        assert_eq!(strip_base("/app/x", "/app").as_deref(), Some("/x"));
        assert_eq!(strip_base("/app", "/app").as_deref(), Some("/"));
        assert_eq!(strip_base("/apple", "/app"), None);
        assert_eq!(strip_base("/x", "").as_deref(), Some("/x"));
    }

    #[test]
    fn encoded_percent_signs_survive_decoding() {
        assert_eq!(decode_pathname("/a%20b/%25x"), "/a b/%25x");
    }

    #[test]
    fn cross_site_form_posts_are_detected() {
        let url = url::Url::parse("http://localhost:3000/todos").unwrap();
        let mut h = HeaderMap::new();
        assert!(same_origin(&h, &url));
        h.insert(
            header::ORIGIN,
            HeaderValue::from_static("http://localhost:3000"),
        );
        assert!(same_origin(&h, &url));
        h.insert(
            header::ORIGIN,
            HeaderValue::from_static("http://evil.example"),
        );
        assert!(!same_origin(&h, &url));
    }

    #[cfg(any(feature = "v8", feature = "quickjs"))]
    #[tokio::test]
    async fn recursive_internal_fetches_stop_at_the_depth_limit() {
        use crate::assets::{Asset, Assets};
        use std::borrow::Cow;

        struct MemAssets {
            manifest: Vec<u8>,
            ssr: Vec<u8>,
        }
        impl Assets for MemAssets {
            fn get(&self, path: &str) -> Option<Asset> {
                let data = match path {
                    "manifest.json" => self.manifest.clone(),
                    "server/ssr.js" => self.ssr.clone(),
                    _ => return None,
                };
                Some(Asset {
                    data: Cow::Owned(data),
                    etag: "t".into(),
                })
            }
        }

        let manifest = json!({
            "version": "1",
            "app_template": "<html><head>%sveltekit.head%</head><body>%sveltekit.body%</body></html>",
            "error_template": "%sveltekit.status% %sveltekit.error.message%",
            "nodes": [
                { "index": 0, "kind": "layout", "id": "/" },
                { "index": 1, "kind": "error", "id": "/" },
                { "index": 2, "kind": "page", "id": "/" }
            ],
            "routes": [
                { "id": "/", "pattern": "^/$", "params": [], "layouts": [0], "errors": [1], "page": 2 }
            ],
            "client": { "start": "start.js", "imports": [], "css": [] },
            "ssr": "server/ssr.js"
        });
        let ssr = r#"
            let calls = 0;
            let hit508 = false;
            export function node_options() { return [{}, {}, {}]; }
            export async function render(input) {
                calls++;
                const res = await __svelterust_host.fetch({
                    request_id: input.request_id,
                    url: input.url,
                    method: 'GET',
                    headers: [['accept', 'text/html']],
                    body: null
                });
                if (res.status === 508) hit508 = true;
                return { type: 'page', head: '', body: `calls=${calls} hit508=${hit508}`, fetched: [], remote: {} };
            }
        "#;
        let assets = MemAssets {
            manifest: manifest.to_string().into_bytes(),
            ssr: ssr.as_bytes().to_vec(),
        };
        let server = crate::App::new(crate::Bindings::new("src/routes", &[]), assets)
            .js_workers(1)
            .render_timeout(std::time::Duration::from_secs(5))
            .start()
            .await
            .unwrap();
        let req = Request::get("/")
            .header(header::HOST, "localhost")
            .header(header::ACCEPT, "text/html")
            .body(Body::empty())
            .unwrap();
        let resp = server.handle(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let html = String::from_utf8_lossy(&bytes);
        assert!(
            html.contains(&format!(
                "calls={} hit508=true",
                MAX_INTERNAL_FETCH_DEPTH + 1
            )),
            "{html}"
        );
        server.shutdown().await;
    }
}
