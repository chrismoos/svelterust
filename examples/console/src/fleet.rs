//! A simulated device fleet.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use svelterust::tokio::{self, sync::broadcast};
use ts_rs::TS;

const EVENT_INTERVAL: Duration = Duration::from_millis(700);

const PONG_DELAY: Duration = Duration::from_millis(600);

const BACKLOG: usize = 20;

/// A slower console skips ahead.
const CHANNEL_CAPACITY: usize = 256;

/// Numbered from 1.
const GATEWAYS: u32 = 8;

const BASE_ONLINE: i64 = 240;

const ONLINE_SPREAD: i64 = 40;

const BUSY_LOAD: u8 = 100;

const IDLE_LOAD_SPAN: u64 = 35;

const DEVICE_DIGITS: usize = 4;

const DEVICE_PREFIX: &str = "dev-";

const MAX_NOTE: usize = 280;

const KINDS: &[&str] = &[
    "Check-in",
    "Reading",
    "Reading",
    "Ping",
    "Pong",
    "Update Start",
    "Update Done",
    "Alert",
    "Reboot",
    "Offline",
];

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct DeviceEvent {
    pub seq: u64,
    pub at_ms: u64,
    pub kind: String,
    pub device: String,
    pub gateway: Option<u32>,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct GatewayLoad {
    pub gateway: u32,
    pub load: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct FleetStats {
    pub uptime_s: u64,
    pub online: u32,
    pub updating: u32,
    pub events: u64,
    pub consoles: u32,
    pub gateways: Vec<GatewayLoad>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(tag = "type")]
pub enum Command {
    Ping { device: String },
    Note { text: String },
    Pause,
    Resume,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(tag = "type")]
pub enum Update {
    Welcome {
        operator: String,
        backlog: Vec<DeviceEvent>,
    },
    Event {
        event: DeviceEvent,
    },
    Note {
        from: String,
        text: String,
        at_ms: u64,
    },
    /// One entry per open console.
    Operators {
        names: Vec<String>,
    },
    Pinged {
        by: String,
        device: String,
    },
    Feed {
        paused: bool,
    },
    Rejected {
        reason: String,
    },
}

#[derive(Clone)]
pub struct Fleet {
    inner: Arc<Inner>,
}

struct Inner {
    started: Instant,
    seq: AtomicU64,
    next_console: AtomicU64,
    updates: broadcast::Sender<Update>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    recent: Vec<DeviceEvent>,
    updating: BTreeMap<u32, String>,
    online: i64,
    consoles: BTreeMap<u64, String>,
}

/// Dropping it removes the console from the operator list.
pub struct Console {
    fleet: Fleet,
    id: u64,
    pub operator: String,
}

impl Drop for Console {
    fn drop(&mut self) {
        self.fleet
            .inner
            .state
            .lock()
            .unwrap()
            .consoles
            .remove(&self.id);
        self.fleet.announce_operators();
    }
}

impl Fleet {
    pub fn start() -> Self {
        let fleet = Self {
            inner: Arc::new(Inner {
                started: Instant::now(),
                seq: AtomicU64::new(0),
                next_console: AtomicU64::new(0),
                updates: broadcast::channel(CHANNEL_CAPACITY).0,
                state: Mutex::new(State {
                    online: BASE_ONLINE,
                    ..Default::default()
                }),
            }),
        };
        let sim = fleet.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(EVENT_INTERVAL);
            loop {
                tick.tick().await;
                let seq = sim.next_seq();
                let event = random_event(seq, &mut sim.inner.state.lock().unwrap());
                sim.publish(event);
            }
        });
        fleet
    }

    pub fn join(&self, operator: &str) -> (Console, broadcast::Receiver<Update>, Update) {
        let updates = self.inner.updates.subscribe();
        let id = self.inner.next_console.fetch_add(1, Ordering::Relaxed);
        let backlog = {
            let mut state = self.inner.state.lock().unwrap();
            state.consoles.insert(id, operator.to_owned());
            state.recent.clone()
        };
        self.announce_operators();
        let welcome = Update::Welcome {
            operator: operator.to_owned(),
            backlog,
        };
        let console = Console {
            fleet: self.clone(),
            id,
            operator: operator.to_owned(),
        };
        (console, updates, welcome)
    }

    pub fn stats(&self) -> FleetStats {
        let state = self.inner.state.lock().unwrap();
        let tick = self.inner.seq.load(Ordering::Relaxed);
        let gateways = (1..=GATEWAYS)
            .map(|gateway| {
                let load = if state.updating.contains_key(&gateway) {
                    BUSY_LOAD
                } else {
                    (mix(tick.wrapping_mul(31).wrapping_add(u64::from(gateway))) % IDLE_LOAD_SPAN)
                        as u8
                };
                GatewayLoad { gateway, load }
            })
            .collect();
        FleetStats {
            uptime_s: self.inner.started.elapsed().as_secs(),
            online: state.online as u32,
            updating: state.updating.len() as u32,
            events: tick,
            consoles: state.consoles.len() as u32,
            gateways,
        }
    }

    pub fn ping(&self, by: &str, device: &str) -> Result<(), String> {
        let device = normalize_device(device)?;
        let _ = self.inner.updates.send(Update::Pinged {
            by: by.to_owned(),
            device: device.clone(),
        });
        let seq = self.next_seq();
        self.publish(event(seq, "Ping", &device, None, format!("by {by}")));
        let fleet = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(PONG_DELAY).await;
            let seq = fleet.next_seq();
            fleet.publish(event(seq, "Pong", &device, None, "device answered".into()));
        });
        Ok(())
    }

    pub fn note(&self, from: &str, text: &str) -> Result<(), String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("Write something first".into());
        }
        if text.chars().count() > MAX_NOTE {
            return Err(format!("Keep notes under {MAX_NOTE} characters"));
        }
        let _ = self.inner.updates.send(Update::Note {
            from: from.to_owned(),
            text: text.to_owned(),
            at_ms: now_ms(),
        });
        Ok(())
    }

    fn next_seq(&self) -> u64 {
        self.inner.seq.fetch_add(1, Ordering::Relaxed) + 1
    }

    fn publish(&self, event: DeviceEvent) {
        {
            let mut state = self.inner.state.lock().unwrap();
            state.recent.push(event.clone());
            let excess = state.recent.len().saturating_sub(BACKLOG);
            state.recent.drain(..excess);
        }
        let _ = self.inner.updates.send(Update::Event { event });
    }

    fn announce_operators(&self) {
        let names = self
            .inner
            .state
            .lock()
            .unwrap()
            .consoles
            .values()
            .cloned()
            .collect();
        let _ = self.inner.updates.send(Update::Operators { names });
    }
}

