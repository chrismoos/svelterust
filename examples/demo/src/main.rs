#[tokio::main]
async fn main() {
    svelterust_demo::app(svelterust::assets!()).run().await;
}
