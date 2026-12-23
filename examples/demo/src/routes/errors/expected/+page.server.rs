use svelterust::prelude::*;

pub async fn load() -> Result<()> {
    Err(error(418, "I'm a teapot"))
}
