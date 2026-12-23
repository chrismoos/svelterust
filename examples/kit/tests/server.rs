use http_body_util::BodyExt;
use svelterust::axum::body::Body;
use svelterust::axum::http::{Request, StatusCode, header};
use tower::ServiceExt;

const FORM: &str = "application/x-www-form-urlencoded";

async fn send(router: &svelterust::axum::Router, req: Request<Body>) -> (StatusCode, String) {
    let resp = router.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&body).into_owned())
}

fn get(path: &str) -> Request<Body> {
    Request::get(path)
        .header(header::HOST, "localhost")
        .body(Body::empty())
        .unwrap()
}

fn post_form(path: &str, body: &str) -> Request<Body> {
    Request::post(path)
        .header(header::HOST, "localhost")
        .header(header::ORIGIN, "http://localhost")
        .header(header::CONTENT_TYPE, FORM)
        .header(header::ACCEPT, "text/html")
        .body(Body::from(body.to_owned()))
        .unwrap()
}

#[tokio::test]
async fn pages_render_with_data_from_rust() {
    let router = svelterust_kit_example::app()
        .start()
        .await
        .unwrap()
        .router();
    let (status, html) = send(&router, get("/")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(html.contains("Hello, SvelteKit, from Rust"), "{html}");
}

#[tokio::test]
async fn form_actions_reach_rust_state() {
    let router = svelterust_kit_example::app()
        .start()
        .await
        .unwrap()
        .router();
    let (status, html) = send(&router, post_form("/todos?/add", "text=write+tests")).await;
    assert_eq!(status, StatusCode::OK, "{html}");
    let (_, html) = send(&router, get("/todos")).await;
    assert!(html.contains("write tests"), "{html}");
    assert!(html.contains("1 open"), "{html}");

    let (status, html) = send(&router, post_form("/todos?/add", "text=")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(html.contains("Write something first."), "{html}");
}

#[tokio::test]
async fn rust_routes_answer_before_sveltekit() {
    let router = svelterust_kit_example::app()
        .start()
        .await
        .unwrap()
        .router();
    assert_eq!(
        send(&router, get("/rust/health")).await,
        (StatusCode::OK, "ok".into())
    );
    let (status, body) = send(&router, get("/api/time")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.starts_with("{\"now\":"), "{body}");
    assert_eq!(
        send(&router, get("/missing")).await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn streamed_data_arrives_in_the_same_response() {
    let router = svelterust_kit_example::app()
        .start()
        .await
        .unwrap()
        .router();
    let (status, html) = send(&router, get("/stream")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(html.contains("Waiting for Rust"), "{html}");
    assert!(
        html.contains("Hello, a streamed promise, from Rust"),
        "{html}"
    );
}

#[test]
fn generated_types_match_the_checked_in_file() {
    let generated = svelterust_kit_example::app().types();
    let on_disk = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/lib/rust.server.ts"
    ))
    .unwrap();
    assert_eq!(
        generated, on_disk,
        "run `cargo run -- codegen` to refresh src/lib/rust.server.ts"
    );
}

#[tokio::test]
async fn bodies_over_the_size_limit_are_refused() {
    let router = svelterust_kit_example::app()
        .start()
        .await
        .unwrap()
        .router();
    let oversized = format!("text={}", "a".repeat(3 * 1024 * 1024));
    let (status, _) = send(&router, post_form("/todos?/add", &oversized)).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
}
