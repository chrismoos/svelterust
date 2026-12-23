use std::ops::Deref;
use std::sync::Arc;

use axum::extract::{FromRequest, FromRequestParts, Request};
use axum::response::{IntoResponse, Response};
use http::request::Parts;
use http::{HeaderName, HeaderValue, StatusCode};
use serde::de::{DeserializeOwned, Deserializer, Visitor};
use serde_json::{Map, Value};

use crate::context::{NodeContext, RequestContext};
use crate::cookies::Cookies;

#[allow(
    clippy::result_large_err,
    reason = "axum extractors reject with a Response"
)]
fn request_context(parts: &Parts) -> Result<Arc<RequestContext>, Response> {
    parts
        .extensions
        .get::<Arc<RequestContext>>()
        .cloned()
        .ok_or_else(|| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "svelterust extractors only work inside requests handled by svelterust::App",
            )
                .into_response()
        })
}

fn node_context(parts: &Parts) -> Option<NodeContext> {
    parts.extensions.get::<NodeContext>().cloned()
}

/// The route parameters, deserialized into `T`.
///
/// Every route module gets a generated `Params` struct, so `Params<super::Params>` is typed.
/// Any `Deserialize` type works, including numbers (`id: u32`). A load that takes `Params`
/// reruns on the client only when one of the fields it declares changes.
#[derive(Debug, Clone)]
pub struct Params<T>(pub T);

impl<T> Deref for Params<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T, S> FromRequestParts<S> for Params<T>
where
    T: DeserializeOwned + Send,
    S: Send + Sync,
{
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Response> {
        let ctx = request_context(parts)?;
        let params = ctx.params();
        let encoded = serde_urlencoded::to_string(&params).unwrap_or_default();
        let mut used = Vec::new();
        let value = T::deserialize(Tracking {
            inner: serde_urlencoded::Deserializer::new(form_urlencoded_parse(&encoded)),
            used: &mut used,
            all: params.keys().cloned().collect(),
        })
        .map_err(|e| {
            (
                StatusCode::NOT_FOUND,
                format!("Invalid route parameter: {e}"),
            )
                .into_response()
        })?;
        if let Some(node) = node_context(parts) {
            node.track(|u| u.params.extend(used));
        }
        Ok(Params(value))
    }
}

/// The search parameters, deserialized into `T`. A load that takes `Query` reruns on the client
/// only when one of the fields it declares changes.
#[derive(Debug, Clone)]
pub struct Query<T>(pub T);

impl<T> Deref for Query<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T, S> FromRequestParts<S> for Query<T>
where
    T: DeserializeOwned + Send,
    S: Send + Sync,
{
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Response> {
        let ctx = request_context(parts)?;
        let query = ctx.url.query().unwrap_or("").to_owned();
        let all = ctx.url.query_pairs().map(|(k, _)| k.into_owned()).collect();
        let mut used = Vec::new();
        let value = T::deserialize(Tracking {
            inner: serde_urlencoded::Deserializer::new(form_urlencoded_parse(&query)),
            used: &mut used,
            all,
        })
        .map_err(|e| {
            (
                StatusCode::BAD_REQUEST,
                format!("Invalid query string: {e}"),
            )
                .into_response()
        })?;
        if let Some(node) = node_context(parts) {
            node.track(|u| u.search_params.extend(used));
        }
        Ok(Query(value))
    }
}

fn form_urlencoded_parse(s: &str) -> form_urlencoded::Parse<'_> {
    form_urlencoded::parse(s.as_bytes())
}

/// The full URL of the page being rendered, with the origin. Taking it makes the load rerun on
/// every client-side navigation.
#[derive(Debug, Clone)]
pub struct Url(pub url::Url);

impl Deref for Url {
    type Target = url::Url;
    fn deref(&self) -> &url::Url {
        &self.0
    }
}

impl<S: Send + Sync> FromRequestParts<S> for Url {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Response> {
        let ctx = request_context(parts)?;
        if let Some(node) = node_context(parts) {
            node.track(|u| u.url = true);
        }
        Ok(Url(ctx.url.clone()))
    }
}

/// The id of the matched route, such as `/blog/[slug]`.
#[derive(Debug, Clone)]
pub struct Route(pub Option<String>);

