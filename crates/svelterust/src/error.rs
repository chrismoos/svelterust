use std::fmt;

use axum::response::{IntoResponse, Response};
use http::StatusCode;
use serde::Serialize;
use serde_json::{Value, json};

/// The error type of loads, actions and hooks.
///
/// `?` converts any `std::error::Error` into [`Error::Unexpected`], which renders a 500 page
/// and goes through `handle_error`. Use [`error`] for an expected HTTP error such as a 404 and
/// [`redirect`] to send the visitor elsewhere.
pub enum Error {
    /// An expected error with a status and an `App.Error` body, like SvelteKit's `error()`.
    Http { status: StatusCode, body: Value },
    /// A redirect, like SvelteKit's `redirect()`.
    Redirect {
        status: StatusCode,
        location: String,
    },
    /// A ready-made response, returned as is. Extractor rejections end up here.
    Response(Box<Response>),
    /// Anything else. The details are logged and passed to `handle_error`, never sent to the browser.
    Unexpected(Box<dyn std::error::Error + Send + Sync + 'static>),
}

/// `Result` with [`Error`] as the error type.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// An expected HTTP error with a message, like SvelteKit's `error(404, 'Not found')`.
///
/// # Panics
///
/// Panics when `status` is not a 4xx or 5xx code, the same as SvelteKit throwing on it.
pub fn error(status: u16, message: impl Into<String>) -> Error {
    error_with(status, json!({ "message": message.into() }))
}

/// An expected HTTP error with a custom `App.Error` body. The body must serialize to an object
/// with a `message` string.
pub fn error_with(status: u16, body: impl Serialize) -> Error {
    let status = StatusCode::from_u16(status).expect("a valid HTTP status code");
    assert!(
        status.is_client_error() || status.is_server_error(),
        "error() needs a 4xx or 5xx status, got {status}"
    );
    let body = serde_json::to_value(body).unwrap_or_else(|e| json!({ "message": e.to_string() }));
    Error::Http { status, body }
}

/// A redirect, like SvelteKit's `redirect(303, '/login')`.
///
/// # Panics
///
/// Panics when `status` is not between 300 and 308.
pub fn redirect(status: u16, location: impl Into<String>) -> Error {
    assert!(
        (300..=308).contains(&status),
        "redirect() needs a status between 300 and 308, got {status}"
    );
    Error::Redirect {
        status: StatusCode::from_u16(status).expect("a valid redirect status"),
        location: location.into(),
    }
}

impl Error {
    /// Wraps any error as [`Error::Unexpected`].
    pub fn unexpected(e: impl Into<Box<dyn std::error::Error + Send + Sync + 'static>>) -> Self {
        Error::Unexpected(e.into())
    }

    /// The HTTP status this error renders with.
    pub fn status(&self) -> StatusCode {
        match self {
            Error::Http { status, .. } | Error::Redirect { status, .. } => *status,
            Error::Response(r) => r.status(),
            Error::Unexpected(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl<E> From<E> for Error
where
    E: std::error::Error + Send + Sync + 'static,
{
    fn from(e: E) -> Self {
        Error::Unexpected(Box::new(e))
    }
}

impl fmt::Debug for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Http { status, body } => write!(f, "Http({status}, {body})"),
            Error::Redirect { status, location } => write!(f, "Redirect({status}, {location})"),
            Error::Response(r) => write!(f, "Response({})", r.status()),
            Error::Unexpected(e) => write!(f, "Unexpected({e:?})"),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Http { status, body } => {
                write!(
                    f,
                    "{status}: {}",
                    body.get("message").and_then(Value::as_str).unwrap_or("")
                )
            }
            Error::Redirect { status, location } => write!(f, "redirect {status} to {location}"),
            Error::Response(r) => write!(f, "response with status {}", r.status()),
            Error::Unexpected(e) => write!(f, "{e}"),
        }
    }
}

/// Lets a `String` or `&str` become an error, as in `Err("...")?`.
#[derive(Debug)]
pub struct Message(pub String);

impl fmt::Display for Message {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Message {}

/// Expected errors become JSON bodies with their status. Unexpected errors become a 500 without
/// details.
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        match self {
            Error::Http { status, body } => (status, axum::Json(body)).into_response(),
            Error::Redirect { status, location } => {
                (status, [(http::header::LOCATION, location)]).into_response()
            }
            Error::Response(r) => *r,
            Error::Unexpected(e) => {
                tracing::error!(error = %e, "unexpected error in endpoint");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    axum::Json(json!({ "message": "Internal Error" })),
                )
                    .into_response()
            }
        }
    }
}
