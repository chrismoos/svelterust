#[tokio::main]
async fn main() {
    svelterust::KitApp::new(svelterust::assets!()).run().await;
}
