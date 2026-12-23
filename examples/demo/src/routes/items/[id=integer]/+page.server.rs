use svelterust::prelude::*;

#[derive(Deserialize)]
pub struct ItemParams {
    id: u32,
}

#[derive(Serialize, TS)]
pub struct PageData {
    id: u32,
    double: u32,
}

/// `Params` deserializes into any type, so the id is a number.
pub async fn load(Params(p): Params<ItemParams>) -> Result<PageData> {
    Ok(PageData {
        id: p.id,
        double: p.id * 2,
    })
}
