use std::time::{SystemTime, UNIX_EPOCH};

use svelterust::prelude::*;

#[derive(Serialize, TS)]
pub struct PageData {
    greeting: String,
    rendered_at: u64,
}

pub async fn load() -> Result<PageData> {
    let rendered_at = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    Ok(PageData {
        greeting: "Hello from a Rust load function".into(),
        rendered_at,
    })
}
