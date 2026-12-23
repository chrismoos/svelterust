use svelterust::axum::http::Method;
use svelterust::prelude::*;

pub async fn fallback(method: Method, body: String) -> String {
    format!("{method} {body}")
}
