//! These tests build without an engine, so a hand-written manifest replaces the Vite build and no
//! page renders.
#![cfg(not(any(feature = "v8", feature = "quickjs")))]

use std::borrow::Cow;
use std::net::SocketAddr;
use std::time::Duration;

use futures::StreamExt;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use svelterust::assets::{Asset, Assets};
use svelterust::axum::body::Body;
use svelterust::axum::http::{Request, StatusCode, header};
use svelterust::{App, Bindings, PageOptions, Result, Server, Socket};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tower::ServiceExt;

const TEST_TIMEOUT: Duration = Duration::from_secs(10);
const START_SCRIPT: &str = "_app/immutable/entry/start.js";
const SOCKET_ID: &str = "routes/feed/updates";

struct Build(Value);

impl Assets for Build {
    fn get(&self, path: &str) -> Option<Asset> {
        (path == "manifest.json").then(|| Asset {
            data: Cow::Owned(self.0.to_string().into_bytes()),
            etag: "test".into(),
        })
    }
}

fn manifest(page_options: Value) -> Value {
    json!({
        "version": "1",
        "app_template": "<html><head>%sveltekit.head%</head><body>%sveltekit.body%</body></html>",
        "error_template": "%sveltekit.status% %sveltekit.error.message%",
        "nodes": [
            { "index": 0, "kind": "layout", "id": "/" },
            { "index": 1, "kind": "error", "id": "/" },
            {
                "index": 2,
                "kind": "page",
                "id": "/",
                "universal": "src/routes/+page.ts",
                "options": page_options,
            },
        ],
        "routes": [
            { "id": "/", "pattern": "^/$", "params": [], "layouts": [0], "errors": [1], "page": 2 },
        ],
        "client": { "start": START_SCRIPT, "imports": [], "css": [] },
        "ssr": "server/ssr.js",
    })
}

async fn held_open(mut socket: Socket<String, String>) -> Result<()> {
    while socket.recv().await.is_some() {}
    Ok(())
}

fn app(manifest: Value) -> App {
    let mut bindings = Bindings::new("src/routes", &[]);
    bindings.remote_socket(SOCKET_ID, held_open);
    App::new(bindings, Build(manifest))
}

fn get(path: &str) -> Request<Body> {
    Request::get(path)
        .header(header::HOST, "localhost")
        .header(header::ACCEPT, "text/html")
        .body(Body::empty())
        .unwrap()
}

async fn send(server: &Server, req: Request<Body>) -> (StatusCode, String) {
    let resp = server.router().oneshot(req).await.unwrap();
    let status = resp.status();
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&body).into_owned())
}

#[tokio::test]
async fn a_page_rendered_in_the_browser_is_served_as_a_shell() {
    let server = app(manifest(json!({ "ssr": false })))
        .start()
        .await
        .unwrap();

    let (status, body) = send(&server, get("/")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains(START_SCRIPT), "{body}");

    let (status, body) = send(&server, get("/missing")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body.contains("404"), "{body}");
}

#[tokio::test]
async fn a_rust_page_option_turns_server_rendering_off_too() {
    let mut bindings = Bindings::new("src/routes", &[]);
    bindings.page_options(
        "/",
        PageOptions {
            ssr: Some(false),
            ..PageOptions::default()
        },
    );
    let server = App::new(bindings, Build(manifest(json!({}))))
        .start()
        .await
        .unwrap();
    assert_eq!(send(&server, get("/")).await.0, StatusCode::OK);
}

#[tokio::test]
async fn an_app_that_needs_an_engine_does_not_start() {
    let Err(error) = app(manifest(json!({}))).start().await else {
        panic!("a page that renders on the server started without an engine");
    };
    assert!(error.0.contains("/ renders on the server"), "{error}");

    let mut computed = manifest(json!({ "ssr": false }));
    computed["nodes"][2]["options_dynamic"] = json!(true);
    computed["reroute"] = json!(true);
    let Err(error) = app(computed).start().await else {
        panic!("an app with a reroute hook started without an engine");
    };
    assert!(error.0.contains("computes a page option"), "{error}");
    assert!(error.0.contains("reroute"), "{error}");
}

#[tokio::test]
async fn shutdown_closes_sockets_and_refuses_requests() {
    let server = app(manifest(json!({ "ssr": false })))
        .start()
        .await
        .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    let router = server.router();
    tokio::spawn(async move { svelterust::axum::serve(listener, router).await });

    let mut request = format!("ws://{addr}/_app/remote/{SOCKET_ID}")
        .into_client_request()
        .unwrap();
    request
        .headers_mut()
        .insert("origin", format!("http://{addr}").parse().unwrap());
    let (mut client, _) = tokio_tungstenite::connect_async(request).await.unwrap();

    server.shutdown().await;

    let closed = tokio::time::timeout(TEST_TIMEOUT, async {
        loop {
            match client.next().await {
                Some(Ok(Message::Close(frame))) => break frame,
                Some(Ok(_)) => {}
                other => panic!("the socket ended without a close frame: {other:?}"),
            }
        }
    })
    .await
    .expect("the socket closes");
    assert_eq!(closed.map(|frame| frame.code), Some(CloseCode::Away));
    assert_eq!(
        send(&server, get("/")).await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
}

#[tokio::test]
async fn serving_ends_when_the_callers_shutdown_completes() {
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let serving = tokio::spawn(app(manifest(json!({ "ssr": false }))).serve_with_shutdown(
        "127.0.0.1:0".parse().unwrap(),
        async {
            let _ = stopped.await;
        },
    ));
    stop.send(()).unwrap();
    let served = tokio::time::timeout(TEST_TIMEOUT, serving)
        .await
        .expect("serving ends")
        .unwrap();
    assert!(served.is_ok(), "{served:?}");
}
