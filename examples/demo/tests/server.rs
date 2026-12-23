//! These tests need the output of `vite build`.

use std::path::PathBuf;

use http_body_util::BodyExt;
use svelterust::axum::body::Body;
use svelterust::axum::http::{Method, Request, StatusCode, header};
use svelterust::{App, Server};
use tower::ServiceExt;

fn build_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("build")
}

async fn start(configure: impl FnOnce(App) -> App) -> Server {
    assert!(
        build_dir().join("manifest.json").exists(),
        "run `vite build` in examples/demo first"
    );
    configure(svelterust_demo::app(svelterust::assets::Directory(build_dir())).js_workers(1))
        .start()
        .await
        .unwrap()
}

async fn send(
    server: &Server,
    req: Request<Body>,
) -> (StatusCode, svelterust::axum::http::HeaderMap, String) {
    let resp = server.router().oneshot(req).await.unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    (status, headers, String::from_utf8_lossy(&body).into_owned())
}

fn get(path: &str) -> Request<Body> {
    Request::get(path)
        .header(header::HOST, "localhost")
        .header(header::ACCEPT, "text/html")
        .body(Body::empty())
        .unwrap()
}

#[tokio::test]
async fn csp_nonces_reach_the_header_and_every_inline_script() {
    let server = start(|app| app.csp("default-src 'self'; script-src 'self' 'nonce'")).await;
    let (status, headers, html) = send(&server, get("/")).await;
    assert_eq!(status, StatusCode::OK);
    let csp = headers[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
    let nonce = csp
        .split("'nonce-")
        .nth(1)
        .unwrap()
        .split('\'')
        .next()
        .unwrap();
    assert!(nonce.len() >= 16);
    assert!(
        html.contains(&format!("<script nonce=\"{nonce}\">")),
        "{html}"
    );
    let (_, headers2, _) = send(&server, get("/")).await;
    assert_ne!(
        headers2[header::CONTENT_SECURITY_POLICY],
        headers[header::CONTENT_SECURITY_POLICY],
        "a fresh nonce per request"
    );
}

#[tokio::test]
async fn prerendering_follows_links_from_prerenderable_pages() {
    let server = start(|app| app).await;
    server.prerender().await;
    let (status, _, first) = send(&server, get("/blog/one-binary")).await;
    assert_eq!(status, StatusCode::OK);
    let (_, _, second) = send(&server, get("/blog/one-binary")).await;
    assert_eq!(first, second);
    assert!(first.contains("One binary"));
}

#[tokio::test]
async fn head_requests_get_headers_and_unsupported_methods_get_405() {
    let server = start(|app| app).await;
    let (status, headers, body) = send(
        &server,
        Request::head("/about")
            .header(header::HOST, "localhost")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        headers[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/html")
    );
    assert!(body.is_empty());

    let (status, headers, _) = send(
        &server,
        Request::builder()
            .method(Method::PUT)
            .uri("/about")
            .header(header::HOST, "localhost")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(headers[header::ALLOW], "GET, HEAD");

    let (status, _, body) = send(
        &server,
        Request::post("/about")
            .header(header::HOST, "localhost")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    assert!(body.contains("No form actions exist"));
}

#[tokio::test]
async fn cookies_set_during_a_data_request_reach_the_response() {
    let server = start(|app| app).await;
    let (status, headers, _) = send(
        &server,
        Request::post("/login")
            .header(header::HOST, "localhost")
            .header(header::ORIGIN, "http://localhost")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .header("x-sveltekit-action", "true")
            .body(Body::from("name=Grace&password=hunter2"))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let cookie = headers[header::SET_COOKIE].to_str().unwrap().to_owned();
    assert!(cookie.starts_with("session="), "{cookie}");
    assert!(
        cookie.contains("HttpOnly") && cookie.contains("SameSite=Lax") && cookie.contains("Path=/"),
        "{cookie}"
    );
    assert!(
        !cookie.contains("Secure"),
        "plain HTTP on localhost drops Secure: {cookie}"
    );

    let session = cookie.split(';').next().unwrap();
    let (status, _, body) = send(
        &server,
        Request::get("/account/__data.json")
            .header(header::HOST, "localhost")
            .header(header::COOKIE, session)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("\"name\":\"Grace\""), "{body}");
}

#[tokio::test]
async fn universal_fetches_run_in_process_with_the_visitors_cookies() {
    let server = start(|app| app).await;
    let (_, headers, _) = send(
        &server,
        Request::post("/login")
            .header(header::HOST, "localhost")
            .header(header::ORIGIN, "http://localhost")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .header("x-sveltekit-action", "true")
            .body(Body::from("name=Linus&password=hunter2"))
            .unwrap(),
    )
    .await;
    let session = headers[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    let (_, _, body) = send(
        &server,
        Request::get("/universal")
            .header(header::HOST, "localhost")
            .header(header::COOKIE, &session)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert!(
        body.contains("data-testid=\"from-ssr\">true"),
        "handle_fetch tagged the request: {body}"
    );
    assert!(
        body.contains("data-testid=\"who\">Linus"),
        "the cookie reached /api/whoami: {body}"
    );

    let (_, _, anonymous) = send(&server, get("/universal")).await;
    assert!(
        anonymous.contains("data-testid=\"who\">nobody"),
        "{anonymous}"
    );
}

#[tokio::test]
async fn prerendered_pages_never_capture_the_first_visitors_session() {
    let server = start(|app| app).await;
    let (_, headers, _) = send(
        &server,
        Request::post("/login")
            .header(header::HOST, "localhost")
            .header(header::ORIGIN, "http://localhost")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .header("x-sveltekit-action", "true")
            .body(Body::from("name=Mallory&password=hunter2"))
            .unwrap(),
    )
    .await;
    let session = headers[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();

    let (status, _, first) = send(
        &server,
        Request::get("/about")
            .header(header::HOST, "localhost")
            .header(header::ACCEPT, "text/html")
            .header(header::COOKIE, &session)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        first.contains("Not signed in"),
        "the prerender pass must not see the cookie: {first}"
    );
    assert!(!first.contains("Mallory"));

    let (_, _, anonymous) = send(&server, get("/about")).await;
    assert_eq!(anonymous, first, "everyone gets the same cached page");

    let (_, _, signed_in_page) = send(
        &server,
        Request::get("/todos")
            .header(header::HOST, "localhost")
            .header(header::COOKIE, &session)
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert!(
        signed_in_page.contains("Signed in as Mallory"),
        "pages that are not prerendered still see the session"
    );
}

#[tokio::test]
async fn prerendered_data_requests_answer_every_client_with_all_loads() {
    let server = start(|app| app).await;
    let (status, _, partial_request) = send(
        &server,
        Request::get("/blog/one-binary/__data.json?x-sveltekit-invalidated=0001")
            .header(header::HOST, "localhost")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        !partial_request.contains("\"skip\""),
        "a prerendered data response holds every load: {partial_request}"
    );
    let (_, _, again) = send(
        &server,
        Request::get("/blog/one-binary/__data.json?x-sveltekit-invalidated=1111")
            .header(header::HOST, "localhost")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(again, partial_request);
}

fn script_hashes(html: &str) -> Vec<String> {
    use base64::Engine as _;
    use sha2::Digest;
    let mut out = Vec::new();
    for part in html.split("<script").skip(1) {
        let (tag, rest) = part.split_once('>').unwrap();
        let content = rest.split("</script>").next().unwrap();
        if !tag.contains(" src=") {
            out.push(format!(
                "'sha256-{}'",
                base64::engine::general_purpose::STANDARD.encode(sha2::Sha256::digest(content))
            ));
        }
    }
    out
}

#[tokio::test]
async fn hash_mode_allows_every_inline_script_including_streamed_ones() {
    let server = start(|app| {
        app.csp("script-src 'self' 'nonce'")
            .csp_mode(svelterust::CspMode::Hash)
    })
    .await;
    for path in ["/", "/stream", "/nowhere"] {
        let (_, headers, html) = send(&server, get(path)).await;
        let csp = headers[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
        assert!(!html.contains("nonce="), "{path}");
        let hashes = script_hashes(&html);
        assert!(!hashes.is_empty(), "{path} has inline scripts");
        for h in hashes {
            assert!(csp.contains(&h), "{path}: {h} missing from {csp}");
        }
    }
    let (_, _, stream) = send(&server, get("/stream")).await;
    assert!(
        stream.contains("Worth the wait."),
        "streamed values are inlined before the page is sent"
    );
}

#[tokio::test]
async fn prerendered_pages_use_hashes_even_in_nonce_mode() {
    let server = start(|app| app.csp("script-src 'self' 'nonce'")).await;
    let (_, first_headers, first) = send(&server, get("/about")).await;
    let (_, second_headers, second) = send(&server, get("/about")).await;
    assert_eq!(first, second);
    assert!(!first.contains("nonce="));
    let csp = first_headers[header::CONTENT_SECURITY_POLICY]
        .to_str()
        .unwrap();
    assert!(csp.contains("'sha256-"), "{csp}");
    assert_eq!(
        first_headers[header::CONTENT_SECURITY_POLICY],
        second_headers[header::CONTENT_SECURITY_POLICY]
    );
    for h in script_hashes(&first) {
        assert!(csp.contains(&h));
    }
}

#[test]
fn a_static_export_without_a_fallback_names_the_pages_it_cannot_serve() {
    let build = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("build-static");
    assert!(
        build.join("manifest.json").exists(),
        "run `npm run build:web` in examples/demo first"
    );
    let out = tempfile_dir();
    let result = std::process::Command::new(env!("CARGO_BIN_EXE_svelterust-demo"))
        .args(["export", out.to_str().unwrap()])
        .env("SVELTERUST_BUILD_DIR", &build)
        .env("RUST_LOG", "error")
        .output()
        .unwrap();
    assert!(!result.status.success());
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(
        stderr.contains("cannot be prerendered") && stderr.contains("/todos"),
        "{stderr}"
    );
    assert!(stderr.contains("--fallback"), "{stderr}");
}

fn tempfile_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("svelterust-export-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn generated_rust_module_matches_the_checked_in_file() {
    let root = std::env::temp_dir().join(format!("svelterust-demo-codegen-{}", std::process::id()));
    svelterust_demo::app(svelterust::assets::Directory(build_dir()))
        .codegen(&root)
        .unwrap();
    let generated = std::fs::read_to_string(root.join("src/lib/rust.server.ts")).unwrap();
    std::fs::remove_dir_all(&root).unwrap();
    let on_disk = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/lib/rust.server.ts"),
    )
    .unwrap();
    assert_eq!(
        generated, on_disk,
        "run `cargo run -- codegen` to refresh src/lib/rust.server.ts"
    );
}

#[tokio::test]
async fn a_typescript_remote_function_reaches_rust_and_answers_json() {
    let server = start(|app| app).await;
    let req = Request::get("/_app/remote/routes/remote-ts/notes/noteText?payload=%5B1%5D")
        .header(header::HOST, "localhost")
        .body(Body::empty())
        .unwrap();
    let (status, headers, body) = send(&server, req).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "application/json");
    assert_eq!(
        svelterust::serde_json::from_str::<svelterust::serde_json::Value>(&body).unwrap(),
        svelterust::serde_json::json!({ "type": "result", "result": ["Try remote functions in TypeScript"] })
    );
}

#[tokio::test]
async fn a_typescript_remote_form_without_javascript_renders_the_page_with_its_issues() {
    let server = start(|app| app).await;
    let req = Request::post("/remote-ts?__remote=routes%2Fremote-ts%2Fnotes%2FaddNote")
        .header(header::HOST, "localhost")
        .header(header::ORIGIN, "http://localhost")
        .header(header::ACCEPT, "text/html")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from("text=spam&n%3Apriority=2"))
        .unwrap();
    let (status, _, body) = send(&server, req).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body.contains("That looks like spam."), "{body}");
    assert!(body.contains(r#"value="spam""#), "{body}");
}

async fn read_events(body: Body, count: usize) -> Vec<serde_json::Value> {
    let mut body = body.into_data_stream();
    let mut text = String::new();
    let mut events = Vec::new();
    let read = async {
        while events.len() < count {
            let Some(chunk) = futures::StreamExt::next(&mut body).await else {
                break;
            };
            text.push_str(&String::from_utf8_lossy(&chunk.unwrap()));
            while let Some(end) = text.find("\n\n") {
                let block: String = text.drain(..end + 2).collect();
                if let Some(data) = block.strip_prefix("data: ") {
                    events.push(serde_json::from_str(data.trim_end()).unwrap());
                }
            }
        }
    };
    tokio::time::timeout(TEST_TIMEOUT, read)
        .await
        .expect("the events arrive");
    events
}

const TEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

fn live(path: &str) -> Request<Body> {
    Request::get(path)
        .header(header::HOST, "localhost")
        .header(header::ACCEPT, "text/event-stream")
        .body(Body::empty())
        .unwrap()
}

#[tokio::test]
async fn a_live_query_streams_each_value_as_an_event_and_then_ends() {
    let server = start(|app| app).await;
    let resp = server
        .router()
        .oneshot(live("/_app/remote/routes/live/feed/counter?payload=10"))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(
        resp.headers()[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/event-stream")
    );
    assert_eq!(resp.headers()[header::CACHE_CONTROL], "private, no-store");
    let events = read_events(resp.into_body(), usize::MAX).await;
    let results: Vec<_> = events
        .iter()
        .map(|e| {
            assert_eq!(e["type"], "result");
            e["result"].as_u64().unwrap()
        })
        .collect();
    assert_eq!(results, [10, 11, 12, 13, 14]);
}

#[tokio::test]
async fn a_live_query_skips_repeated_values_and_ends_with_its_error() {
    let server = start(|app| app).await;
    let resp = server
        .router()
        .oneshot(live("/_app/remote/routes/live/feed/failing"))
        .await
        .unwrap();
    let events = read_events(resp.into_body(), usize::MAX).await;
    assert_eq!(
        events,
        [
            serde_json::json!({ "type": "result", "result": 1 }),
            serde_json::json!({ "type": "error", "status": 418, "error": { "message": "Out of tea" } }),
        ]
    );
}

#[tokio::test]
async fn a_live_query_asked_for_json_answers_with_its_first_value_for_rendering() {
    let server = start(|app| app).await;
    let req = Request::get("/_app/remote/routes/live/feed/counter?payload=7")
        .header(header::HOST, "localhost")
        .header(header::ACCEPT, "application/json")
        .body(Body::empty())
        .unwrap();
    let (status, _, body) = send(&server, req).await;
    assert_eq!(status, StatusCode::OK);
    let body: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(body, serde_json::json!({ "type": "result", "result": 7 }));
}

#[tokio::test]
async fn a_page_renders_a_live_querys_first_value_on_the_server() {
    let server = start(|app| app).await;
    let (status, _, html) = send(&server, get("/live")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        html.contains(r#"<span data-testid="count">10</span>"#),
        "{html}"
    );
}

mod sockets {
    use std::net::SocketAddr;

    use futures::{SinkExt, StreamExt};
    use svelterust::axum::http::StatusCode;
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
    use tokio_tungstenite::tungstenite::{Error as WsError, Message};

    use super::{TEST_TIMEOUT, start};

    type Client = tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >;

    async fn listen() -> SocketAddr {
        let server = start(|app| app).await;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            svelterust::axum::serve(listener, server.router())
                .await
                .unwrap();
        });
        addr
    }

    fn url(addr: SocketAddr, path: &str) -> String {
        format!("ws://{addr}/_app/remote/routes/live/feed/{path}")
    }

    async fn connect(addr: SocketAddr, path: &str) -> Client {
        let mut req = url(addr, path).into_client_request().unwrap();
        req.headers_mut()
            .insert("origin", format!("http://{addr}").parse().unwrap());
        tokio_tungstenite::connect_async(req).await.unwrap().0
    }

    async fn next(client: &mut Client) -> Message {
        tokio::time::timeout(TEST_TIMEOUT, client.next())
            .await
            .expect("a message arrives")
            .expect("the socket is open")
            .unwrap()
    }

    fn json(message: Message) -> serde_json::Value {
        serde_json::from_str(message.to_text().unwrap()).unwrap()
    }

    #[tokio::test]
    async fn messages_go_both_ways_as_json_with_the_argument() {
        let addr = listen().await;
        let mut client = connect(addr, "echo?payload=%22%3E%20%22").await;
        client
            .send(Message::text(r#"{"text":"hello"}"#))
            .await
            .unwrap();
        assert_eq!(
            json(next(&mut client).await),
            serde_json::json!({ "text": "> HELLO" })
        );
        client.send(Message::text("not json")).await.unwrap();
        assert_eq!(
            json(next(&mut client).await),
            serde_json::json!({ "text": "not a shout" }),
            "a message that does not decode leaves the socket open"
        );
        client
            .send(Message::text(r#"{"text":"again"}"#))
            .await
            .unwrap();
        assert_eq!(
            json(next(&mut client).await),
            serde_json::json!({ "text": "> AGAIN" })
        );
    }

    #[tokio::test]
    async fn binary_messages_pass_through_unchanged() {
        let addr = listen().await;
        let mut client = connect(addr, "reverse").await;
        client.send(Message::binary(vec![1u8, 2, 3])).await.unwrap();
        assert_eq!(next(&mut client).await, Message::binary(vec![3u8, 2, 1]));
    }

    #[tokio::test]
    async fn a_function_that_returns_closes_the_socket_normally() {
        let addr = listen().await;
        let mut client = connect(addr, "countdown").await;
        for n in [3, 2, 1] {
            assert_eq!(json(next(&mut client).await), serde_json::json!(n));
        }
        let Message::Close(Some(frame)) = next(&mut client).await else {
            panic!("a close frame");
        };
        assert_eq!(frame.code, CloseCode::Normal);
    }

    #[tokio::test]
    async fn an_expected_error_closes_the_socket_with_its_status() {
        let addr = listen().await;
        let mut client = connect(addr, "members_only").await;
        let Message::Close(Some(frame)) = next(&mut client).await else {
            panic!("a close frame");
        };
        assert_eq!(u16::from(frame.code), 4403);
        assert_eq!(frame.reason.as_str(), "Members only");
    }

    #[tokio::test]
    async fn a_bad_argument_is_refused_before_the_upgrade() {
        let addr = listen().await;
        let mut req = format!("{}?payload=42", url(addr, "echo"))
            .into_client_request()
            .unwrap();
        req.headers_mut()
            .insert("origin", format!("http://{addr}").parse().unwrap());
        let err = tokio_tungstenite::connect_async(req).await.unwrap_err();
        let WsError::Http(resp) = err else {
            panic!("an HTTP error, got {err:?}");
        };
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn a_cross_site_handshake_is_refused() {
        let addr = listen().await;
        let mut req = url(addr, "countdown").into_client_request().unwrap();
        req.headers_mut()
            .insert("origin", "https://evil.example".parse().unwrap());
        let err = tokio_tungstenite::connect_async(req).await.unwrap_err();
        let WsError::Http(resp) = err else {
            panic!("an HTTP error, got {err:?}");
        };
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn a_room_relays_each_message_to_every_socket_in_it() {
        let addr = listen().await;
        let mut ann = connect(addr, "room?payload=%22ann%22").await;
        assert_eq!(
            json(next(&mut ann).await),
            serde_json::json!({ "from": "server", "text": "ann joined" })
        );
        let mut bob = connect(addr, "room?payload=%22bob%22").await;
        assert_eq!(
            json(next(&mut bob).await),
            serde_json::json!({ "from": "server", "text": "bob joined" })
        );
        assert_eq!(
            json(next(&mut ann).await),
            serde_json::json!({ "from": "server", "text": "bob joined" })
        );
        bob.send(Message::text(r#"{"text":"hi ann"}"#))
            .await
            .unwrap();
        let heard = serde_json::json!({ "from": "bob", "text": "hi ann" });
        assert_eq!(json(next(&mut ann).await), heard);
        assert_eq!(json(next(&mut bob).await), heard);
    }
}

async fn seen(server: &Server, arg: u32, host: &str, cookie: &str) -> String {
    let (status, _, body) = send(
        server,
        Request::get(format!(
            "/_app/remote/routes/remote/data/seen?payload={arg}"
        ))
        .header(header::HOST, host)
        .header(header::COOKIE, cookie)
        .body(Body::empty())
        .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

#[tokio::test]
async fn prerender_functions_never_see_the_visitor() {
    let server = start(|app| app).await;
    let body = seen(&server, 1, "evil.example", "session=secret").await;
    assert!(body.contains("http://sveltekit-prerender"), "{body}");
    assert!(body.contains("session= "), "{body}");
    assert!(!body.contains("evil.example") && !body.contains("secret"));
}

#[tokio::test]
async fn requests_do_not_add_arguments_to_the_prerender_cache() {
    let server = start(|app| app).await;
    let first = seen(&server, 2, "localhost", "").await;
    let second = seen(&server, 2, "localhost", "").await;
    assert_ne!(
        first, second,
        "an argument not prerendered is computed again"
    );
}

#[tokio::test]
async fn prerendered_pages_ignore_the_host_and_query() {
    let server = start(|app| app).await;
    let (status, _, first) = send(
        &server,
        Request::get("/about?ref=1")
            .header(header::HOST, "evil.example")
            .header(header::ACCEPT, "text/html")
            .header(header::ACCEPT_LANGUAGE, "fr")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!first.contains("evil.example"), "{first}");
    let (_, _, again) = send(&server, get("/about?ref=2")).await;
    assert_eq!(again, first, "one cached copy for every query string");
}

#[tokio::test]
async fn form_posts_without_an_origin_are_refused() {
    let server = start(|app| app).await;
    let (status, _, _) = send(
        &server,
        Request::post("/login")
            .header(header::HOST, "localhost")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from("name=Grace&password=hunter2"))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn oversized_remote_form_bodies_are_refused() {
    let server = start(|app| app).await;
    let oversized = format!("message={}", "a".repeat(3 * 1024 * 1024));
    let (status, _, _) = send(
        &server,
        Request::post("/_app/remote/routes/remote/data/preview")
            .header(header::HOST, "localhost")
            .header(header::ORIGIN, "http://localhost")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(oversized))
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
}
