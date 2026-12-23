use svelterust::prelude::*;

use super::Params;

#[derive(Serialize, TS)]
pub struct PageData {
    greeting: String,
}

pub async fn load(p: Params) -> Result<PageData> {
    let greeting = match p.lang.as_deref() {
        Some("fr") => "Bonjour",
        Some("de") => "Hallo",
        _ => "Hello",
    };
    Ok(PageData {
        greeting: greeting.into(),
    })
}
