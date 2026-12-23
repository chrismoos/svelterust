use serde::ser::SerializeMap;
use serde::{Serialize, Serializer};

pub(crate) const TRANSPORT_KEY: &str = "__svelterust_transport";

/// A Rust type that reaches components as a class instance, like SvelteKit's `transport` hook. The
/// entry with the same name in `src/hooks.ts` decodes it.
///
/// ```ignore
/// #[derive(Serialize)]
/// pub struct Vector { x: f64, y: f64 }
///
/// impl Transport for Vector {
///     const NAME: &'static str = "Vector";
///     const TS: &'static str = "import('#lib/vector').Vector";
/// }
/// ```
///
/// ```ts
/// // src/hooks.ts
/// export const transport = {
///   Vector: { decode: ({ x, y }) => new Vector(x, y) }
/// };
/// ```
pub trait Transport: Serialize {
    /// The key in `transport`.
    const NAME: &'static str;
    /// The TypeScript type the decoded value has.
    const TS: &'static str;
}

/// A value decoded by the `transport` hook before components see it.
#[derive(Debug, Clone, PartialEq)]
pub struct Encoded<T>(pub T);

impl<T: Transport> Serialize for Encoded<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(2))?;
        map.serialize_entry(TRANSPORT_KEY, T::NAME)?;
        map.serialize_entry("value", &self.0)?;
        map.end()
    }
}

impl<T: Transport + 'static> ts_rs::TS for Encoded<T> {
    type WithoutGenerics = Self;
    type OptionInnerType = Self;

    fn name(_: &ts_rs::Config) -> String {
        T::TS.to_owned()
    }

    fn inline(_: &ts_rs::Config) -> String {
        T::TS.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Serialize)]
    struct Vector {
        x: f64,
        y: f64,
    }

    impl Transport for Vector {
        const NAME: &'static str = "Vector";
        const TS: &'static str = "import('#lib/vector').Vector";
    }

    #[test]
    fn encoded_values_carry_their_transport_name() {
        let v = serde_json::to_value(Encoded(Vector { x: 1.0, y: 2.0 })).unwrap();
        assert_eq!(
            v,
            serde_json::json!({ TRANSPORT_KEY: "Vector", "value": { "x": 1.0, "y": 2.0 } })
        );
        use ts_rs::TS;
        assert_eq!(
            Encoded::<Vector>::inline(&ts_rs::Config::new()),
            "import('#lib/vector').Vector"
        );
    }
}
