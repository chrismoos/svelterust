//! These tests use a hand-written server bundle that follows the adapter's protocol.
#![cfg(any(feature = "v8", feature = "quickjs"))]

use std::path::Path;

use http_body_util::BodyExt;
use svelterust::KitApp;
use svelterust::assets::Directory;
use svelterust::axum::Router;
use svelterust::axum::body::Body;
use svelterust::axum::http::{Request, StatusCode, header};
use tower::ServiceExt;

const ASYNC_HOOKS: &str = include_str!("../../../packages/svelterust/src/kit/async-hooks.js");

const ENTRY: &str = r#"
import { AsyncLocalStorage } from './async-hooks.js';
import { url as nested_url } from './lib/meta.js';

const host = globalThis.__svelterust_host;
const als = new AsyncLocalStorage();
const encoder = new TextEncoder();
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

let env = {};
export async function init(e) { env = e; return null; }

function reply(id, status, text) {
	queueMicrotask(() => {
		host.body_chunk(id, encoder.encode(text));
		host.body_end(id, null);
	});
	return { status, headers: [['content-type', 'text/plain']], stream: true };
}

export async function respond(req) {
	const url = new URL(req.url);
	const id = req.request_id;
	switch (url.pathname) {
		case '/als': {
			const name = url.searchParams.get('name');
			const delay = Number(url.searchParams.get('delay'));
			const seen = await als.run(name, async () => {
				await sleep(delay);
				const after_timer = als.getStore();
				await Promise.resolve();
				const after_await = als.getStore();
				await { then: (resolve) => resolve() };
				return [after_timer, after_await, als.getStore()].join(',');
			});
			return reply(id, 200, `${seen},${als.getStore() ?? 'none'}`);
		}
		case '/meta':
			return reply(id, 200, `${import.meta.url} ${nested_url}`);
		case '/echo': {
			const body = req.has_body ? host.take_request_body(id) : new Uint8Array();
			return reply(id, 200, `${req.method} ${new TextDecoder().decode(body)}`);
		}
		case '/loopback': {
			const request = JSON.stringify({ url: 'http://localhost/static.txt', method: 'GET', headers: [] });
			const replies = [
				await host.loopback(request),
				await host.loopback(request, undefined),
				await host.loopback(request, null)
			];
			const texts = replies.map((r) => `${JSON.parse(r.meta).status} ${new TextDecoder().decode(r.body)}`);
			return reply(id, 200, texts.join(' | '));
		}
		case '/rust': {
			const result = JSON.parse(await host.rust_call(id, 'add', JSON.stringify([2, 3])));
			const missing = JSON.parse(await host.rust_call(id, 'nope', 'null'));
			return reply(id, 200, `${result.value} ${missing.error}`);
		}
		case '/stream':
			(async () => {
				for (const part of ['one ', 'two ', 'three']) {
					await sleep(5);
					host.body_chunk(id, encoder.encode(part));
				}
				host.body_end(id, null);
			})();
			return { status: 200, headers: [['content-type', 'text/plain']], stream: true };
		case '/append': {
			const file = url.searchParams.get('file');
			host.append_file(file, encoder.encode('a'));
			host.append_file(file, encoder.encode('b'));
			return reply(id, 200, 'appended');
		}
		case '/env':
			return reply(id, 200, env.SVELTERUST_KIT_TEST ?? 'unset');
		default:
			return { status: 404, headers: [], stream: false };
	}
}
"#;

