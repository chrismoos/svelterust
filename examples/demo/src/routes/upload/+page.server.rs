use svelterust::prelude::*;

#[derive(Serialize, TS)]
pub struct Uploaded {
    name: String,
    size: u32,
}

pub mod actions {
    use super::*;

    pub async fn default(mut multipart: Multipart) -> ActionResult<Uploaded, String> {
        while let Some(field) = multipart.next_field().await.map_err(Error::unexpected)? {
            let name = field.file_name().unwrap_or("").to_owned();
            if field.name() == Some("file") && !name.is_empty() {
                let bytes = field.bytes().await.map_err(Error::unexpected)?;
                return Ok(Uploaded {
                    name,
                    size: bytes.len() as u32,
                });
            }
        }
        Err(fail(400, "Choose a file first".to_owned()))
    }
}
