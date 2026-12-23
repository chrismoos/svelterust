//! Where the Vite build output comes from: embedded in the binary, or a directory on disk.

use std::borrow::Cow;
use std::marker::PhantomData;
use std::path::PathBuf;

/// A file from the build output.
pub struct Asset {
    pub data: Cow<'static, [u8]>,
    /// A strong validator for `ETag`.
    pub etag: String,
}

/// The Vite build output (`build/`), addressed by paths such as `manifest.json` or
/// `client/_app/immutable/entry/start.abc123.js`.
pub trait Assets: Send + Sync + 'static {
    fn get(&self, path: &str) -> Option<Asset>;

    /// Whether files can change while the server runs. When `true`, the server watches
    /// `manifest.json` and reloads the server bundle.
    fn live(&self) -> bool {
        false
    }
}

/// Files embedded with `rust-embed`, created by the [`assets!`](macro@crate::assets) macro. Debug
/// builds read them from disk.
pub struct Embedded<E>(PhantomData<fn() -> E>);

impl<E> Embedded<E> {
    #[doc(hidden)]
    pub fn new() -> Self {
        Self(PhantomData)
    }
}

impl<E> Default for Embedded<E> {
    fn default() -> Self {
        Self::new()
    }
}

impl<E: rust_embed::RustEmbed + 'static> Assets for Embedded<E> {
    fn get(&self, path: &str) -> Option<Asset> {
        let file = E::get(path)?;
        let etag = hex(&file.metadata.sha256_hash()[..16]);
        Some(Asset {
            data: file.data,
            etag,
        })
    }

    fn live(&self) -> bool {
        cfg!(debug_assertions)
    }
}

/// Files read from a directory at runtime.
pub struct Directory(pub PathBuf);

impl Assets for Directory {
    fn get(&self, path: &str) -> Option<Asset> {
        if !is_relative_file_path(path) {
            return None;
        }
        let full = self.0.join(path);
        if !full.is_file() {
            return None;
        }
        let data = std::fs::read(&full).ok()?;
        let etag = format!("{:x}-{:x}", data.len(), fnv(&data));
        Some(Asset {
            data: Cow::Owned(data),
            etag,
        })
    }

    fn live(&self) -> bool {
        true
    }
}

/// Rejects `..`, a leading `/`, backslashes and drive prefixes, any of which could leave the
/// directory.
pub(crate) fn is_relative_file_path(path: &str) -> bool {
    !path.contains('\\')
        && std::path::Path::new(path)
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn fnv(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

impl Assets for Box<dyn Assets> {
    fn get(&self, path: &str) -> Option<Asset> {
        (**self).get(path)
    }

    fn live(&self) -> bool {
        (**self).live()
    }
}

/// The directory in `SVELTERUST_BUILD_DIR` when it is set, otherwise `assets`.
pub fn from_env_or(assets: impl Assets) -> Box<dyn Assets> {
    match std::env::var_os("SVELTERUST_BUILD_DIR").filter(|v| !v.is_empty()) {
        Some(dir) => Box::new(Directory(PathBuf::from(dir))),
        None => Box::new(assets),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_that_leave_the_directory_are_refused() {
        assert!(is_relative_file_path("client/_app/a.js"));
        for path in [
            "../secret",
            "a/../../b",
            "/etc/passwd",
            "a\\..\\b",
            "..\\secret",
        ] {
            assert!(!is_relative_file_path(path), "{path}");
        }
    }
}
