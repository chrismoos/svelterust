//! Server-Sent Events responses for `+server.rs` endpoints.
//!
//! ```ignore
//! use svelterust::axum::response::Response;
//! use svelterust::futures::{StreamExt, stream};
//! use svelterust::sse::{Event, sse};
//!
//! pub async fn GET() -> Response {
//!     let events = stream::iter(0..3).map(|i| Event::default().event("tick").data(i.to_string()));
//!     sse(events)
//! }
//! ```

use std::convert::Infallible;
use std::time::Duration;

use axum::http::HeaderValue;
use axum::response::sse::{KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures::{Stream, StreamExt};

pub use axum::response::sse::Event;

/// Shorter than the common 30 to 60 second idle timeouts of proxies.
const DEFAULT_KEEP_ALIVE: Duration = Duration::from_secs(15);

/// Builds a Server-Sent Events response from a stream of [`Event`]s.
///
/// The response sends a keep-alive comment every 15 seconds and sets `x-accel-buffering: no`, so that
/// proxies such as nginx do not buffer it.
pub fn sse<S>(stream: S) -> Response
where
    S: Stream<Item = Event> + Send + 'static,
{
    sse_keep_alive(stream, DEFAULT_KEEP_ALIVE)
}

/// Like [`sse`], with an explicit keep-alive interval.
pub fn sse_keep_alive<S>(stream: S, keep_alive: Duration) -> Response
where
    S: Stream<Item = Event> + Send + 'static,
{
    let stream = stream.map(Ok::<Event, Infallible>);
    let mut response = Sse::new(stream)
        .keep_alive(KeepAlive::new().interval(keep_alive))
        .into_response();
    response
        .headers_mut()
        .insert("x-accel-buffering", HeaderValue::from_static("no"));
    response
}