/// Accepts the ID with or without the `dev-` prefix, in either case.
pub fn normalize_device(device: &str) -> Result<String, String> {
    let lower = device.trim().to_ascii_lowercase();
    let digits = lower.strip_prefix(DEVICE_PREFIX).unwrap_or(&lower);
    if digits.len() == DEVICE_DIGITS && digits.chars().all(|c| c.is_ascii_hexdigit()) {
        Ok(format!("{DEVICE_PREFIX}{digits}"))
    } else {
        Err(format!(
            "A device ID is {DEVICE_DIGITS} hex digits, like {DEVICE_PREFIX}1a2b, not {device:?}"
        ))
    }
}

fn random_event(seq: u64, state: &mut State) -> DeviceEvent {
    let h = mix(seq);
    let kind = KINDS[(h % KINDS.len() as u64) as usize];
    let device = format!("{DEVICE_PREFIX}{:04x}", (h >> 40) & 0xFFFF);
    let gateway = 1 + ((h >> 16) % u64::from(GATEWAYS)) as u32;
    let drift = ((h >> 24) % 3) as i64 - 1;
    state.online =
        (state.online + drift).clamp(BASE_ONLINE - ONLINE_SPREAD, BASE_ONLINE + ONLINE_SPREAD);
    match kind {
        "Update Start" => {
            state.updating.insert(gateway, device.clone());
            event(
                seq,
                kind,
                &device,
                Some(gateway),
                format!("firmware 2.{}", (h >> 4) % 10),
            )
        }
        "Update Done" => match state.updating.pop_first() {
            Some((gateway, device)) => {
                event(seq, kind, &device, Some(gateway), "gateway free".into())
            }
            None => event(seq, "Check-in", &device, Some(gateway), String::new()),
        },
        "Reading" => event(
            seq,
            kind,
            &device,
            Some(gateway),
            format!("{}.{} °C", 18 + (h >> 4) % 20, (h >> 12) % 10),
        ),
        "Alert" => event(seq, kind, &device, Some(gateway), "battery low".into()),
        _ => event(seq, kind, &device, Some(gateway), String::new()),
    }
}

fn event(seq: u64, kind: &str, device: &str, gateway: Option<u32>, detail: String) -> DeviceEvent {
    DeviceEvent {
        seq,
        at_ms: now_ms(),
        kind: kind.to_owned(),
        device: device.to_owned(),
        gateway,
        detail,
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Pseudo-random bits, so the simulation does not need an RNG.
fn mix(n: u64) -> u64 {
    let mut x = n.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x ^= x >> 29;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^ (x >> 32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_id_is_four_hex_digits_with_an_optional_prefix() {
        assert_eq!(normalize_device("1A2B").unwrap(), "dev-1a2b");
        assert_eq!(normalize_device(" DEV-beef ").unwrap(), "dev-beef");
        assert!(normalize_device("dev-1a2").is_err());
        assert!(normalize_device("dev-1a2g").is_err());
    }

    #[tokio::test]
    async fn consoles_are_listed_while_open_and_hear_each_others_notes() {
        let fleet = Fleet::start();
        let (ann, mut ann_updates, _) = fleet.join("ann");
        let (bob, _bob_updates, _) = fleet.join("bob");
        assert_eq!(fleet.stats().consoles, 2);
        fleet.note(&bob.operator, "hello").unwrap();
        let heard = loop {
            if let Update::Note { from, text, .. } = ann_updates.recv().await.unwrap() {
                break (from, text);
            }
        };
        assert_eq!(heard, ("bob".to_owned(), "hello".to_owned()));
        drop(bob);
        assert_eq!(fleet.stats().consoles, 1);
        drop(ann);
        assert!(fleet.note("x", "  ").is_err());
    }

    #[tokio::test]
    async fn a_ping_is_announced_and_the_device_answers() {
        let fleet = Fleet::start();
        let (_ann, mut updates, _) = fleet.join("ann");
        fleet.ping("ann", "BEEF").unwrap();
        let mut announced = false;
        loop {
            match updates.recv().await.unwrap() {
                Update::Pinged { by, device } => {
                    assert_eq!((by.as_str(), device.as_str()), ("ann", "dev-beef"));
                    announced = true;
                }
                Update::Event { event } if event.kind == "Pong" => {
                    assert_eq!(event.device, "dev-beef");
                    break;
                }
                _ => {}
            }
        }
        assert!(announced);
        assert!(fleet.ping("ann", "nope").is_err());
    }
}
