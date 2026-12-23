use svelterust::prelude::*;

#[derive(Serialize, TS)]
pub struct LayoutData {
    section: String,
    multiplier: u32,
}

pub async fn load() -> Result<LayoutData> {
    Ok(LayoutData {
        section: "Parent section".into(),
        multiplier: 3,
    })
}
