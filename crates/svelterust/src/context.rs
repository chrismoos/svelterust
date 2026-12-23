use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use futures::future::{BoxFuture, Shared};
use http::HeaderMap;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::cookies::CookieJar;

pub(crate) struct RequestContext {
    pub(crate) id: u64,
    pub(crate) url: url::Url,
    pub(crate) route_id: Mutex<Option<String>>,
    pub(crate) params: Mutex<BTreeMap<String, String>>,
    pub(crate) cookies: CookieJar,
    pub(crate) headers: Mutex<HeaderMap>,
    pub(crate) assets: Arc<dyn crate::assets::Assets>,
    pub(crate) base: String,
    pub(crate) fetch_depth: u32,
}

impl RequestContext {
    pub(crate) fn route_id(&self) -> Option<String> {
        self.route_id.lock().unwrap().clone()
    }

    pub(crate) fn params(&self) -> BTreeMap<String, String> {
        self.params.lock().unwrap().clone()
    }
}

/// What a server load read, so the client knows when it has to run again.
#[derive(Debug, Default, Clone, Serialize, PartialEq)]
pub struct Uses {
    pub dependencies: BTreeSet<String>,
    pub params: BTreeSet<String>,
    pub parent: bool,
    pub route: bool,
    pub url: bool,
    pub search_params: BTreeSet<String>,
}

pub(crate) type SharedError = Arc<Mutex<crate::Error>>;

/// Kept as JSON, and parsed only when a child load reads its parent's data.
pub(crate) struct NodeData {
    json: Box<serde_json::value::RawValue>,
    map: std::sync::OnceLock<Map<String, Value>>,
}

impl NodeData {
    pub(crate) fn new(json: Box<serde_json::value::RawValue>) -> Self {
        Self {
            json,
            map: std::sync::OnceLock::new(),
        }
    }

    pub(crate) fn json(&self) -> &serde_json::value::RawValue {
        &self.json
    }

    pub(crate) fn map(&self) -> &Map<String, Value> {
        self.map
            .get_or_init(|| serde_json::from_str(self.json.get()).unwrap_or_default())
    }
}

pub(crate) type ParentFuture = Shared<BoxFuture<'static, Result<Map<String, Value>, SharedError>>>;

#[derive(Clone)]
pub(crate) struct NodeContext {
    pub(crate) uses: Arc<Mutex<Uses>>,
    pub(crate) parent: Option<ParentFuture>,
}

impl NodeContext {
    pub(crate) fn track(&self, f: impl FnOnce(&mut Uses)) {
        f(&mut self.uses.lock().unwrap());
    }
}
