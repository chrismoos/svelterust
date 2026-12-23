use std::time::{SystemTime, UNIX_EPOCH};

use svelterust::axum::http::HeaderMap;
use svelterust::prelude::*;

#[derive(Serialize)]
pub struct Time {
    now: u128,
    from_ssr: bool,
}

#[allow(non_snake_case)]
pub async fn GET(headers: HeaderMap) -> Json<Time> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default();
    Json(Time {
        now,
        from_ssr: headers.contains_key("x-from-ssr"),
    })
}
