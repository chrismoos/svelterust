//! Build-script support for `svelterust`.
//!
//! Call [`generate`] from `build.rs`. It scans `src/routes` and writes the route bindings that
//! `svelterust::routes!()` includes.
//!
//! Every route directory with Rust code becomes a module with a generated `Params` struct, which a
//! route file imports with `use super::Params;`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

mod scan;

pub use scan::{
    RemoteFileInfo, RouteDir, RouteParam, ServerFile, parse_params, scan_remote_files, scan_routes,
};

/// Settings for [`generate`]. The defaults match the Vite plugin's.
#[derive(Debug, Clone)]
pub struct Config {
    /// Project root, the directory holding `package.json` and `Cargo.toml`.
    pub root: PathBuf,
    /// Route directory, relative to `root`.
    pub routes: PathBuf,
    /// Server hooks file, relative to `root`.
    pub hooks: PathBuf,
    /// Where `*.remote.rs` files are searched, relative to `root`.
    pub src: PathBuf,
    /// Vite output directory, relative to `root`. Embedded into the binary in release builds.
    pub build: PathBuf,
    pub web: WebBuild,
}

/// What a release build does about the Vite output it embeds. Debug builds read the output
/// from disk when the server starts, so they only warn when it is missing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WebBuild {
    /// Fails the build when the output is missing, since the binary could not start.
    #[default]
    Check,
    /// Runs `vite build` first, so `cargo build --release` alone makes a working binary. Needs
    /// Node.js and the installed npm packages.
    Run,
    /// Builds without the output, for checks that never start the binary.
    Skip,
}

/// The environment variable that chooses the [`WebBuild`] of [`Config::default`]: `check`,
/// `run` or `skip`.
pub const WEB_BUILD_ENV: &str = "SVELTERUST_WEB_BUILD";

