use svelterust::prelude::*;

#[derive(Deserialize)]
pub struct FromParent {
    multiplier: u32,
}

#[derive(Serialize, TS)]
pub struct PageData {
    result: u32,
}

/// `Parent` waits for the layout's load, like `await parent()`.
pub async fn load(Parent(parent): Parent<FromParent>) -> Result<PageData> {
    Ok(PageData {
        result: parent.multiplier * 14,
    })
}
