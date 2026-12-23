use serde::{Deserialize, Serialize};
use svelterust::tokio::sync::broadcast;
use ts_rs::TS;

/// A slower socket skips ahead.
const BACKLOG: usize = 64;

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct Said {
    pub text: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct Heard {
    pub from: String,
    pub text: String,
}

#[derive(Clone)]
pub struct Hub {
    tx: broadcast::Sender<Heard>,
}

impl Hub {
    pub fn new() -> Self {
        Self {
            tx: broadcast::channel(BACKLOG).0,
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Heard> {
        self.tx.subscribe()
    }

    pub fn say(&self, from: &str, text: String) {
        let _ = self.tx.send(Heard {
            from: from.to_owned(),
            text,
        });
    }
}

impl Default for Hub {
    fn default() -> Self {
        Self::new()
    }
}
