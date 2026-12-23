use std::fs;
use std::path::{Path, PathBuf};

/// One directory under `src/routes` and the route files it holds.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RouteDir {
    pub id: String,
    pub page: Option<PathBuf>,
    pub page_universal: Option<PathBuf>,
    pub page_server: Option<ServerFile>,
    pub page_reset: Option<String>,
    pub layout: Option<PathBuf>,
    pub layout_universal: Option<PathBuf>,
    pub layout_server: Option<ServerFile>,
    pub layout_reset: Option<String>,
    pub error: Option<PathBuf>,
    pub endpoint: Option<ServerFile>,
    pub params: Vec<RouteParam>,
}

/// A parameter in a route id, such as `[slug]`, `[[lang]]` or `[...rest=path]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteParam {
    pub name: String,
    pub matcher: Option<String>,
    pub optional: bool,
    pub rest: bool,
}

/// What a Rust route file defines.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ServerFile {
    pub path: PathBuf,
    /// Public functions at the top level.
    pub functions: Vec<String>,
    /// Public functions inside `pub mod actions`.
    pub actions: Vec<String>,
    /// Public constants at the top level.
    pub consts: Vec<String>,
}

/// Returns every directory under `routes_dir` in a stable order.
pub fn scan_routes(routes_dir: &Path) -> Result<Vec<RouteDir>, String> {
    let mut out = Vec::new();
    if routes_dir.exists() {
        walk(routes_dir, &mut Vec::new(), &mut out)?;
    }
    Ok(out)
}

fn walk(dir: &Path, segments: &mut Vec<String>, out: &mut Vec<RouteDir>) -> Result<(), String> {
    let id = format!("/{}", segments.join("/"));
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| format!("cannot read {}: {e}", dir.display()))?
        .filter_map(Result::ok)
        .collect();
    entries.sort_by_key(|e| e.file_name());

    let mut route = RouteDir {
        id: id.clone(),
        params: parse_params(&id),
        ..Default::default()
    };
    let mut children = Vec::new();

    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        let file_type = entry.file_type().map_err(|e| e.to_string())?;
        if file_type.is_dir() {
            if !name.starts_with('.') && !name.starts_with('_') {
                children.push(name);
            }
            continue;
        }
        if !name.starts_with('+') {
            continue;
        }
        let (stem, reset) = split_reset(&name);
        match stem.as_str() {
            "+page.svelte" => {
                route.page = Some(path);
                route.page_reset = reset;
            }
            "+layout.svelte" => {
                route.layout = Some(path);
                route.layout_reset = reset;
            }
            "+error.svelte" => route.error = Some(path),
            "+page.ts" | "+page.js" => route.page_universal = Some(path),
            "+layout.ts" | "+layout.js" => route.layout_universal = Some(path),
            "+page.server.rs" => route.page_server = Some(parse_server_file(&path)?),
            "+layout.server.rs" => route.layout_server = Some(parse_server_file(&path)?),
            "+server.rs" => route.endpoint = Some(parse_server_file(&path)?),
            "+page.server.ts" | "+page.server.js" | "+layout.server.ts" | "+layout.server.js" => {
                return Err(format!(
                    "{}: server load functions are written in Rust, rename it to {}",
                    path.display(),
                    stem.replace(".ts", ".rs").replace(".js", ".rs")
                ));
            }
            "+server.ts" | "+server.js" => {
                return Err(format!(
                    "{}: endpoints are written in Rust, rename it to +server.rs",
                    path.display()
                ));
            }
            _ => return Err(format!("unrecognized route file {}", path.display())),
        }
    }

    if (route.page_server.is_some() || route.page_universal.is_some()) && route.page.is_none() {
        return Err(format!(
            "{id}: +page.ts and +page.server.rs need a +page.svelte next to them"
        ));
    }

    out.push(route);
    for child in children {
        segments.push(child.clone());
        walk(&dir.join(&child), segments, out)?;
        segments.pop();
    }
    Ok(())
}

/// Splits `+page@(app).svelte` into `+page.svelte` and `Some("(app)")`.
fn split_reset(name: &str) -> (String, Option<String>) {
    if let Some(at) = name.find('@')
        && let Some(dot) = name[at..].find('.')
    {
        let reset = name[at + 1..at + dot].to_string();
        let stem = format!("{}{}", &name[..at], &name[at + dot..]);
        return (stem, Some(reset));
    }
    (name.to_string(), None)
}

/// Extracts the parameters of a route id in URL order. Groups like `(app)` contribute nothing.
pub fn parse_params(id: &str) -> Vec<RouteParam> {
    let mut out = Vec::new();
    for segment in id.split('/').filter(|s| !s.is_empty()) {
        if segment.starts_with('(') && segment.ends_with(')') {
            continue;
        }
        let bytes = segment.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] != b'[' {
                i += 1;
                continue;
            }
            let optional = bytes.get(i + 1) == Some(&b'[');
            let start = if optional { i + 2 } else { i + 1 };
            let Some(end_rel) = segment[start..].find(']') else {
                break;
            };
            let inner = &segment[start..start + end_rel];
            if inner.starts_with("x+") || inner.starts_with("u+") {
                i = start + end_rel + 1;
                continue;
            }
            let rest = inner.starts_with("...");
            let inner = inner.trim_start_matches("...");
            let (name, matcher) = match inner.split_once('=') {
                Some((n, m)) => (n.to_string(), Some(m.to_string())),
                None => (inner.to_string(), None),
            };
            out.push(RouteParam {
                name,
                matcher,
                optional: optional || rest,
                rest,
            });
            i = start + end_rel + if optional { 2 } else { 1 };
        }
    }
    out
}

