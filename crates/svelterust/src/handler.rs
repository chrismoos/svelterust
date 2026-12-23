use std::future::Future;
use std::sync::Arc;

use axum::extract::{FromRequest, FromRequestParts, Request};
use axum::response::{IntoResponse, Response};
use futures::future::BoxFuture;
use http::StatusCode;
use http::request::Parts;
use serde::Serialize;
use serde_json::Value;

use crate::codegen::{TsType, ts_type};
use crate::error::Error;
use crate::extract::ParentError;
use crate::stream::{PendingStream, serialize_with_streams};

fn rejection(response: Response) -> Error {
    if let Some(ParentError(e)) = response.extensions().get::<ParentError>() {
        return clone_error(&e.lock().unwrap());
    }
    Error::Response(Box::new(response))
}

pub(crate) fn clone_error(e: &Error) -> Error {
    match e {
        Error::Http { status, body } => Error::Http {
            status: *status,
            body: body.clone(),
        },
        Error::Redirect { status, location } => Error::Redirect {
            status: *status,
            location: location.clone(),
        },
        Error::Response(r) => Error::Response(Box::new(r.status().into_response())),
        Error::Unexpected(inner) => {
            Error::Unexpected(Box::new(crate::error::Message(inner.to_string())))
        }
    }
}

/// What a load returns: `Result<T, E>` where `T` serializes to a JSON object.
pub trait LoadOutput: Send + 'static {
    type Data: Serialize + ts_rs::TS + 'static;
    fn into_result(self) -> Result<Self::Data, Error>;
}

impl<T, E> LoadOutput for Result<T, E>
where
    T: Serialize + ts_rs::TS + Send + 'static,
    E: Into<Error> + Send + 'static,
{
    type Data = T;
    fn into_result(self) -> Result<T, Error> {
        self.map_err(Into::into)
    }
}

/// A server `load` function: an `async fn` whose arguments are extractors and whose result is
/// `Result<T, Error>` with `T: Serialize + TS`.
pub trait Load<Args>: Clone + Send + Sync + 'static {
    type Data: Serialize + ts_rs::TS + 'static;
    fn call(self, parts: Parts) -> BoxFuture<'static, Result<Self::Data, Error>>;
}

macro_rules! impl_load {
    ($($ty:ident),*) => {
        #[allow(non_snake_case, unused_mut, unused_variables)]
        impl<F, Fut, R, $($ty,)*> Load<($($ty,)*)> for F
        where
            F: FnOnce($($ty),*) -> Fut + Clone + Send + Sync + 'static,
            Fut: Future<Output = R> + Send + 'static,
            R: LoadOutput,
            $($ty: FromRequestParts<()> + Send + 'static,)*
        {
            type Data = R::Data;

            fn call(self, parts: Parts) -> BoxFuture<'static, Result<Self::Data, Error>> {
                Box::pin(async move {
                    let mut parts = parts;
                    $(
                        let $ty = $ty::from_request_parts(&mut parts, &()).await
                            .map_err(|r| rejection(r.into_response()))?;
                    )*
                    (self)($($ty),*).await.into_result()
                })
            }
        }
    };
}

impl_load!();
impl_load!(T1);
impl_load!(T1, T2);
impl_load!(T1, T2, T3);
impl_load!(T1, T2, T3, T4);
impl_load!(T1, T2, T3, T4, T5);
impl_load!(T1, T2, T3, T4, T5, T6);
impl_load!(T1, T2, T3, T4, T5, T6, T7);
impl_load!(T1, T2, T3, T4, T5, T6, T7, T8);
impl_load!(T1, T2, T3, T4, T5, T6, T7, T8, T9);
impl_load!(T1, T2, T3, T4, T5, T6, T7, T8, T9, T10);
impl_load!(T1, T2, T3, T4, T5, T6, T7, T8, T9, T10, T11);
impl_load!(T1, T2, T3, T4, T5, T6, T7, T8, T9, T10, T11, T12);

