use std::collections::BTreeMap;
use std::sync::Arc;

use crate::context::RequestContext;
use crate::cookies::Cookies;

tokio::task_local! {
    pub(crate) static CURRENT: Arc<RequestContext>;
}

/// The request being handled: its URL, route, parameters and cookies.
#[derive(Clone)]
pub struct RequestEvent {
    ctx: Arc<RequestContext>,
}

impl RequestEvent {
    /// The full URL, origin included.
    pub fn url(&self) -> &url::Url {
        &self.ctx.url
    }

    /// The matched route id, such as `/blog/[slug]`, once routing has run.
    pub fn route_id(&self) -> Option<String> {
        self.ctx.route_id()
    }

    /// The route parameters, once routing has run.
    pub fn params(&self) -> BTreeMap<String, String> {
        self.ctx.params()
    }

    /// The request's cookies, readable and writable.
    pub fn cookies(&self) -> Cookies {
        Cookies {
            ctx: self.ctx.clone(),
        }
    }

    /// Reads a file of the build by its URL, such as `/robots.txt` or the URL of an imported
    /// asset, like SvelteKit's `read`.
    pub fn read(&self, url: &str) -> Option<bytes::Bytes> {
        let mut path = url.split(['?', '#']).next().unwrap_or("");
        while let Some(rest) = path.strip_prefix("./").or_else(|| path.strip_prefix("../")) {
            path = rest;
        }
        let path = path.trim_start_matches('/');
        let base = self.ctx.base.trim_start_matches('/');
        let path = if base.is_empty() {
            path
        } else {
            path.strip_prefix(base)
                .map(|p| p.trim_start_matches('/'))
                .unwrap_or(path)
        };
        if path.split('/').any(|s| s == "..") {
            return None;
        }
        self.ctx
            .assets
            .get(&format!("client/{path}"))
            .map(|a| bytes::Bytes::from(a.data.into_owned()))
    }
}

/// [`RequestEvent::read`] for the current request.
pub fn read(url: &str) -> Option<bytes::Bytes> {
    request_event()?.read(url)
}

/// The request being handled, or `None` outside a request. Works in any function that a load,
/// action, endpoint, remote function or hook calls.
pub fn request_event() -> Option<RequestEvent> {
    CURRENT
        .try_with(|ctx| RequestEvent { ctx: ctx.clone() })
        .ok()
}
