use std::future::Future;
use std::sync::Arc;

use axum::extract::FromRequestParts;
use axum::response::IntoResponse;
use futures::future::BoxFuture;
use futures::stream::{BoxStream, Stream, StreamExt};
use http::request::Parts;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::codegen::{TsType, ts_type};
use crate::error::Error;

/// The argument that the browser passed to a remote function. It must be the first parameter.
///
/// ```ignore
/// // src/routes/blog/data.remote.rs
/// use svelterust::prelude::*;
///
/// pub mod query {
///     use super::*;
///     pub async fn likes(Arg(post): Arg<String>, State(db): State<Db>) -> Result<u32> { ... }
/// }
/// ```
///
/// ```svelte
/// <script lang="ts">
///   import { likes } from './data.remote';
/// </script>
/// <p>{await likes('hello-world')} likes</p>
/// ```
#[derive(Debug, Clone)]
pub struct Arg<T>(pub T);

impl<T> std::ops::Deref for Arg<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

#[derive(Clone)]
pub(crate) struct RemotePayload(pub(crate) Value);

/// Marks remote functions that take an [`Arg`].
pub struct WithArg;
/// Marks remote functions without an argument.
pub struct NoArg;

/// What a remote function returns: `Result<T, E>` with any JSON-serializable `T`.
pub trait RemoteOutput: Send + 'static {
    type Data: Serialize + ts_rs::TS + 'static;
    fn into_result(self) -> Result<Self::Data, Error>;
}

impl<T, E> RemoteOutput for Result<T, E>
where
    T: Serialize + ts_rs::TS + Send + 'static,
    E: Into<Error> + Send + 'static,
{
    type Data = T;
    fn into_result(self) -> Result<T, Error> {
        self.map_err(Into::into)
    }
}

/// A query, command or prerender function.
pub trait Remote<Args>: Clone + Send + Sync + 'static {
    type Arg: DeserializeOwned + ts_rs::TS + 'static;
    type Data: Serialize + ts_rs::TS + 'static;
    const TAKES_ARG: bool;
    fn call(self, parts: Parts) -> BoxFuture<'static, Result<Self::Data, Error>>;
}

pub(crate) fn rejection(r: impl IntoResponse) -> Error {
    Error::Response(Box::new(r.into_response()))
}

pub(crate) fn take_arg<A: DeserializeOwned>(parts: &Parts) -> Result<A, Error> {
    let payload = parts
        .extensions
        .get::<RemotePayload>()
        .map(|p| p.0.clone())
        .unwrap_or(Value::Null);
    serde_json::from_value(payload)
        .map_err(|e| crate::error::error(400, format!("Invalid argument: {e}")))
}

macro_rules! impl_remote {
    ($Trait:ident, $Output:ident, $Ret:ty; $($ty:ident),*) => {
        #[allow(non_snake_case, unused_mut, unused_variables)]
        impl<F, Fut, R, A, $($ty,)*> $Trait<(WithArg, A, $($ty,)*)> for F
        where
            F: FnOnce(Arg<A>, $($ty),*) -> Fut + Clone + Send + Sync + 'static,
            Fut: Future<Output = R> + Send + 'static,
            R: $Output,
            A: DeserializeOwned + ts_rs::TS + Send + 'static,
            $($ty: FromRequestParts<()> + Send + 'static,)*
        {
            type Arg = A;
            type Data = R::Data;
            const TAKES_ARG: bool = true;

            fn call(self, parts: Parts) -> BoxFuture<'static, Result<$Ret, Error>> {
                Box::pin(async move {
                    let mut parts = parts;
                    let arg = take_arg::<A>(&parts)?;
                    $(
                        let $ty = $ty::from_request_parts(&mut parts, &()).await.map_err(rejection)?;
                    )*
                    (self)(Arg(arg), $($ty),*).await.into_result()
                })
            }
        }

        #[allow(non_snake_case, unused_mut, unused_variables)]
        impl<F, Fut, R, $($ty,)*> $Trait<(NoArg, $($ty,)*)> for F
        where
            F: FnOnce($($ty),*) -> Fut + Clone + Send + Sync + 'static,
            Fut: Future<Output = R> + Send + 'static,
            R: $Output,
            $($ty: FromRequestParts<()> + Send + 'static,)*
        {
            type Arg = ();
            type Data = R::Data;
            const TAKES_ARG: bool = false;

            fn call(self, parts: Parts) -> BoxFuture<'static, Result<$Ret, Error>> {
                Box::pin(async move {
                    let mut parts = parts;
                    $(
                        let $ty = $ty::from_request_parts(&mut parts, &()).await.map_err(rejection)?;
                    )*
                    (self)($($ty),*).await.into_result()
                })
            }
        }
    };
}