pub(crate) type LoadFn = dyn Fn(
        Parts,
    )
        -> BoxFuture<'static, Result<(Box<serde_json::value::RawValue>, Vec<PendingStream>), Error>>
    + Send
    + Sync;

#[derive(Clone)]
pub(crate) struct ErasedLoad {
    pub(crate) call: Arc<LoadFn>,
    pub(crate) data_type: fn(&mut crate::codegen::TypeCollector) -> TsType,
}

impl ErasedLoad {
    pub(crate) fn new<L: Load<A>, A>(load: L) -> Self {
        Self {
            call: Arc::new(move |parts| {
                let load = load.clone();
                Box::pin(async move {
                    let data = load.call(parts).await?;
                    let (json, streams) = serialize_with_streams(&data);
                    let json = json.map_err(Error::unexpected)?;
                    let json = match json.as_bytes().first() {
                        Some(b'{') => json,
                        Some(b'n') => "{}".to_owned(),
                        _ => {
                            let other: Value = serde_json::from_str(&json).unwrap_or(Value::Null);
                            return Err(Error::unexpected(crate::error::Message(format!(
                                "a load function must return an object, got {}",
                                json_kind(&other)
                            ))));
                        }
                    };
                    let raw = serde_json::value::RawValue::from_string(json)
                        .map_err(Error::unexpected)?;
                    Ok((raw, streams))
                })
            }),
            data_type: ts_type::<L::Data>,
        }
    }
}

fn json_kind(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "an array",
        Value::Object(_) => "an object",
    }
}

/// The failure side of an action, like SvelteKit's `fail(400, { ... })`.
pub enum ActionError<F = ()> {
    /// A validation failure: re-render the page with `form` set to `data` and this status.
    Fail { status: StatusCode, data: F },
    /// Field-level problems, like SvelteKit's `invalid()`. A remote form shows them through
    /// `fields.<name>.issues()`. A page action receives `{ issues }` as its `form`.
    Invalid(Vec<Issue>),
    /// Any other error, handled like a load error.
    Error(Error),
}

/// One validation problem, attached to a field by its path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
pub struct Issue {
    /// The field's name split at dots, such as `["address", "street"]`. Empty for the form as a
    /// whole.
    pub path: Vec<String>,
    pub message: String,
}

/// An issue with the field named `field`, or with the whole form when `field` is empty.
pub fn issue(field: &str, message: impl Into<String>) -> Issue {
    Issue {
        path: field
            .split('.')
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect(),
        message: message.into(),
    }
}

/// Rejects a form with field-level issues.
pub fn invalid<F>(issues: impl IntoIterator<Item = Issue>) -> ActionError<F> {
    ActionError::Invalid(issues.into_iter().collect())
}

/// Fails an action with a status and data for the page's `form` prop.
///
/// # Panics
///
/// Panics when `status` is not a 4xx code.
pub fn fail<F>(status: u16, data: F) -> ActionError<F> {
    let status = StatusCode::from_u16(status).expect("a valid HTTP status code");
    assert!(
        status.is_client_error(),
        "fail() needs a 4xx status, got {status}"
    );
    ActionError::Fail { status, data }
}

impl<F> From<Error> for ActionError<F> {
    fn from(e: Error) -> Self {
        ActionError::Error(e)
    }
}

impl<F, E> From<E> for ActionError<F>
where
    E: std::error::Error + Send + Sync + 'static,
{
    fn from(e: E) -> Self {
        ActionError::Error(Error::Unexpected(Box::new(e)))
    }
}

/// `Result` type for actions.
pub type ActionResult<T = (), F = ()> = Result<T, ActionError<F>>;

/// The type of an action that never fails with [`fail`]. Generated TypeScript leaves it out.
#[derive(Serialize)]
pub enum NoFailure {}

impl ts_rs::TS for NoFailure {
    type WithoutGenerics = Self;
    type OptionInnerType = Self;
    fn name(_: &ts_rs::Config) -> String {
        "never".into()
    }
    fn inline(_: &ts_rs::Config) -> String {
        "never".into()
    }
}

