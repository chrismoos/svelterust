//! A SvelteKit app that runs inside this binary and calls Rust.

use std::sync::{Arc, Mutex};

use serde::Serialize;
use svelterust::axum::extract::ws::{Message, WebSocketUpgrade};
use svelterust::axum::response::Response;
use svelterust::axum::{Router, routing::get};
use svelterust::{KitApp, assets, error};
use ts_rs::TS;

#[derive(Clone, Serialize, TS)]
struct Todo {
    id: u32,
    text: String,
    done: bool,
}

#[derive(Default)]
struct Todos {
    items: Vec<Todo>,
    next_id: u32,
}

pub fn app() -> KitApp {
    let todos = Arc::new(Mutex::new(Todos::default()));
    let (list, add, toggle) = (todos.clone(), todos.clone(), todos);
    KitApp::new(assets!())
        .function("greet", |name: String| async move {
            Ok(format!("Hello, {name}, from Rust"))
        })
        .function("list_todos", move |_: ()| {
            let items = list.lock().unwrap().items.clone();
            async move { Ok(items) }
        })
        .function("add_todo", move |text: String| {
            let mut todos = add.lock().unwrap();
            todos.next_id += 1;
            let todo = Todo {
                id: todos.next_id,
                text,
                done: false,
            };
            todos.items.push(todo.clone());
            async move { Ok(todo) }
        })
        .function("toggle_todo", move |id: u32| {
            let mut todos = toggle.lock().unwrap();
            let found = todos.items.iter_mut().find(|t| t.id == id).map(|todo| {
                todo.done = !todo.done;
                todo.clone()
            });
            async move { found.ok_or_else(|| error(404, format!("no todo {id}"))) }
        })
        .routes(
            Router::new()
                .route("/rust/health", get(|| async { "ok" }))
                .route("/rust/echo", get(echo)),
        )
}

/// A plain axum WebSocket route next to SvelteKit.
async fn echo(ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(|mut socket| async move {
        while let Some(Ok(message)) = socket.recv().await {
            if let Message::Text(text) = message {
                let reply = Message::Text(text.as_str().to_uppercase().into());
                if socket.send(reply).await.is_err() {
                    return;
                }
            }
        }
    })
}
