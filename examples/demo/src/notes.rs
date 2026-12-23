use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use svelterust::{App, error};
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, TS)]
pub struct Note {
    pub id: u32,
    pub text: String,
    pub priority: u8,
    pub pinned: bool,
    pub tags: Vec<String>,
    pub done: bool,
}

#[derive(Debug, Deserialize, TS)]
pub struct NewNote {
    pub text: String,
    pub priority: u8,
    pub pinned: bool,
    pub tags: Vec<String>,
}

#[derive(Default)]
struct Notes {
    items: Vec<Note>,
    next_id: u32,
}

impl Notes {
    fn add(&mut self, new: NewNote) -> Note {
        self.next_id += 1;
        let note = Note {
            id: self.next_id,
            text: new.text,
            priority: new.priority,
            pinned: new.pinned,
            tags: new.tags,
            done: false,
        };
        self.items.push(note.clone());
        note
    }
}

pub fn register(app: App) -> App {
    let mut seeded = Notes::default();
    seeded.add(NewNote {
        text: "Try remote functions in TypeScript".into(),
        priority: 1,
        pinned: true,
        tags: vec![],
    });
    let notes = Arc::new(Mutex::new(seeded));
    let (list, add, toggle) = (notes.clone(), notes.clone(), notes);
    app.function("notes", move |_: ()| {
        let items = list.lock().unwrap().items.clone();
        async move { Ok(items) }
    })
    .function("add_note", move |new: NewNote| {
        let note = add.lock().unwrap().add(new);
        async move { Ok(note) }
    })
    .function("toggle_note", move |id: u32| {
        let found = toggle
            .lock()
            .unwrap()
            .items
            .iter_mut()
            .find(|n| n.id == id)
            .map(|note| {
                note.done = !note.done;
                note.clone()
            });
        async move { found.ok_or_else(|| error(404, format!("no note {id}"))) }
    })
}