#[doc(hidden)]
pub enum ActionOutcome {
    Success(Value),
    Failure(StatusCode, Value),
    Invalid(Vec<Issue>),
    Error(Error),
}

impl ActionOutcome {
    pub(crate) fn issues_as_failure(self) -> Self {
        match self {
            ActionOutcome::Invalid(issues) => ActionOutcome::Failure(
                StatusCode::BAD_REQUEST,
                serde_json::json!({ "issues": issues }),
            ),
            other => other,
        }
    }
}

/// What an action returns: `Result<T, Error>` or `Result<T, ActionError<F>>`.
pub trait ActionOutput: Send + 'static {
    type Success: Serialize + ts_rs::TS + 'static;
    type Failure: Serialize + ts_rs::TS + 'static;
    fn into_outcome(self) -> ActionOutcome;
}

fn to_value<T: Serialize>(data: &T) -> Result<Value, Error> {
    serde_json::to_value(data).map_err(Error::unexpected)
}

impl<T, F> ActionOutput for Result<T, ActionError<F>>
where
    T: Serialize + ts_rs::TS + Send + 'static,
    F: Serialize + ts_rs::TS + Send + 'static,
{
    type Success = T;
    type Failure = F;
    fn into_outcome(self) -> ActionOutcome {
        match self {
            Ok(data) => match to_value(&data) {
                Ok(v) => ActionOutcome::Success(v),
                Err(e) => ActionOutcome::Error(e),
            },
            Err(ActionError::Fail { status, data }) => match to_value(&data) {
                Ok(v) => ActionOutcome::Failure(status, v),
                Err(e) => ActionOutcome::Error(e),
            },
            Err(ActionError::Invalid(issues)) => ActionOutcome::Invalid(issues),
            Err(ActionError::Error(e)) => ActionOutcome::Error(e),
        }
    }
}

impl<T> ActionOutput for Result<T, Error>
where
    T: Serialize + ts_rs::TS + Send + 'static,
{
    type Success = T;
    type Failure = NoFailure;
    fn into_outcome(self) -> ActionOutcome {
        match self {
            Ok(data) => match to_value(&data) {
                Ok(v) => ActionOutcome::Success(v),
                Err(e) => ActionOutcome::Error(e),
            },
            Err(e) => ActionOutcome::Error(e),
        }
    }
}

/// A form action: an `async fn` whose arguments are extractors, the last of which may read the
/// body (such as [`Form`](crate::Form)).
pub trait Action<Args>: Clone + Send + Sync + 'static {
    type Success: Serialize + ts_rs::TS + 'static;
    type Failure: Serialize + ts_rs::TS + 'static;
    fn call(self, req: Request) -> BoxFuture<'static, ActionOutcome>;
}

macro_rules! impl_action {
    ([$($ty:ident),*], $last:ident) => {
        #[allow(non_snake_case, unused_mut, unused_variables)]
        impl<F, Fut, R, M, $($ty,)* $last> Action<(M, $($ty,)* $last,)> for F
        where
            F: FnOnce($($ty,)* $last) -> Fut + Clone + Send + Sync + 'static,
            Fut: Future<Output = R> + Send + 'static,
            R: ActionOutput,
            $($ty: FromRequestParts<()> + Send + 'static,)*
            $last: FromRequest<(), M> + Send + 'static,
        {
            type Success = R::Success;
            type Failure = R::Failure;

            fn call(self, req: Request) -> BoxFuture<'static, ActionOutcome> {
                Box::pin(async move {
                    let (mut parts, body) = req.into_parts();
                    $(
                        let $ty = match $ty::from_request_parts(&mut parts, &()).await {
                            Ok(v) => v,
                            Err(r) => return ActionOutcome::Error(rejection(r.into_response())),
                        };
                    )*
                    let req = Request::from_parts(parts, body);
                    let $last = match $last::from_request(req, &()).await {
                        Ok(v) => v,
                        Err(r) => return ActionOutcome::Error(rejection(r.into_response())),
                    };
                    (self)($($ty,)* $last).await.into_outcome()
                })
            }
        }
    };
}

