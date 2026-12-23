use svelterust::ClientAddress;
use svelterust::prelude::*;

use crate::routes::env::static_private;

#[derive(Serialize)]
pub struct Info {
    static_secret: &'static str,
    runtime_secret: Option<String>,
    public_seen_as_private: Option<String>,
    client: String,
}

#[allow(non_snake_case)]
pub async fn GET(ClientAddress(client): ClientAddress) -> Json<Info> {
    Json(Info {
        static_secret: static_private::DEMO_STATIC_SECRET,
        runtime_secret: svelterust::env::private("DEMO_RUNTIME_SECRET"),
        public_seen_as_private: svelterust::env::private("PUBLIC_SITE_NAME"),
        client: client.to_string(),
    })
}
