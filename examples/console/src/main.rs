#[tokio::main]
async fn main() {
    svelterust_console::app(svelterust::assets!()).run().await;
}
