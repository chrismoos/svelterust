use std::future::Future;
use std::sync::Arc;

use axum::extract::Request;
use axum::response::Response;
use futures::future::BoxFuture;

use crate::bindings::Resolve;

type Handler = Arc<dyn Fn(Request, Resolve) -> BoxFuture<'static, Response> + Send + Sync>;

/// Several `handle` hooks run in order, each wrapping the ones after it.
///
/// ```ignore
/// pub async fn handle(request: Request, resolve: Resolve) -> Response {
///     Sequence::new().then(authenticate).then(log).run(request, resolve).await
/// }
/// ```
#[derive(Clone, Default)]
pub struct Sequence {
    handlers: Vec<Handler>,
}

impl Sequence {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a hook that runs inside the ones already added.
    pub fn then<F, Fut>(mut self, f: F) -> Self
    where
        F: Fn(Request, Resolve) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Response> + Send + 'static,
    {
        self.handlers
            .push(Arc::new(move |req, resolve| Box::pin(f(req, resolve))));
        self
    }

    /// Runs the hooks, with `resolve` innermost.
    pub async fn run(&self, request: Request, resolve: Resolve) -> Response {
        let chained = self.handlers.iter().rev().fold(resolve, |next, handler| {
            let handler = handler.clone();
            Resolve {
                inner: Arc::new(move |req| handler(req, next.clone())),
            }
        });
        chained.run(request).await
    }
}

/// [`Sequence`] built from a list, like SvelteKit's `sequence(a, b, c)`.
pub fn sequence(handlers: impl IntoIterator<Item = Sequence>) -> Sequence {
    Sequence {
        handlers: handlers.into_iter().flat_map(|s| s.handlers).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[tokio::test]
    async fn hooks_wrap_each_other_in_order() {
        let log = Arc::new(Mutex::new(Vec::<String>::new()));
        let (a, b) = (log.clone(), log.clone());
        let seq = Sequence::new()
            .then(move |req, resolve: Resolve| {
                let log = a.clone();
                async move {
                    log.lock().unwrap().push("a in".into());
                    let r = resolve.run(req).await;
                    log.lock().unwrap().push("a out".into());
                    r
                }
            })
            .then(move |req, resolve: Resolve| {
                let log = b.clone();
                async move {
                    log.lock().unwrap().push("b".into());
                    resolve.run(req).await
                }
            });
        let inner_log = log.clone();
        let resolve = Resolve {
            inner: Arc::new(move |_| {
                let log = inner_log.clone();
                Box::pin(async move {
                    log.lock().unwrap().push("resolve".into());
                    Response::new(axum::body::Body::empty())
                })
            }),
        };
        seq.run(Request::new(axum::body::Body::empty()), resolve)
            .await;
        assert_eq!(*log.lock().unwrap(), ["a in", "b", "resolve", "a out"]);
    }
}
