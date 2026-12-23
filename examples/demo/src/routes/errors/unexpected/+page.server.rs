use svelterust::prelude::*;

pub async fn load() -> Result<()> {
    std::fs::read_to_string("/this/file/does/not/exist")?;
    Ok(())
}
