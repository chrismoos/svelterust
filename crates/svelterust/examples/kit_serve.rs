//! Serves any `svelterust/adapter` output from disk: `cargo run --example kit_serve -- build`.

use std::path::PathBuf;

#[tokio::main]
async fn main() {
    let dir = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| "build".into());
    svelterust::KitApp::new(svelterust::assets::Directory(dir))
        .function("echo", |value: svelterust::serde_json::Value| async move {
            Ok(value)
        })
        .run()
        .await;
}