fn write(dir: &Path, rel: &str, content: &str) {
    let path = dir.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

fn build_dir() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        "kit.json",
        r#"{
            "entry": "server/entry.js",
            "base": "",
            "app_path": "_app",
            "pages": { "/about": "about.html", "/docs/": "docs/index.html" },
            "assets": {},
            "redirects": { "/old": { "status": 301, "location": "/about" } }
        }"#,
    );
    write(root, "server/entry.js", ENTRY);
    write(root, "server/async-hooks.js", ASYNC_HOOKS);
    write(
        root,
        "server/lib/meta.js",
        "export const url = import.meta.url;",
    );
    write(root, "client/static.txt", "static file");
    write(root, "client/_app/immutable/app.js", "export {};");
    write(root, "prerendered/about.html", "<h1>about</h1>");
    write(root, "prerendered/docs/index.html", "<h1>docs</h1>");
    write(root, "prerendered/api/data", "prerendered endpoint");
    dir
}

async fn router(dir: &Path) -> Router {
    KitApp::new(Directory(dir.to_path_buf()))
        .function("add", |(a, b): (i64, i64)| async move { Ok(a + b) })
        .start()
        .await
        .unwrap()
        .router()
}

async fn get(router: &Router, path: &str) -> (StatusCode, Option<String>, String) {
    let req = Request::get(path)
        .header(header::HOST, "localhost")
        .body(Body::empty())
        .unwrap();
    let resp = router.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let location = resp
        .headers()
        .get(header::LOCATION)
        .map(|v| v.to_str().unwrap().to_owned());
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        location,
        String::from_utf8_lossy(&body).into_owned(),
    )
}

#[tokio::test]
async fn async_local_storage_follows_each_request_across_awaits() {
    let dir = build_dir();
    let router = router(dir.path()).await;
    let (slow, fast) = tokio::join!(
        get(&router, "/als?name=slow&delay=40"),
        get(&router, "/als?name=fast&delay=5")
    );
    assert_eq!(slow.2, "slow,slow,slow,none");
    assert_eq!(fast.2, "fast,fast,fast,none");
}

#[tokio::test]
async fn modules_load_from_the_build_with_their_own_urls() {
    let dir = build_dir();
    let router = router(dir.path()).await;
    let (_, _, body) = get(&router, "/meta").await;
    assert_eq!(
        body,
        "file:///svelterust/server/entry.js file:///svelterust/server/lib/meta.js"
    );
}

#[tokio::test]
async fn static_and_prerendered_files_are_served_before_sveltekit() {
    let dir = build_dir();
    let router = router(dir.path()).await;
    assert_eq!(get(&router, "/static.txt").await.2, "static file");
    assert_eq!(get(&router, "/about").await.2, "<h1>about</h1>");
    assert_eq!(get(&router, "/docs/").await.2, "<h1>docs</h1>");
    assert_eq!(get(&router, "/api/data").await.2, "prerendered endpoint");
    assert_eq!(
        get(&router, "/old").await,
        (
            StatusCode::MOVED_PERMANENTLY,
            Some("/about".into()),
            String::new()
        )
    );
}

#[tokio::test]
async fn a_prerendered_page_requested_with_the_other_trailing_slash_redirects() {
    let dir = build_dir();
    let router = router(dir.path()).await;
    let (status, location, _) = get(&router, "/about/?x=1").await;
    assert_eq!(
        (status, location.as_deref()),
        (StatusCode::PERMANENT_REDIRECT, Some("/about?x=1"))
    );
    let (status, location, _) = get(&router, "/docs").await;
    assert_eq!(
        (status, location.as_deref()),
        (StatusCode::PERMANENT_REDIRECT, Some("/docs/"))
    );
}

#[tokio::test]
async fn immutable_assets_are_cached_forever() {
    let dir = build_dir();
    let router = router(dir.path()).await;
    let req = Request::get("/_app/immutable/app.js")
        .body(Body::empty())
        .unwrap();
    let resp = router.oneshot(req).await.unwrap();
    assert_eq!(
        resp.headers()[header::CACHE_CONTROL],
        "public, max-age=31536000, immutable"
    );
}

#[tokio::test]
async fn request_bodies_reach_the_server_and_responses_stream_back() {
    let dir = build_dir();
    let router = router(dir.path()).await;
    let req = Request::post("/echo")
        .header(header::HOST, "localhost")
        .body(Body::from("payload"))
        .unwrap();
    let resp = router.clone().oneshot(req).await.unwrap();
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(&body[..], b"POST payload");
    assert_eq!(get(&router, "/stream").await.2, "one two three");
}