macro_rules! impl_remote_arities {
    ($Trait:ident, $Output:ident, $Ret:ty) => {
        impl_remote!($Trait, $Output, $Ret;);
        impl_remote!($Trait, $Output, $Ret; T1);
        impl_remote!($Trait, $Output, $Ret; T1, T2);
        impl_remote!($Trait, $Output, $Ret; T1, T2, T3);
        impl_remote!($Trait, $Output, $Ret; T1, T2, T3, T4);
        impl_remote!($Trait, $Output, $Ret; T1, T2, T3, T4, T5);
        impl_remote!($Trait, $Output, $Ret; T1, T2, T3, T4, T5, T6);
        impl_remote!($Trait, $Output, $Ret; T1, T2, T3, T4, T5, T6, T7);
        impl_remote!($Trait, $Output, $Ret; T1, T2, T3, T4, T5, T6, T7, T8);
    };
}

impl_remote_arities!(Remote, RemoteOutput, Self::Data);
impl_remote_arities!(LiveRemote, LiveOutput, Live<Self::Data>);

/// A stream of values for a live query, sent to the browser as each one is produced.
///
/// Server rendering waits for the first value. Over HTTP/1.1, each open live query uses one of the
/// few connections that a browser allows for a site, so use HTTP/2 or a [`Socket`](crate::Socket)
/// when many tabs stay open.
///
/// ```ignore
/// pub mod query_live {
///     use super::*;
///     pub async fn clock() -> Result<Live<u64>> {
///         let ticks = IntervalStream::new(interval(Duration::from_secs(1)));
///         Ok(Live::new(ticks.map(|_| now())))
///     }
/// }
/// ```
pub struct Live<T>(BoxStream<'static, Result<T, Error>>);

impl<T: Send + 'static> Live<T> {
    /// A live query that sends every value of `stream`. The query is done when the stream ends.
    pub fn new<S>(stream: S) -> Self
    where
        S: Stream<Item = T> + Send + 'static,
    {
        Self(stream.map(Ok).boxed())
    }

    /// Like [`Live::new`], for a stream that can fail. An error is sent to the browser and ends
    /// the query, as a thrown error does in SvelteKit.
    pub fn try_new<S, E>(stream: S) -> Self
    where
        S: Stream<Item = Result<T, E>> + Send + 'static,
        E: Into<Error> + 'static,
    {
        Self(stream.map(|r| r.map_err(Into::into)).boxed())
    }

    pub(crate) fn into_stream(self) -> BoxStream<'static, Result<T, Error>> {
        self.0
    }
}

/// What a live query returns: `Result<Live<T>, E>`, or `Live<T>` when it cannot fail to start.
pub trait LiveOutput: Send + 'static {
    type Data: Serialize + ts_rs::TS + Send + 'static;
    fn into_result(self) -> Result<Live<Self::Data>, Error>;
}

impl<T, E> LiveOutput for Result<Live<T>, E>
where
    T: Serialize + ts_rs::TS + Send + 'static,
    E: Into<Error> + Send + 'static,
{
    type Data = T;
    fn into_result(self) -> Result<Live<T>, Error> {
        self.map_err(Into::into)
    }
}

