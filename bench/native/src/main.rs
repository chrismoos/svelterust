mod routes {
    svelterust::routes!();
}

#[tokio::main]
async fn main() {
    svelterust::App::new(routes::bindings(), svelterust::assets!())
        .run()
        .await;
}
