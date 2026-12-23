use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use bytes::Bytes;
use http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use serde::{Deserialize, Serialize};

use crate::app::Server;
use crate::assets::Assets;
use crate::respond::CachedResponse;

pub(crate) const DIR: &str = "prerendered";
const INDEX: &str = "prerendered/index.json";

static BUILDING: AtomicBool = AtomicBool::new(false);

pub(crate) fn building() -> bool {
    BUILDING.load(Ordering::Relaxed)
}

pub(crate) fn set_building(value: bool) {
    BUILDING.store(value, Ordering::Relaxed);
}

#[derive(Serialize, Deserialize)]
struct Entry {
    key: String,
    status: u16,
    headers: Vec<(String, String)>,
    file: String,
}

pub(crate) fn write(server: &Server, dir: &Path) -> std::io::Result<usize> {
    let out = dir.join(DIR);
    if out.exists() {
        std::fs::remove_dir_all(&out)?;
    }
    std::fs::create_dir_all(&out)?;
    let cache = server.inner.prerendered.lock().unwrap();
    let mut keys: Vec<&String> = cache.keys().collect();
    keys.sort();
    let mut entries = Vec::with_capacity(keys.len());
    for (n, key) in keys.into_iter().enumerate() {
        let response = &cache[key];
        let file = format!("{n}.body");
        std::fs::write(out.join(&file), &response.body)?;
        entries.push(Entry {
            key: key.clone(),
            status: response.status.as_u16(),
            headers: response
                .headers
                .iter()
                .filter_map(|(k, v)| {
                    v.to_str()
                        .ok()
                        .map(|v| (k.as_str().to_owned(), v.to_owned()))
                })
                .collect(),
            file,
        });
    }
    std::fs::write(
        dir.join(INDEX),
        serde_json::to_vec_pretty(&entries).map_err(std::io::Error::other)?,
    )?;
    Ok(entries.len())
}

pub(crate) fn read(assets: &dyn Assets) -> HashMap<String, CachedResponse> {
    let Some(index) = assets.get(INDEX) else {
        return HashMap::new();
    };
    let Ok(entries) = serde_json::from_slice::<Vec<Entry>>(&index.data) else {
        tracing::warn!("{INDEX} is not valid, ignoring the prerendered pages");
        return HashMap::new();
    };
    let mut out = HashMap::with_capacity(entries.len());
    for e in entries {
        let Some(body) = assets.get(&format!("{DIR}/{}", e.file)) else {
            continue;
        };
        let mut headers = HeaderMap::new();
        for (k, v) in &e.headers {
            if let (Ok(k), Ok(v)) = (
                HeaderName::from_bytes(k.as_bytes()),
                HeaderValue::from_str(v),
            ) {
                headers.append(k, v);
            }
        }
        out.insert(
            e.key,
            CachedResponse {
                status: StatusCode::from_u16(e.status).unwrap_or(StatusCode::OK),
                headers,
                body: Bytes::from(body.data.into_owned()),
            },
        );
    }
    out
}

/// Without `fallback`, a page that cannot be prerendered is an error, as with adapter-static's
/// `strict`. Returns the number of pages written.
pub(crate) fn export(
    server: &Server,
    client_dir: &Path,
    out: &Path,
    fallback: Option<&str>,
) -> Result<usize, String> {
    if fallback.is_none() {
        let missing = server.unprerenderable_routes();
        if !missing.is_empty() {
            return Err(format!(
                "these pages cannot be prerendered, so a static site cannot serve them: {}. Mark them prerender, or pass --fallback 200.html to render them in the browser",
                missing.join(", ")
            ));
        }
    }
    if out.exists() {
        std::fs::remove_dir_all(out).map_err(|e| e.to_string())?;
    }
    copy_dir(client_dir, out).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(out.join(".vite"));

    let cache = server.inner.prerendered.lock().unwrap();
    let base = server.runtime().manifest.base.clone();
    let mut pages = 0;
    for (key, response) in cache.iter() {
        if key.contains('?') {
            continue;
        }
        let path = key.strip_prefix(&base).unwrap_or(key);
        let path = percent_encoding::percent_decode_str(path)
            .decode_utf8_lossy()
            .into_owned();
        let html = response
            .headers
            .get(http::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|ct| ct.starts_with("text/html"));
        let file = if !html {
            path.trim_start_matches('/').to_owned()
        } else if path == "/" || path.ends_with('/') {
            pages += 1;
            format!("{}index.html", path.trim_start_matches('/'))
        } else {
            pages += 1;
            format!("{}.html", path.trim_start_matches('/'))
        };
        if file.split('/').any(|s| s == "..") {
            continue;
        }
        let target = out.join(&file);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(&target, &response.body).map_err(|e| e.to_string())?;
    }
    drop(cache);
    if let Some(name) = fallback {
        std::fs::write(out.join(name), server.fallback_page()).map_err(|e| e.to_string())?;
    }
    Ok(pages)
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}