impl WebBuild {
    fn from_env() -> Self {
        println!("cargo:rerun-if-env-changed={WEB_BUILD_ENV}");
        match std::env::var(WEB_BUILD_ENV).as_deref() {
            Ok("run") => Self::Run,
            Ok("skip") => Self::Skip,
            Ok("check") | Ok("") | Err(_) => Self::Check,
            Ok(other) => panic!(
                "svelterust: {WEB_BUILD_ENV} is `{other}`, expected `check`, `run` or `skip`"
            ),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            root: std::env::var_os("CARGO_MANIFEST_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(".")),
            routes: PathBuf::from("src/routes"),
            hooks: PathBuf::from("src/hooks.server.rs"),
            src: PathBuf::from("src"),
            build: PathBuf::from("build"),
            web: WebBuild::from_env(),
        }
    }
}

/// Generates the route bindings with the default [`Config`]. Panics with a readable message on
/// a malformed route tree, which `cargo` shows as a build-script failure.
pub fn generate() {
    generate_with(Config::default());
}

/// Generates the route bindings with a custom [`Config`].
pub fn generate_with(config: Config) {
    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR is set by cargo"));
    let routes_dir = config.root.join(&config.routes);
    let hooks_file = config.root.join(&config.hooks);
    let build_dir = config.root.join(&config.build);

    let release = std::env::var("PROFILE").as_deref() == Ok("release");
    println!("cargo:rerun-if-changed={}", routes_dir.display());
    track_existing(&hooks_file);
    if release && config.web == WebBuild::Run {
        for input in WEB_INPUTS {
            track_existing(&config.root.join(input));
        }
        if let Err(message) = run_vite(&config.root) {
            panic!("svelterust: {message}");
        }
    } else {
        // Release builds embed files that prerendering adds after the manifest, so they track the
        // whole directory.
        let manifest = build_dir.join("manifest.json");
        if release || !manifest.exists() {
            fs::create_dir_all(&build_dir).expect("create the build directory");
            track_existing(&build_dir);
        } else {
            track_existing(&manifest);
        }
    }

    if !build_dir.join("manifest.json").exists() {
        match missing_build(&build_dir, release, config.web) {
            Some(MissingBuild::Fail(message)) => panic!("svelterust: {message}"),
            Some(MissingBuild::Warn(message)) => println!("cargo:warning=svelterust: {message}"),
            None => {}
        }
        fs::create_dir_all(&build_dir).expect("create the build directory");
    }

    let src_dir = config.root.join(&config.src);
    println!("cargo:rerun-if-changed={}", src_dir.display());
    let source = match render_with_remotes(&config.root, &routes_dir, &hooks_file, &src_dir) {
        Ok(source) => source,
        Err(message) => panic!("svelterust: {message}"),
    };
    let mode = if std::env::var("PROFILE").as_deref() == Ok("release") {
        "production"
    } else {
        "development"
    };
    let (prefix, public_names) = public_env_filter(&build_dir);
    let source = source + &static_private_env_with(&config.root, mode, &prefix, &public_names);
    let target = out_dir.join("svelterust_routes.rs");
    if fs::read_to_string(&target).ok().as_deref() != Some(source.as_str()) {
        fs::write(&target, source).expect("write svelterust_routes.rs");
    }
}

fn track_existing(path: &Path) {
    if path.exists() {
        println!("cargo:rerun-if-changed={}", path.display());
    }
}

const WEB_INPUTS: &[&str] = &[
    "package.json",
    "vite.config.js",
    "vite.config.ts",
    "svelte.config.js",
    "static",
];

#[derive(Debug, PartialEq)]
enum MissingBuild {
    Fail(String),
    Warn(String),
}

fn missing_build(build_dir: &Path, release: bool, web: WebBuild) -> Option<MissingBuild> {
    match (release, web) {
        (_, WebBuild::Skip) => None,
        (true, _) => Some(MissingBuild::Fail(format!(
            "{} has no manifest.json, so the release binary would have no pages to serve. Run `npx vite build` in the project first, set {WEB_BUILD_ENV}=run to have this build run it, or set {WEB_BUILD_ENV}=skip to build without pages.",
            build_dir.display()
        ))),
        (false, _) => Some(MissingBuild::Warn(format!(
            "{} has no manifest.json yet. Run `vite build` before starting the server, or use `svelterust dev`.",
            build_dir.display()
        ))),
    }
}

/// A workspace installs it in a parent directory.
fn vite_executable(root: &Path) -> Option<PathBuf> {
    let name = if cfg!(windows) { "vite.cmd" } else { "vite" };
    root.ancestors()
        .map(|dir| dir.join("node_modules/.bin").join(name))
        .find(|path| path.exists())
}

fn run_vite(root: &Path) -> Result<(), String> {
    let vite = vite_executable(root).ok_or_else(|| {
        format!(
            "{WEB_BUILD_ENV}=run needs Vite, and {} has no node_modules/.bin/vite. Run `npm install` first.",
            root.display()
        )
    })?;
    let output = std::process::Command::new(&vite)
        .arg("build")
        .current_dir(root)
        .output()
        .map_err(|e| format!("cannot run {}: {e}", vite.display()))?;
    if output.status.success() {
        return Ok(());
    }
    Err(format!(
        "`vite build` failed in {}:\n{}{}",
        root.display(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    ))
}

/// Renders the generated module for a route tree. Exposed for tests.
pub fn render(root: &Path, routes_dir: &Path, hooks_file: &Path) -> Result<String, String> {
    render_with_remotes(root, routes_dir, hooks_file, &root.join("src"))
}

/// Like [`render`], with `*.remote.rs` files found under `src_dir`.
pub fn render_with_remotes(
    root: &Path,
    routes_dir: &Path,
    hooks_file: &Path,
    src_dir: &Path,
) -> Result<String, String> {
    let dirs = scan_routes(routes_dir)?;
    let mut out = String::new();
    out.push_str("// @generated by svelterust-build. Do not edit.\n\n");

    let mut names = BTreeMap::new();
    let mut bindings = String::new();

    for dir in &dirs {
        let has_rust =
            dir.page_server.is_some() || dir.layout_server.is_some() || dir.endpoint.is_some();
        if !has_rust {
            continue;
        }
        let module = unique_module_name(&dir.id, &mut names);
        let route_dir = [&dir.page_server, &dir.layout_server, &dir.endpoint]
            .into_iter()
            .flatten()
            .find_map(|file| file.path.parent())
            .expect("a directory with Rust files");
        writeln!(out, "#[allow(non_snake_case, dead_code, unused_imports)]").unwrap();
        // rust-analyzer cannot resolve an absolute `#[path]` nested in an inline module, so the
        // file paths are relative to the module's directory.
        writeln!(out, "#[path = {:?}]", path_string(route_dir)).unwrap();
        writeln!(out, "pub mod {module} {{").unwrap();
        writeln!(out, "    /// The route id of this directory.").unwrap();
        writeln!(out, "    pub const ID: &str = {:?};", dir.id).unwrap();
        write_params(&mut out, &dir.params);

        for (field, file, kind) in [
            ("page", &dir.page_server, "page"),
            ("layout", &dir.layout_server, "layout"),
            ("server", &dir.endpoint, "endpoint"),
        ] {
            let Some(file) = file else { continue };
            let name = file.path.file_name().expect("a route file name");
            writeln!(out, "    #[path = {:?}]", name.to_string_lossy()).unwrap();
            writeln!(out, "    pub mod {field};").unwrap();
            write_bindings(&mut bindings, &module, field, kind, file, &dir.id)?;
        }
        out.push_str("}\n\n");
    }

    let hooks = if hooks_file.exists() {
        let file = scan::parse_server_file(hooks_file)?;
        writeln!(out, "#[allow(dead_code, unused_imports)]").unwrap();
        writeln!(out, "#[path = {:?}]", path_string(hooks_file)).unwrap();
        out.push_str("pub mod hooks_server;\n\n");
        Some(file)
    } else {
        None
    };

    let remotes = scan::scan_remote_files(src_dir)?;
    let mut remote_entries = Vec::new();
    for remote in &remotes {
        let rel = relative(root, &remote.path);
        let src_rel = relative(src_dir, &remote.path);
        let id_prefix = src_rel.trim_end_matches(".remote.rs").to_owned();
        let module = unique_module_name(&format!("/remote/{id_prefix}"), &mut names);
        writeln!(out, "#[allow(non_snake_case, dead_code, unused_imports)]").unwrap();
        writeln!(out, "#[path = {:?}]", path_string(&remote.path)).unwrap();
        writeln!(out, "pub mod {module};\n").unwrap();
        for (kind, names) in [
            ("query", &remote.queries),
            ("query_batch", &remote.query_batches),
            ("query_live", &remote.live_queries),
            ("socket", &remote.sockets),
            ("command", &remote.commands),
            ("prerender", &remote.prerenders),
            ("form", &remote.forms),
        ] {
            for name in names {
                writeln!(
                    bindings,
                    "    b.remote_{kind}({:?}, {module}::{kind}::{});",
                    format!("{id_prefix}/{name}"),
                    rust_ident(name)
                )
                .unwrap();
            }
        }
        remote_entries.push(format!(
            "    ::svelterust::RemoteFile {{ path: {rel:?}, id: {id_prefix:?} }},"
        ));
    }
    bindings.push_str("    b.remote_files(REMOTE_FILES);\n");

    out.push_str(
        "/// The Rust half of every route: loads, actions, endpoints, page options and hooks.\n",
    );
    out.push_str("pub fn bindings() -> ::svelterust::Bindings {\n");
    writeln!(
        out,
        "    let mut b = ::svelterust::Bindings::new({:?}, ROUTE_TREE);",
        relative(root, routes_dir)
    )
    .unwrap();
    out.push_str(&bindings);
    if let Some(hooks) = hooks {
        for name in &hooks.functions {
            match name.as_str() {
                "handle" => out.push_str("    b.handle(hooks_server::handle);\n"),
                "handle_error" => out.push_str("    b.handle_error(hooks_server::handle_error);\n"),
                "handle_fetch" => out.push_str("    b.handle_fetch(hooks_server::handle_fetch);\n"),
                "init" => out.push_str("    b.init(hooks_server::init);\n"),
                _ => {}
            }
        }
    }
    out.push_str("    b\n}\n\n");

    out.push_str("/// Every `*.remote.rs` file, for type generation.\n");
    out.push_str("pub static REMOTE_FILES: &[::svelterust::RemoteFile] = &[\n");
    for entry in &remote_entries {
        out.push_str(entry);
        out.push('\n');
    }
    out.push_str("];\n\n");

    out.push_str("/// Every route directory, for type generation.\n");
    out.push_str("pub static ROUTE_TREE: &[::svelterust::RouteFiles] = &[\n");
    for dir in &dirs {
        let rel = |p: &Option<PathBuf>| match p {
            Some(p) => format!("Some({:?})", relative(root, p)),
            None => "None".to_string(),
        };
        let rel_server = |p: &Option<ServerFile>| match p {
            Some(f) => format!("Some({:?})", relative(root, &f.path)),
            None => "None".to_string(),
        };
        let params = dir
            .params
            .iter()
            .map(|p| {
                format!(
                    "::svelterust::RouteParamInfo {{ name: {:?}, matcher: {}, optional: {}, rest: {} }}",
                    p.name,
                    p.matcher.as_ref().map(|m| format!("Some({m:?})")).unwrap_or_else(|| "None".into()),
                    p.optional,
                    p.rest
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        writeln!(
            out,
            "    ::svelterust::RouteFiles {{ id: {:?}, page: {}, page_universal: {}, page_server: {}, layout: {}, layout_universal: {}, layout_server: {}, error: {}, endpoint: {}, layout_reset: {}, page_reset: {}, params: &[{}] }},",
            dir.id,
            rel(&dir.page),
            rel(&dir.page_universal),
            rel_server(&dir.page_server),
            rel(&dir.layout),
            rel(&dir.layout_universal),
            rel_server(&dir.layout_server),
            rel(&dir.error),
            rel_server(&dir.endpoint),
            dir.layout_reset.as_ref().map(|r| format!("Some({r:?})")).unwrap_or_else(|| "None".into()),
            dir.page_reset.as_ref().map(|r| format!("Some({r:?})")).unwrap_or_else(|| "None".into()),
            params
        )
        .unwrap();
    }
    out.push_str("];\n");
    Ok(out)
}

/// Lowest priority first, as Vite reads them.
fn env_files(mode: &str) -> [String; 4] {
    [
        ".env".into(),
        ".env.local".into(),
        format!(".env.{mode}"),
        format!(".env.{mode}.local"),
    ]
}

fn public_env_filter(build_dir: &Path) -> (String, std::collections::BTreeSet<String>) {
    let manifest = fs::read(build_dir.join("manifest.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok());
    let prefix = manifest
        .as_ref()
        .and_then(|m| m.get("public_prefix")?.as_str().map(str::to_owned))
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| "PUBLIC_".into());
    let mut names = std::collections::BTreeSet::new();
    if let Some(m) = manifest.as_ref() {
        if let Some(list) = m.get("public_env").and_then(|v| v.as_array()) {
            for k in list.iter().filter_map(|v| v.as_str()) {
                names.insert(k.to_owned());
            }
        }
        if let Some(map) = m.get("static_public_env").and_then(|v| v.as_object()) {
            for k in map.keys() {
                names.insert(k.clone());
            }
        }
    }
    (prefix, names)
}

/// Renders `routes::env::static_private`. The build's environment overrides the `.env` files, and
/// variables that start with `public_prefix` are left out.
pub fn static_private_env(root: &Path, mode: &str, public_prefix: &str) -> String {
    static_private_env_with(
        root,
        mode,
        public_prefix,
        &std::collections::BTreeSet::new(),
    )
}

fn static_private_env_with(
    root: &Path,
    mode: &str,
    public_prefix: &str,
    public_names: &std::collections::BTreeSet<String>,
) -> String {
    let mut vars = BTreeMap::new();
    for file in env_files(mode) {
        let path = root.join(&file);
        track_existing(&path);
        if let Ok(iter) = dotenvy::from_path_iter(&path) {
            for (k, v) in iter.flatten() {
                vars.insert(k, v);
            }
        }
    }
    let mut out = String::from(
        "\n/// Private environment variables, fixed when the binary was built.\npub mod env {\n    /// From `.env` files, overridden by the build's environment.\n    pub mod static_private {\n",
    );
    for (key, value) in vars {
        if key.starts_with(public_prefix) || public_names.contains(&key) || !is_ident(&key) {
            continue;
        }
        println!("cargo:rerun-if-env-changed={key}");
        let value = std::env::var(&key).unwrap_or(value);
        writeln!(out, "        pub const {key}: &str = {value:?};").unwrap();
    }
    out.push_str("    }\n}\n");
    out
}

fn is_ident(s: &str) -> bool {
    s.chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !KEYWORDS.contains(&s)
}

fn write_params(out: &mut String, params: &[RouteParam]) {
    write_params_struct(out, params);
    out.push_str("    impl<S: ::core::marker::Send + ::core::marker::Sync> ::svelterust::axum::extract::FromRequestParts<S> for Params {\n");
    out.push_str("        type Rejection = ::svelterust::axum::response::Response;\n");
    out.push_str("        async fn from_request_parts(parts: &mut ::svelterust::axum::http::request::Parts, state: &S) -> ::core::result::Result<Self, Self::Rejection> {\n");
    out.push_str("            <::svelterust::Params<Self> as ::svelterust::axum::extract::FromRequestParts<S>>::from_request_parts(parts, state).await.map(|p| p.0)\n");
    out.push_str("        }\n");
    out.push_str("    }\n");
}

fn write_params_struct(out: &mut String, params: &[RouteParam]) {
    out.push_str("    /// Parameters of this route, decoded from the URL. Usable directly as an extractor.\n");
    out.push_str("    #[derive(Debug, Clone, PartialEq, Eq, Default, ::svelterust::serde::Deserialize, ::svelterust::serde::Serialize)]\n");
    out.push_str("    #[serde(crate = \"::svelterust::serde\")]\n");
    if params.is_empty() {
        out.push_str("    pub struct Params {}\n");
        return;
    }
    out.push_str("    pub struct Params {\n");
    for p in params {
        let ident = rust_ident(&p.name);
        if ident != p.name {
            writeln!(out, "        #[serde(rename = {:?})]", p.name).unwrap();
        }
        if p.optional && !p.rest {
            writeln!(out, "        #[serde(default)]").unwrap();
            writeln!(
                out,
                "        pub {ident}: ::std::option::Option<::std::string::String>,"
            )
            .unwrap();
        } else {
            if p.rest {
                writeln!(out, "        #[serde(default)]").unwrap();
            }
            writeln!(out, "        pub {ident}: ::std::string::String,").unwrap();
        }
    }
    out.push_str("    }\n");
}

fn write_bindings(
    out: &mut String,
    module: &str,
    field: &str,
    kind: &str,
    file: &ServerFile,
    id: &str,
) -> Result<(), String> {
    let path = format!("{module}::{field}");
    let id_expr = format!("{module}::ID");
    match kind {
        "page" | "layout" => {
            if file.functions.iter().any(|f| f == "load") {
                writeln!(out, "    b.{kind}_load({id_expr}, {path}::load);").unwrap();
            }
            if kind == "page" {
                for action in &file.actions {
                    writeln!(
                        out,
                        "    b.page_action({id_expr}, {action:?}, {path}::actions::{});",
                        rust_ident(action)
                    )
                    .unwrap();
                }
                if file.functions.iter().any(|f| f == "entries") {
                    writeln!(out, "    b.page_entries({id_expr}, {path}::entries);").unwrap();
                }
            } else if !file.actions.is_empty() {
                return Err(format!(
                    "{id}: actions belong in +page.server.rs, not +layout.server.rs"
                ));
            }
            write_options(out, kind, &id_expr, &path, file);
        }
        "endpoint" => {
            let methods: Vec<&String> = file
                .functions
                .iter()
                .filter(|f| {
                    matches!(
                        f.as_str(),
                        "GET"
                            | "POST"
                            | "PUT"
                            | "PATCH"
                            | "DELETE"
                            | "OPTIONS"
                            | "HEAD"
                            | "fallback"
                    )
                })
                .collect();
            if methods.is_empty() {
                return Err(format!(
                    "{id}/+server.rs exports no handler. Add `pub async fn GET(...)` or another method"
                ));
            }
            let mut chain = String::from("::svelterust::axum::routing::MethodRouter::new()");
            for m in methods {
                let method = if m == "fallback" {
                    "fallback".to_string()
                } else {
                    m.to_lowercase()
                };
                write!(chain, ".{method}({path}::{m})").unwrap();
            }
            writeln!(out, "    b.endpoint({id_expr}, {chain});").unwrap();
            if file.consts.iter().any(|c| c == "PRERENDER") {
                writeln!(
                    out,
                    "    b.endpoint_prerender({id_expr}, {path}::PRERENDER);"
                )
                .unwrap();
            }
        }
        _ => unreachable!(),
    }
    Ok(())
}

fn write_options(out: &mut String, kind: &str, id_expr: &str, path: &str, file: &ServerFile) {
    let mut fields = Vec::new();
    for (name, field) in [
        ("SSR", "ssr"),
        ("CSR", "csr"),
        ("PRERENDER", "prerender"),
        ("TRAILING_SLASH", "trailing_slash"),
    ] {
        if file.consts.iter().any(|c| c == name) {
            fields.push(format!("{field}: Some({path}::{name})"));
        }
    }
    if !fields.is_empty() {
        writeln!(
            out,
            "    b.{kind}_options({id_expr}, ::svelterust::PageOptions {{ {}, ..::core::default::Default::default() }});",
            fields.join(", ")
        )
        .unwrap();
    }
}

fn unique_module_name(id: &str, names: &mut BTreeMap<String, usize>) -> String {
    let mut base = String::from("route");
    for segment in id.split('/').filter(|s| !s.is_empty()) {
        base.push('_');
        let cleaned: String = segment
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '_'
                }
            })
            .collect();
        let kind = if segment.starts_with("[...") {
            "rest"
        } else if segment.starts_with("[[") {
            "opt"
        } else if segment.starts_with('[') {
            "p"
        } else if segment.starts_with('(') {
            "g"
        } else {
            ""
        };
        if !kind.is_empty() {
            base.push_str(kind);
            base.push('_');
        }
        base.push_str(cleaned.trim_matches('_'));
    }
    if id == "/" {
        base.push_str("_root");
    }
    let count = names.entry(base.clone()).or_insert(0);
    *count += 1;
    if *count == 1 {
        base
    } else {
        format!("{base}_{count}")
    }
}

const KEYWORDS: &[&str] = &[
    "as", "break", "const", "continue", "crate", "else", "enum", "extern", "false", "fn", "for",
    "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub", "ref", "return",
    "self", "Self", "static", "struct", "super", "trait", "true", "type", "unsafe", "use", "where",
    "while", "async", "await", "dyn", "abstract", "become", "box", "do", "final", "macro",
    "override", "priv", "typeof", "unsized", "virtual", "yield", "try", "gen",
];

fn rust_ident(name: &str) -> String {
    if KEYWORDS.contains(&name) {
        if matches!(name, "self" | "Self" | "super" | "crate") {
            format!("{name}_")
        } else {
            format!("r#{name}")
        }
    } else {
        name.to_string()
    }
}

fn path_string(path: &Path) -> String {
    path.canonicalize()
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

fn relative(root: &Path, path: &Path) -> String {
    let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    path.strip_prefix(&root)
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests;
