use std::sync::atomic::{AtomicU64, Ordering};

use svelterust::axum::extract::Request;
use svelterust::axum::http;
use svelterust::axum::response::Response;
use svelterust::bytes::Bytes;
use svelterust::{Fetch, Resolve, Sequence, UnexpectedError};

use crate::db::{Db, User};

pub const SESSION_COOKIE: &str = "session";

/// Outermost first.
pub async fn handle(request: Request, resolve: Resolve) -> Response {
    Sequence::new()
        .then(powered_by)
        .then(session)
        .run(request, resolve)
        .await
}

async fn session(mut request: Request, resolve: Resolve) -> Response {
    let db = request.extensions().get::<Db>().cloned();
    let token = request
        .headers()
        .get_all(http::header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|c| c.trim().strip_prefix("session=").map(str::to_owned));
    if let (Some(db), Some(token)) = (db, token)
        && let Some(user) = db.session(&token)
    {
        request.extensions_mut().insert::<User>(user);
    }
    resolve.run(request).await
}

async fn powered_by(request: Request, resolve: Resolve) -> Response {
    let mut response = resolve.run(request).await;
    response
        .headers_mut()
        .insert("x-powered-by", http::HeaderValue::from_static("svelterust"));
    response
}

#[derive(serde::Serialize)]
pub struct AppError {
    message: String,
    id: String,
}

static ERRORS: AtomicU64 = AtomicU64::new(1);

pub fn handle_error(error: &UnexpectedError) -> Option<AppError> {
    let id = format!("E{}", ERRORS.fetch_add(1, Ordering::Relaxed));
    eprintln!("[{id}] {} {}: {}", error.method, error.url, error.message);
    Some(AppError {
        message: "Something went wrong on our side".into(),
        id,
    })
}

pub async fn handle_fetch(
    mut request: http::Request<Bytes>,
    fetch: Fetch,
) -> http::Response<Bytes> {
    request
        .headers_mut()
        .insert("x-from-ssr", http::HeaderValue::from_static("1"));
    fetch.run(request).await
}
