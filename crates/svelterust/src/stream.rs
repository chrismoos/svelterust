use std::cell::RefCell;
use std::future::Future;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use futures::FutureExt;
use futures::future::BoxFuture;
use serde::ser::{Error as _, SerializeMap};
use serde::{Serialize, Serializer};
use serde_json::Value;

use crate::error::Error;

pub(crate) const STREAM_KEY: &str = "__svelterust_stream";

static NEXT_ID: AtomicU32 = AtomicU32::new(1);

pub(crate) type PendingStream = (u32, BoxFuture<'static, Result<Value, Error>>);

thread_local! {
    static REGISTRY: RefCell<Option<Vec<PendingStream>>> = const { RefCell::new(None) };
}

/// A value a load returns before it is ready, like returning an unawaited promise from a
/// SvelteKit load. The page renders with `{#await}` in its pending state, and the value follows
/// over the same response once the future completes. In TypeScript it is a `Promise<T>`.
///
/// ```ignore
/// #[derive(Serialize, TS)]
/// pub struct PageData {
///     title: String,
///     comments: Streamed<Vec<Comment>>,
/// }
///
/// pub async fn load(State(db): State<Db>) -> Result<PageData> {
///     let slow = db.clone();
///     Ok(PageData { title: db.title(), comments: Streamed::new(async move { Ok(slow.comments().await) }) })
/// }
/// ```
pub struct Streamed<T> {
    future: Mutex<Option<BoxFuture<'static, Result<T, Error>>>>,
}

impl<T: Send + 'static> Streamed<T> {
    pub fn new(future: impl Future<Output = Result<T, Error>> + Send + 'static) -> Self {
        Self {
            future: Mutex::new(Some(future.boxed())),
        }
    }
}

impl<T: Serialize + Send + 'static> Serialize for Streamed<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let future = self
            .future
            .lock()
            .unwrap()
            .take()
            .ok_or_else(|| S::Error::custom("a Streamed value can only be serialized once"))?;
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let registered = REGISTRY.with(|r| match r.borrow_mut().as_mut() {
            Some(streams) => {
                streams.push((
                    id,
                    async move {
                        let value = future.await?;
                        serde_json::to_value(value).map_err(Error::unexpected)
                    }
                    .boxed(),
                ));
                true
            }
            None => false,
        });
        if !registered {
            return Err(S::Error::custom(
                "Streamed values only work in the data a load returns",
            ));
        }
        let mut map = serializer.serialize_map(Some(1))?;
        map.serialize_entry(STREAM_KEY, &id)?;
        map.end()
    }
}

impl<T: ts_rs::TS + 'static> ts_rs::TS for Streamed<T> {
    type WithoutGenerics = Streamed<ts_rs::Dummy>;
    type OptionInnerType = Self;

    fn name(cfg: &ts_rs::Config) -> String {
        format!("Promise<{}>", T::name(cfg))
    }

    fn inline(cfg: &ts_rs::Config) -> String {
        format!("Promise<{}>", T::inline(cfg))
    }

    fn visit_dependencies(v: &mut impl ts_rs::TypeVisitor)
    where
        Self: 'static,
    {
        v.visit::<T>();
    }

    fn visit_generics(v: &mut impl ts_rs::TypeVisitor)
    where
        Self: 'static,
    {
        T::visit_generics(v);
        v.visit::<T>();
    }
}

pub(crate) fn serialize_with_streams<T: Serialize>(
    data: &T,
) -> (Result<String, serde_json::Error>, Vec<PendingStream>) {
    REGISTRY.with(|r| *r.borrow_mut() = Some(Vec::new()));
    let value = serde_json::to_string(data);
    let streams = REGISTRY.with(|r| r.borrow_mut().take()).unwrap_or_default();
    (value, streams)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Serialize)]
    struct Data {
        now: u32,
        later: Streamed<String>,
    }

    #[test]
    fn streamed_fields_become_placeholders_and_futures() {
        let data = Data {
            now: 1,
            later: Streamed::new(async { Ok("done".to_string()) }),
        };
        let (json, mut streams) = serialize_with_streams(&data);
        let value: Value = serde_json::from_str(&json.unwrap()).unwrap();
        assert_eq!(value["now"], 1);
        let id = value["later"][STREAM_KEY].as_u64().unwrap() as u32;
        assert_eq!(streams.len(), 1);
        let (stream_id, future) = streams.pop().unwrap();
        assert_eq!(stream_id, id);
        assert_eq!(
            futures::executor::block_on(future).unwrap(),
            Value::String("done".into())
        );
    }

    #[test]
    fn streamed_outside_a_load_is_an_error() {
        let data = Data {
            now: 1,
            later: Streamed::new(async { Ok(String::new()) }),
        };
        assert!(serde_json::to_value(&data).is_err());
    }

    #[test]
    fn typescript_sees_a_promise() {
        use ts_rs::TS;
        assert_eq!(
            Streamed::<Vec<String>>::inline(&ts_rs::Config::new()),
            "Promise<Array<string>>"
        );
    }
}