impl<S: Send + Sync> FromRequestParts<S> for Route {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Response> {
        let ctx = request_context(parts)?;
        if let Some(node) = node_context(parts) {
            node.track(|u| u.route = true);
        }
        Ok(Route(ctx.route_id()))
    }
}

/// The merged data of the parent layouts' server loads, like `await parent()`.
///
/// Taking it makes this load wait for its parents, and rerun whenever they do.
#[derive(Debug, Clone)]
pub struct Parent<T = Map<String, Value>>(pub T);

impl<T> Deref for Parent<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T, S> FromRequestParts<S> for Parent<T>
where
    T: DeserializeOwned + Send,
    S: Send + Sync,
{
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Response> {
        let Some(node) = node_context(parts) else {
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                "Parent can only be used in a load",
            )
                .into_response());
        };
        node.track(|u| u.parent = true);
        let data = match &node.parent {
            Some(parent) => parent
                .clone()
                .await
                .map_err(|e| ParentFailed(e).into_response())?,
            None => Map::new(),
        };
        let value = T::deserialize(Value::Object(data)).map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Parent data does not match the expected type: {e}"),
            )
                .into_response()
        })?;
        Ok(Parent(value))
    }
}

/// The child fails with the parent's error, so the error page matches.
struct ParentFailed(crate::context::SharedError);

impl IntoResponse for ParentFailed {
    fn into_response(self) -> Response {
        let status = self.0.lock().unwrap().status();
        let mut r = status.into_response();
        r.extensions_mut().insert(ParentError(self.0));
        r
    }
}

#[derive(Clone)]
pub(crate) struct ParentError(pub(crate) crate::context::SharedError);

/// Declares that a load depends on a custom identifier or URL, so `invalidate('app:todos')` or
/// `invalidate(url)` in the browser reruns it.
#[derive(Clone)]
pub struct Depends {
    node: Option<NodeContext>,
    base: url::Url,
}

impl Depends {
    /// Adds a dependency. Identifiers need a scheme-like prefix, such as `app:todos`.
    pub fn on(&self, dependency: &str) -> &Self {
        if let Some(node) = &self.node {
            let href = self
                .base
                .join(dependency)
                .map(|u| u.to_string())
                .unwrap_or_else(|_| dependency.to_owned());
            node.track(|u| {
                u.dependencies.insert(href);
            });
        }
        self
    }
}

impl<S: Send + Sync> FromRequestParts<S> for Depends {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Response> {
        let ctx = request_context(parts)?;
        Ok(Depends {
            node: node_context(parts),
            base: ctx.url.clone(),
        })
    }
}

/// Sets response headers from a load, like `setHeaders`.
#[derive(Clone)]
pub struct SetHeaders {
    ctx: Arc<RequestContext>,
}

impl SetHeaders {
    /// # Panics
    ///
    /// Panics on `set-cookie`, which must go through [`Cookies`], on an invalid header, and on a
    /// header already set in this request.
    pub fn set(&self, name: &str, value: &str) {
        let name = HeaderName::from_bytes(name.as_bytes()).expect("a valid header name");
        assert!(
            name != http::header::SET_COOKIE,
            "use Cookies to set cookies"
        );
        let mut headers = self.ctx.headers.lock().unwrap();
        assert!(
            !headers.contains_key(&name),
            "\"{name}\" header is already set"
        );
        headers.insert(
            name,
            HeaderValue::from_str(value).expect("a valid header value"),
        );
    }
}

impl<S: Send + Sync> FromRequestParts<S> for SetHeaders {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Response> {
        Ok(SetHeaders {
            ctx: request_context(parts)?,
        })
    }
}

impl<S: Send + Sync> FromRequestParts<S> for Cookies {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Response> {
        Ok(Cookies {
            ctx: request_context(parts)?,
        })
    }
}

/// Application state registered with [`App::state`](crate::App::state).
#[derive(Debug, Clone)]
pub struct State<T>(pub T);

impl<T> Deref for State<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T, S> FromRequestParts<S> for State<T>
where
    T: Clone + Send + Sync + 'static,
    S: Send + Sync,
{
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Response> {
        parts
            .extensions
            .get::<T>()
            .cloned()
            .map(State)
            .ok_or_else(|| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!(
                        "no state of type {} was registered with App::state",
                        std::any::type_name::<T>()
                    ),
                )
                    .into_response()
            })
    }
}