impl<F, Fut, R> Action<()> for F
where
    F: FnOnce() -> Fut + Clone + Send + Sync + 'static,
    Fut: Future<Output = R> + Send + 'static,
    R: ActionOutput,
{
    type Success = R::Success;
    type Failure = R::Failure;

    fn call(self, _req: Request) -> BoxFuture<'static, ActionOutcome> {
        Box::pin(async move { (self)().await.into_outcome() })
    }
}

impl_action!([], T1);
impl_action!([T1], T2);
impl_action!([T1, T2], T3);
impl_action!([T1, T2, T3], T4);
impl_action!([T1, T2, T3, T4], T5);
impl_action!([T1, T2, T3, T4, T5], T6);
impl_action!([T1, T2, T3, T4, T5, T6], T7);
impl_action!([T1, T2, T3, T4, T5, T6, T7], T8);
impl_action!([T1, T2, T3, T4, T5, T6, T7, T8], T9);
impl_action!([T1, T2, T3, T4, T5, T6, T7, T8, T9], T10);
impl_action!([T1, T2, T3, T4, T5, T6, T7, T8, T9, T10], T11);
impl_action!([T1, T2, T3, T4, T5, T6, T7, T8, T9, T10, T11], T12);

#[derive(Clone)]
pub(crate) struct ErasedAction {
    pub(crate) call: Arc<dyn Fn(Request) -> BoxFuture<'static, ActionOutcome> + Send + Sync>,
    pub(crate) success_type: fn(&mut crate::codegen::TypeCollector) -> TsType,
    pub(crate) failure_type: fn(&mut crate::codegen::TypeCollector) -> TsType,
}

impl ErasedAction {
    pub(crate) fn new<A: Action<Args>, Args>(action: A) -> Self {
        Self {
            call: Arc::new(move |req| action.clone().call(req)),
            success_type: ts_type::<A::Success>,
            failure_type: ts_type::<A::Failure>,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issues_split_field_paths_at_dots() {
        assert_eq!(
            issue("address.street", "Required").path,
            ["address", "street"]
        );
        assert!(issue("", "Whole form").path.is_empty());
    }

    fn parts() -> Parts {
        http::Request::new(()).into_parts().0
    }

    #[derive(Serialize, ts_rs::TS)]
    struct Page {
        title: String,
        count: u32,
    }

    #[tokio::test]
    async fn a_load_serializes_its_data_to_json_once() {
        let load = ErasedLoad::new(|| async {
            Ok::<_, Error>(Page {
                title: "<hi>".into(),
                count: 2,
            })
        });
        let (json, streams) = (load.call)(parts()).await.unwrap();
        assert_eq!(json.get(), r#"{"title":"<hi>","count":2}"#);
        assert!(streams.is_empty());
    }

    #[tokio::test]
    async fn a_load_without_data_is_an_empty_object() {
        let load = ErasedLoad::new(|| async { Ok::<_, Error>(()) });
        let (json, _) = (load.call)(parts()).await.unwrap();
        assert_eq!(json.get(), "{}");
    }

    #[tokio::test]
    async fn a_load_must_return_an_object() {
        let load = ErasedLoad::new(|| async { Ok::<_, Error>(vec![1, 2]) });
        let err = match (load.call)(parts()).await {
            Err(e) => e.to_string(),
            Ok(_) => panic!("a list is not page data"),
        };
        assert!(err.contains("must return an object, got an array"), "{err}");
    }

    #[test]
    fn page_actions_see_issues_as_a_400_failure() {
        let outcome = ActionOutcome::Invalid(vec![issue("name", "Required")]).issues_as_failure();
        match outcome {
            ActionOutcome::Failure(status, data) => {
                assert_eq!(status, StatusCode::BAD_REQUEST);
                assert_eq!(data["issues"][0]["path"][0], "name");
                assert_eq!(data["issues"][0]["message"], "Required");
            }
            _ => panic!("expected a failure"),
        }
    }
}