impl<T> LiveOutput for Live<T>
where
    T: Serialize + ts_rs::TS + Send + 'static,
{
    type Data = T;
    fn into_result(self) -> Result<Live<T>, Error> {
        Ok(self)
    }
}

/// A live query function.
pub trait LiveRemote<Args>: Clone + Send + Sync + 'static {
    type Arg: DeserializeOwned + ts_rs::TS + 'static;
    type Data: Serialize + ts_rs::TS + Send + 'static;
    const TAKES_ARG: bool;
    fn call(self, parts: Parts) -> BoxFuture<'static, Result<Live<Self::Data>, Error>>;
}

/// The kind of a remote function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteKind {
    Query,
    /// A query called with one argument at a time, whose calls are sent together.
    QueryBatch,
    Command,
    Prerender,
    /// A query whose value the server keeps sending as it changes.
    QueryLive,
}

pub(crate) type LiveStream = BoxStream<'static, Result<Value, Error>>;

type LiveCall = Arc<dyn Fn(Parts) -> BoxFuture<'static, Result<LiveStream, Error>> + Send + Sync>;

#[derive(Clone)]
pub(crate) struct ErasedRemote {
    pub(crate) kind: RemoteKind,
    /// A live query returns its first value, which server rendering uses.
    pub(crate) call: Arc<dyn Fn(Parts) -> BoxFuture<'static, Result<Value, Error>> + Send + Sync>,
    pub(crate) live: Option<LiveCall>,
    pub(crate) arg_type: Option<fn(&mut crate::codegen::TypeCollector) -> TsType>,
    pub(crate) data_type: fn(&mut crate::codegen::TypeCollector) -> TsType,
}

impl ErasedRemote {
    pub(crate) fn batch<F, Args, A, D>(f: F) -> Self
    where
        F: Remote<Args, Arg = Vec<A>, Data = Vec<D>>,
        A: ts_rs::TS + 'static,
        D: ts_rs::TS + 'static,
    {
        let mut erased = Self::new(RemoteKind::QueryBatch, f);
        erased.arg_type = Some(ts_type::<A>);
        erased.data_type = ts_type::<D>;
        erased
    }

    pub(crate) fn new<F: Remote<A>, A>(kind: RemoteKind, f: F) -> Self {
        Self {
            kind,
            call: Arc::new(move |parts| {
                let f = f.clone();
                Box::pin(async move {
                    let data = f.call(parts).await?;
                    serde_json::to_value(data).map_err(Error::unexpected)
                })
            }),
            live: None,
            arg_type: F::TAKES_ARG
                .then_some(ts_type::<F::Arg> as fn(&mut crate::codegen::TypeCollector) -> TsType),
            data_type: ts_type::<F::Data>,
        }
    }

    pub(crate) fn live<F: LiveRemote<A>, A>(f: F) -> Self {
        let stream: LiveCall = Arc::new(move |parts| {
            let f = f.clone();
            Box::pin(async move {
                let live = f.call(parts).await?;
                let values = live.into_stream().map(|item| {
                    item.and_then(|v| serde_json::to_value(v).map_err(Error::unexpected))
                });
                Ok(values.boxed())
            })
        });
        let first = stream.clone();
        Self {
            kind: RemoteKind::QueryLive,
            call: Arc::new(move |parts| {
                let first = first.clone();
                Box::pin(async move {
                    let mut values = first(parts).await?;
                    values
                        .next()
                        .await
                        .unwrap_or_else(|| Err(Error::unexpected(LiveEndedEarly)))
                })
            }),
            live: Some(stream),
            arg_type: F::TAKES_ARG
                .then_some(ts_type::<F::Arg> as fn(&mut crate::codegen::TypeCollector) -> TsType),
            data_type: ts_type::<F::Data>,
        }
    }
}

#[derive(Debug)]
struct LiveEndedEarly;

impl std::fmt::Display for LiveEndedEarly {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("live query ended before producing a value")
    }
}

impl std::error::Error for LiveEndedEarly {}