#[tokio::test]
async fn loopback_requests_go_through_the_router() {
    let dir = build_dir();
    let router = router(dir.path()).await;
    assert_eq!(
        get(&router, "/loopback").await.2,
        "200 static file | 200 static file | 200 static file"
    );
}

#[tokio::test]
async fn rust_functions_answer_calls_and_unknown_names_fail() {
    let dir = build_dir();
    let router = router(dir.path()).await;
    assert_eq!(
        get(&router, "/rust").await.2,
        "5 no Rust function named nope"
    );
}

#[tokio::test]
async fn append_file_appends() {
    let dir = build_dir();
    let router = router(dir.path()).await;
    let file = dir.path().join("log.txt");
    let path = format!("/append?file={}", file.display());
    get(&router, &path).await;
    get(&router, &path).await;
    assert_eq!(std::fs::read_to_string(file).unwrap(), "abab");
}

#[tokio::test]
async fn the_functions_router_answers_the_dev_bridge() {
    let app = KitApp::new(Directory("missing".into()))
        .function("add", |(a, b): (i64, i64)| async move { Ok(a + b) });
    let router = app.functions_router();
    let req = Request::post("/__svelterust/call/add")
        .body(Body::from("[4,5]"))
        .unwrap();
    let resp = router.clone().oneshot(req).await.unwrap();
    let body = resp.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(&body[..], br#"{"value":9}"#);

    let req = Request::post("/__svelterust/call/add")
        .body(Body::from("\"not a pair\""))
        .unwrap();
    let resp = router.oneshot(req).await.unwrap();
    let body: serde_json::Value =
        serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .starts_with("invalid arguments")
    );
}

#[test]
fn types_describe_each_function() {
    let app = KitApp::new(Directory("missing".into()))
        .function("add", |(a, b): (i64, i64)| async move { Ok(a + b) })
        .function(
            "greet",
            |name: String| async move { Ok(format!("hi {name}")) },
        );
    let types = app.types();
    assert!(
        types.contains("\"add\": { args: [number, number]; result: number };"),
        "{types}"
    );
    assert!(
        types.contains("\"greet\": { args: string; result: string };"),
        "{types}"
    );
    assert!(types.contains("interface Platform"), "{types}");
}

#[test]
fn types_export_a_typed_function_per_rust_function() {
    let app = KitApp::new(Directory("missing".into()))
        .function("add", |(a, b): (i64, i64)| async move { Ok(a + b) })
        .function("now", |_: ()| async move { Ok(0_u64) });
    let types = app.types();
    assert!(
        types.contains("import { getRequestEvent } from '$app/server';"),
        "{types}"
    );
    assert!(
        types.contains("\"add\": (args: [number, number]) => call(\"add\", args),"),
        "{types}"
    );
    assert!(
        types.contains("\"now\": () => call(\"now\", null),"),
        "{types}"
    );
}

#[tokio::test]
async fn a_missing_build_fails_to_start_with_a_hint() {
    let dir = tempfile::tempdir().unwrap();
    let err = KitApp::new(Directory(dir.path().to_path_buf()))
        .start()
        .await
        .err()
        .unwrap();
    assert!(err.to_string().contains("svelterust/adapter"), "{err}");
}

#[tokio::test]
async fn shutdown_stops_the_engines() {
    let dir = build_dir();
    let server = KitApp::new(Directory(dir.path().to_path_buf()))
        .start()
        .await
        .unwrap();
    assert_eq!(get(&server.router(), "/static.txt").await.2, "static file");
    server.shutdown().await;
    assert_eq!(
        get(&server.router(), "/missing").await.0,
        StatusCode::INTERNAL_SERVER_ERROR
    );
}
