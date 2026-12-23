use svelterust::axum::response::Response;
use svelterust::futures::{StreamExt, stream};
use svelterust::sse::{Event, sse};

pub async fn GET() -> Response {
    let events = stream::iter(0..3).map(|i| Event::default().event("tick").data(i.to_string()));
    sse(events)
}