/// Per-request values set by the `handle` hook with `request.extensions_mut().insert(...)`,
/// the Rust counterpart of `event.locals`. Missing values reject with a 500.
#[derive(Debug, Clone)]
pub struct Locals<T>(pub T);

impl<T> Deref for Locals<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T, S> FromRequestParts<S> for Locals<T>
where
    T: Clone + Send + Sync + 'static,
    S: Send + Sync,
{
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Response> {
        parts
            .extensions
            .get::<T>()
            .cloned()
            .map(Locals)
            .ok_or_else(|| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!(
                        "no local of type {} was set by the handle hook",
                        std::any::type_name::<T>()
                    ),
                )
                    .into_response()
            })
    }
}

/// Like [`Locals`], but `None` when the hook did not set the value.
#[derive(Debug, Clone)]
pub struct OptionalLocals<T>(pub Option<T>);

impl<T, S> FromRequestParts<S> for OptionalLocals<T>
where
    T: Clone + Send + Sync + 'static,
    S: Send + Sync,
{
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        Ok(OptionalLocals(parts.extensions.get::<T>().cloned()))
    }
}

/// Form fields, from `application/x-www-form-urlencoded` or `multipart/form-data`. File fields are
/// skipped. To read uploads, use [`axum::extract::Multipart`] instead.
#[derive(Debug, Clone)]
pub struct Form<T>(pub T);

impl<T> Deref for Form<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T, S> FromRequest<S> for Form<T>
where
    T: DeserializeOwned + Send,
    S: Send + Sync,
{
    type Rejection = Response;

    async fn from_request(req: Request, state: &S) -> Result<Self, Response> {
        let content_type = req
            .headers()
            .get(http::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        let pairs: Vec<(String, String)> = if content_type.starts_with("multipart/form-data") {
            let mut multipart = axum::extract::Multipart::from_request(req, state)
                .await
                .map_err(IntoResponse::into_response)?;
            let mut out = Vec::new();
            while let Some(field) = multipart
                .next_field()
                .await
                .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()).into_response())?
            {
                let Some(name) = field.name().map(str::to_owned) else {
                    continue;
                };
                if field.file_name().is_some() {
                    continue;
                }
                let text = field
                    .text()
                    .await
                    .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()).into_response())?;
                out.push((name, text));
            }
            out
        } else {
            let bytes = axum::body::Bytes::from_request(req, state)
                .await
                .map_err(IntoResponse::into_response)?;
            form_urlencoded::parse(&bytes)
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect()
        };
        let encoded = serde_urlencoded::to_string(&pairs).unwrap_or_default();
        serde_urlencoded::from_str(&encoded).map(Form).map_err(|e| {
            (StatusCode::BAD_REQUEST, format!("Invalid form data: {e}")).into_response()
        })
    }
}

struct Tracking<'a, D> {
    inner: D,
    used: &'a mut Vec<String>,
    all: Vec<String>,
}

macro_rules! forward {
    ($($method:ident),*) => {
        $(
            fn $method<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
                self.inner.$method(visitor)
            }
        )*
    };
}

impl<'de, D: Deserializer<'de>> Deserializer<'de> for Tracking<'_, D> {
    type Error = D::Error;

    forward!(
        deserialize_any,
        deserialize_bool,
        deserialize_i8,
        deserialize_i16,
        deserialize_i32,
        deserialize_i64,
        deserialize_i128,
        deserialize_u8,
        deserialize_u16,
        deserialize_u32,
        deserialize_u64,
        deserialize_u128,
        deserialize_f32,
        deserialize_f64,
        deserialize_char,
        deserialize_str,
        deserialize_string,
        deserialize_bytes,
        deserialize_byte_buf,
        deserialize_option,
        deserialize_unit,
        deserialize_seq,
        deserialize_identifier,
        deserialize_ignored_any
    );

    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.used.extend(self.all);
        self.inner.deserialize_map(visitor)
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        self.used.extend(fields.iter().map(|f| (*f).to_owned()));
        self.inner.deserialize_struct(name, fields, visitor)
    }

    fn deserialize_unit_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        self.inner.deserialize_unit_struct(name, visitor)
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        self.inner.deserialize_newtype_struct(name, visitor)
    }

    fn deserialize_tuple<V: Visitor<'de>>(
        self,
        len: usize,
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        self.inner.deserialize_tuple(len, visitor)
    }

    fn deserialize_tuple_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        len: usize,
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        self.inner.deserialize_tuple_struct(name, len, visitor)
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        name: &'static str,
        variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        self.inner.deserialize_enum(name, variants, visitor)
    }
}

