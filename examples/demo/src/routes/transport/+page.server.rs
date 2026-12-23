use svelterust::Encoded;
use svelterust::prelude::*;

use crate::geometry::Vector;

#[derive(Serialize, TS)]
pub struct PageData {
    point: Encoded<Vector>,
}

pub async fn load() -> Result<PageData> {
    Ok(PageData {
        point: Encoded(Vector { x: 3.0, y: 4.0 }),
    })
}
