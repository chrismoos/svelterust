use svelterust::prelude::*;

use crate::db::User;

#[derive(Serialize, TS)]
pub struct LayoutData {
    user: Option<User>,
}

pub async fn load(
    svelterust::OptionalLocals(user): svelterust::OptionalLocals<User>,
) -> Result<LayoutData> {
    Ok(LayoutData { user })
}
