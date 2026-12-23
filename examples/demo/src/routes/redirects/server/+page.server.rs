use svelterust::prelude::*;

pub async fn load() -> Result<()> {
    Err(redirect(307, "/about?from=server"))
}
