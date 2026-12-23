//! An in-memory store in place of a database.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, TS)]
pub struct Todo {
    pub id: u32,
    pub text: String,
    pub done: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Post {
    pub slug: String,
    pub title: String,
    pub body: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct User {
    pub name: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Entry {
    pub name: String,
    pub message: String,
}

#[derive(Clone, Default)]
pub struct Db {
    likes: Arc<Mutex<std::collections::HashMap<String, u32>>>,
    guestbook: Arc<Mutex<Vec<Entry>>>,
    todos: Arc<Mutex<Vec<Todo>>>,
    next_id: Arc<AtomicU32>,
    sessions: Arc<Mutex<Vec<(String, User)>>>,
}

impl Db {
    pub fn seeded() -> Self {
        let db = Db::default();
        db.add_todo("Write a Svelte page");
        db.add_todo("Load its data from Rust");
        db
    }

    pub fn todos(&self) -> Vec<Todo> {
        self.todos.lock().unwrap().clone()
    }

    pub fn add_todo(&self, text: &str) -> Todo {
        let todo = Todo {
            id: self.next_id.fetch_add(1, Ordering::Relaxed) + 1,
            text: text.to_owned(),
            done: false,
        };
        self.todos.lock().unwrap().push(todo.clone());
        todo
    }

    pub fn toggle_todo(&self, id: u32) -> bool {
        let mut todos = self.todos.lock().unwrap();
        match todos.iter_mut().find(|t| t.id == id) {
            Some(t) => {
                t.done = !t.done;
                true
            }
            None => false,
        }
    }

    pub fn delete_todo(&self, id: u32) {
        self.todos.lock().unwrap().retain(|t| t.id != id);
    }

    pub fn likes(&self, key: &str) -> u32 {
        self.likes.lock().unwrap().get(key).copied().unwrap_or(0)
    }

    pub fn like(&self, key: &str) -> u32 {
        let mut likes = self.likes.lock().unwrap();
        let n = likes.entry(key.to_owned()).or_insert(0);
        *n += 1;
        *n
    }

    pub fn guestbook(&self) -> Vec<Entry> {
        self.guestbook.lock().unwrap().clone()
    }

    pub fn sign(&self, entry: Entry) {
        self.guestbook.lock().unwrap().push(entry);
    }

    pub fn posts(&self) -> Vec<Post> {
        vec![
            Post {
                slug: "hello-world".into(),
                title: "Hello, world".into(),
                body: "This post was loaded by a Rust function and rendered by Svelte inside the binary.".into(),
            },
            Post {
                slug: "one-binary".into(),
                title: "One binary".into(),
                body: "The JavaScript, CSS and server bundle are embedded into the executable at compile time.".into(),
            },
        ]
    }

    pub fn post(&self, slug: &str) -> Option<Post> {
        self.posts().into_iter().find(|p| p.slug == slug)
    }

    /// The token is unique but guessable, which is enough for a demo.
    pub fn create_session(&self, name: &str) -> String {
        let token = format!("s{}", self.next_id.fetch_add(1, Ordering::Relaxed) + 1000);
        self.sessions.lock().unwrap().push((
            token.clone(),
            User {
                name: name.to_owned(),
            },
        ));
        token
    }

    pub fn session(&self, token: &str) -> Option<User> {
        self.sessions
            .lock()
            .unwrap()
            .iter()
            .find(|(t, _)| t == token)
            .map(|(_, u)| u.clone())
    }

    pub fn end_session(&self, token: &str) {
        self.sessions.lock().unwrap().retain(|(t, _)| t != token);
    }
}
