use svelterust::prelude::*;

#[derive(Deserialize)]
pub struct File {
    url: String,
}

#[allow(non_snake_case)]
pub async fn GET(Query(file): Query<File>) -> Result<String> {
    let bytes = svelterust::read(&file.url).ok_or_else(|| error(404, "No such file"))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}