/// Lists the public items of a route file that the generated bindings refer to.
pub fn parse_server_file(path: &Path) -> Result<ServerFile, String> {
    let source =
        fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let file = syn::parse_file(&source).map_err(|e| {
        let start = e.span().start();
        format!(
            "{}:{}:{}: {e}",
            path.display(),
            start.line,
            start.column + 1
        )
    })?;
    let mut out = ServerFile {
        path: path.to_path_buf(),
        ..Default::default()
    };
    for item in &file.items {
        match item {
            syn::Item::Fn(f) if is_pub(&f.vis) => out.functions.push(f.sig.ident.to_string()),
            syn::Item::Const(c) if is_pub(&c.vis) => out.consts.push(c.ident.to_string()),
            syn::Item::Static(s) if is_pub(&s.vis) => out.consts.push(s.ident.to_string()),
            syn::Item::Use(u) if is_pub(&u.vis) => collect_use_names(&u.tree, &mut out.functions),
            syn::Item::Mod(m) if m.ident == "actions" => {
                if !is_pub(&m.vis) {
                    return Err(format!(
                        "{}: `mod actions` must be `pub mod actions`",
                        path.display()
                    ));
                }
                let Some((_, items)) = &m.content else {
                    return Err(format!(
                        "{}: write the actions inline in `pub mod actions {{ ... }}`",
                        path.display()
                    ));
                };
                for item in items {
                    if let syn::Item::Fn(f) = item
                        && is_pub(&f.vis)
                    {
                        let name = f.sig.ident.to_string();
                        out.actions
                            .push(name.strip_prefix("r#").unwrap_or(&name).to_string());
                    }
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

fn is_pub(vis: &syn::Visibility) -> bool {
    matches!(vis, syn::Visibility::Public(_))
}

fn collect_use_names(tree: &syn::UseTree, out: &mut Vec<String>) {
    match tree {
        syn::UseTree::Path(p) => collect_use_names(&p.tree, out),
        syn::UseTree::Name(n) => out.push(n.ident.to_string()),
        syn::UseTree::Rename(r) => out.push(r.rename.to_string()),
        syn::UseTree::Group(g) => g.items.iter().for_each(|t| collect_use_names(t, out)),
        syn::UseTree::Glob(_) => {}
    }
}

/// A `*.remote.rs` file and its functions by kind.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RemoteFileInfo {
    pub path: PathBuf,
    pub queries: Vec<String>,
    pub commands: Vec<String>,
    pub forms: Vec<String>,
    pub prerenders: Vec<String>,
    pub query_batches: Vec<String>,
    pub live_queries: Vec<String>,
    pub sockets: Vec<String>,
}

const REMOTE_KINDS: &[&str] = &[
    "query",
    "query_batch",
    "query_live",
    "command",
    "form",
    "prerender",
    "socket",
];

/// Finds every `*.remote.rs` under `src_dir`.
pub fn scan_remote_files(src_dir: &Path) -> Result<Vec<RemoteFileInfo>, String> {
    let mut files = Vec::new();
    if src_dir.exists() {
        collect_remote(src_dir, &mut files)?;
    }
    files.sort();
    files.iter().map(|f| parse_remote_file(f)).collect()
}

fn collect_remote(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    for entry in fs::read_dir(dir)
        .map_err(|e| format!("cannot read {}: {e}", dir.display()))?
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        if path.is_dir() {
            if !name.starts_with('.') && name != "node_modules" && name != "target" {
                collect_remote(&path, out)?;
            }
        } else if name.ends_with(".remote.rs") {
            out.push(path);
        }
    }
    Ok(())
}

fn parse_remote_file(path: &Path) -> Result<RemoteFileInfo, String> {
    let source =
        fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let file = syn::parse_file(&source).map_err(|e| {
        let start = e.span().start();
        format!(
            "{}:{}:{}: {e}",
            path.display(),
            start.line,
            start.column + 1
        )
    })?;
    let mut info = RemoteFileInfo {
        path: path.to_path_buf(),
        ..Default::default()
    };
    let mut seen = std::collections::HashSet::new();
    for item in &file.items {
        let syn::Item::Mod(m) = item else { continue };
        let kind = m.ident.to_string();
        if !REMOTE_KINDS.contains(&kind.as_str()) {
            continue;
        }
        if !is_pub(&m.vis) {
            return Err(format!(
                "{}: `mod {kind}` must be `pub mod {kind}`",
                path.display()
            ));
        }
        let Some((_, items)) = &m.content else {
            return Err(format!(
                "{}: write the functions inline in `pub mod {kind} {{ ... }}`",
                path.display()
            ));
        };
        for item in items {
            let syn::Item::Fn(f) = item else { continue };
            if !is_pub(&f.vis) {
                continue;
            }
            let name = f.sig.ident.to_string();
            let name = name.strip_prefix("r#").unwrap_or(&name).to_string();
            if !seen.insert(name.clone()) {
                return Err(format!(
                    "{}: `{name}` is defined twice; remote function names must be unique per file",
                    path.display()
                ));
            }
            match kind.as_str() {
                "query" => info.queries.push(name),
                "command" => info.commands.push(name),
                "form" => info.forms.push(name),
                "query_batch" => info.query_batches.push(name),
                "query_live" => info.live_queries.push(name),
                "socket" => info.sockets.push(name),
                _ => info.prerenders.push(name),
            }
        }
    }
    Ok(info)
}