/// The client's IP address, like SvelteKit's `getClientAddress`.
///
/// Behind a proxy, `ADDRESS_HEADER` must be set to the header that contains the address. For
/// `x-forwarded-for`, `XFF_DEPTH` is the number of trusted proxies, which is 1 by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientAddress(pub std::net::IpAddr);

impl<S: Send + Sync> FromRequestParts<S> for ClientAddress {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Response> {
        configured_client_address(parts)
            .map(ClientAddress)
            .ok_or_else(|| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "the client address is not available",
                )
                    .into_response()
            })
    }
}

pub(crate) fn configured_client_address(parts: &Parts) -> Option<std::net::IpAddr> {
    let header = crate::env::var("ADDRESS_HEADER").filter(|h| !h.is_empty());
    let depth = crate::env::var("XFF_DEPTH")
        .and_then(|d| d.parse().ok())
        .unwrap_or(1);
    client_address(parts, header.as_deref(), depth)
}

fn client_address(parts: &Parts, header: Option<&str>, depth: usize) -> Option<std::net::IpAddr> {
    if let Some(name) = header {
        let value = parts.headers.get(name)?.to_str().ok()?;
        let candidate = if name.eq_ignore_ascii_case("x-forwarded-for") {
            let list: Vec<&str> = value.split(',').map(str::trim).collect();
            list.len().checked_sub(depth.max(1)).map(|i| list[i])?
        } else {
            value.trim()
        };
        return candidate.parse().ok();
    }
    parts
        .extensions
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|c| c.0.ip())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(headers: &[(&str, &str)]) -> Parts {
        let mut b = http::Request::builder();
        for (k, v) in headers {
            b = b.header(*k, *v);
        }
        b.body(()).unwrap().into_parts().0
    }

    #[test]
    fn forwarded_for_counts_trusted_proxies_from_the_right() {
        let p = parts(&[("x-forwarded-for", "203.0.113.9, 10.0.0.1, 10.0.0.2")]);
        assert_eq!(
            client_address(&p, Some("x-forwarded-for"), 1)
                .unwrap()
                .to_string(),
            "10.0.0.2"
        );
        assert_eq!(
            client_address(&p, Some("x-forwarded-for"), 3)
                .unwrap()
                .to_string(),
            "203.0.113.9"
        );
        assert!(client_address(&p, Some("x-forwarded-for"), 4).is_none());
    }

    #[test]
    fn a_single_address_header_and_the_connection() {
        let p = parts(&[("true-client-ip", "198.51.100.7")]);
        assert_eq!(
            client_address(&p, Some("true-client-ip"), 1)
                .unwrap()
                .to_string(),
            "198.51.100.7"
        );
        let mut p = parts(&[]);
        p.extensions
            .insert(axum::extract::ConnectInfo(std::net::SocketAddr::from((
                [127, 0, 0, 1],
                9,
            ))));
        assert_eq!(
            client_address(&p, None, 1).unwrap().to_string(),
            "127.0.0.1"
        );
    }
}

#[derive(Clone)]
pub(crate) struct ValidatedInput(pub(crate) Value);

/// A remote form's values after the schema in `*.remote.schema.ts` validated them. Forms without a
/// schema are rejected with a 500.
#[derive(Debug, Clone)]
pub struct Validated<T>(pub T);

impl<T> Deref for Validated<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T, S> FromRequestParts<S> for Validated<T>
where
    T: DeserializeOwned + Send,
    S: Send + Sync,
{
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Response> {
        let Some(ValidatedInput(value)) = parts.extensions.get::<ValidatedInput>().cloned() else {
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                "Validated needs a schema for this form in a *.remote.schema.ts file",
            )
                .into_response());
        };
        T::deserialize(value).map(Validated).map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("the schema's output does not match the Rust type: {e}"),
            )
                .into_response()
        })
    }
}
