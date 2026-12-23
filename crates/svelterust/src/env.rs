//! Private environment variables.
//!
//! [`private`] reads a variable when the server runs. `routes::env::static_private`, which
//! `svelterust-build` generates, holds the values from build time. Variables that are public in
//! `src/env.ts` or start with `publicPrefix` are excluded from both.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::OnceLock;

const DEFAULT_PUBLIC_PREFIX: &str = "PUBLIC_";

static PUBLIC_PREFIX: OnceLock<String> = OnceLock::new();
static PUBLIC_NAMES: OnceLock<BTreeSet<String>> = OnceLock::new();

/// The first app started in a process sets the values.
pub(crate) fn set_public_env(prefix: &str, names: impl IntoIterator<Item = String>) {
    let _ = PUBLIC_PREFIX.set(prefix.to_owned());
    let _ = PUBLIC_NAMES.set(names.into_iter().collect());
}

fn is_public(name: &str) -> bool {
    let prefix = PUBLIC_PREFIX
        .get()
        .map(String::as_str)
        .unwrap_or(DEFAULT_PUBLIC_PREFIX);
    name.starts_with(prefix) || PUBLIC_NAMES.get().is_some_and(|set| set.contains(name))
}

/// Reads a private environment variable. Returns `None` for unset and for public variables. Debug
/// builds also read the `.env` files.
pub fn private(name: &str) -> Option<String> {
    if is_public(name) {
        return None;
    }
    var(name)
}

/// Every private environment variable of the running server.
pub fn private_all() -> BTreeMap<String, String> {
    vars().into_iter().filter(|(k, _)| !is_public(k)).collect()
}

static DOTENV: OnceLock<BTreeMap<String, String>> = OnceLock::new();

pub(crate) fn var(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .or_else(|| DOTENV.get()?.get(name).cloned())
}

pub(crate) fn vars() -> BTreeMap<String, String> {
    let mut all = DOTENV.get().cloned().unwrap_or_default();
    all.extend(std::env::vars());
    all
}

/// The `.env` files Vite reads for `mode`, lowest priority first.
pub fn env_files(mode: &str) -> [String; 4] {
    [
        ".env".into(),
        ".env.local".into(),
        format!(".env.{mode}"),
        format!(".env.{mode}.local"),
    ]
}

/// Reads the `.env` files that Vite reads, without changing the process environment. Release
/// builds do not call this.
pub(crate) fn load_dotenv(root: &Path, mode: &str) {
    let mut merged = BTreeMap::new();
    for file in env_files(mode) {
        if let Ok(iter) = dotenvy::from_path_iter(root.join(&file)) {
            for (k, v) in iter.flatten() {
                merged.insert(k, v);
            }
        }
    }
    let _ = DOTENV.set(merged);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dotenv_values_fill_in_without_entering_the_environment() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(".env"),
            "SVELTERUST_TEST_DOTENV=from-file\nPATH=from-file\n",
        )
        .unwrap();
        load_dotenv(dir.path(), "development");
        assert_eq!(var("SVELTERUST_TEST_DOTENV").as_deref(), Some("from-file"));
        assert!(std::env::var_os("SVELTERUST_TEST_DOTENV").is_none());
        assert_ne!(var("PATH").as_deref(), Some("from-file"));
    }

    #[test]
    fn public_variables_are_not_private() {
        assert_eq!(private("PUBLIC_ANYTHING"), None);
        assert!(private_all().keys().all(|k| !k.starts_with("PUBLIC_")));
    }
}
