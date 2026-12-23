use super::*;
use std::fs;

fn write(root: &Path, rel: &str, content: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

#[test]
fn params_cover_every_segment_kind() {
    let params = parse_params("/(app)/[[lang]]/docs/v[major]-[minor=int]/[...path]");
    assert_eq!(
        params,
        vec![
            RouteParam {
                name: "lang".into(),
                matcher: None,
                optional: true,
                rest: false
            },
            RouteParam {
                name: "major".into(),
                matcher: None,
                optional: false,
                rest: false
            },
            RouteParam {
                name: "minor".into(),
                matcher: Some("int".into()),
                optional: false,
                rest: false
            },
            RouteParam {
                name: "path".into(),
                matcher: None,
                optional: true,
                rest: true
            },
        ]
    );
}

#[test]
fn escape_sequences_are_not_params() {
    assert!(parse_params("/a[x+2f]b").is_empty());
}

#[test]
fn module_names_are_unique_and_readable() {
    let mut names = BTreeMap::new();
    assert_eq!(unique_module_name("/", &mut names), "route_root");
    assert_eq!(
        unique_module_name("/blog/[slug]", &mut names),
        "route_blog_p_slug"
    );
    assert_eq!(
        unique_module_name("/(app)/[...rest]", &mut names),
        "route_g_app_rest_rest"
    );
    assert_eq!(
        unique_module_name("/blog/[slug]", &mut names),
        "route_blog_p_slug_2"
    );
}

#[test]
fn server_files_list_loads_actions_endpoints_and_options() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "src/routes/+layout.svelte", "");
    write(
        root,
        "src/routes/+layout.server.rs",
        "pub async fn load() {}\npub const SSR: bool = true;",
    );
    write(root, "src/routes/todos/+page.svelte", "");
    write(
        root,
        "src/routes/todos/+page.server.rs",
        "pub async fn load() {}\npub mod actions { pub async fn create() {} pub async fn r#type() {} fn not_exported() {} }\npub const PRERENDER: bool = false;",
    );
    write(
        root,
        "src/routes/api/[id]/+server.rs",
        "pub async fn GET() {}\npub async fn DELETE() {}\nasync fn helper() {}",
    );
    write(
        root,
        "src/hooks.server.rs",
        "pub async fn handle() {}\npub fn handle_error() {}",
    );

    let source = render(
        root,
        &root.join("src/routes"),
        &root.join("src/hooks.server.rs"),
    )
    .unwrap();

    assert!(
        source.contains("b.layout_load(route_root::ID, route_root::layout::load);"),
        "{source}"
    );
    assert!(
        source.contains("ssr: Some(route_root::layout::SSR)"),
        "{source}"
    );
    assert!(source.contains("b.page_load(route_todos::ID, route_todos::page::load);"));
    assert!(source.contains(
        "b.page_action(route_todos::ID, \"create\", route_todos::page::actions::create);"
    ));
    assert!(
        source.contains(
            "b.page_action(route_todos::ID, \"type\", route_todos::page::actions::r#type);"
        )
    );
    assert!(!source.contains("not_exported"));
    assert!(
        source.contains(".get(route_api_p_id::server::GET).delete(route_api_p_id::server::DELETE)")
    );
    assert!(!source.contains("helper"));
    assert!(source.contains("pub id: ::std::string::String"));
    assert!(source.contains("b.handle(hooks_server::handle);"));
    assert!(source.contains("b.handle_error(hooks_server::handle_error);"));
}

#[test]
fn server_typescript_files_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "src/routes/+page.svelte", "");
    write(root, "src/routes/+page.server.ts", "");
    let err = render(
        root,
        &root.join("src/routes"),
        &root.join("src/hooks.server.rs"),
    )
    .unwrap_err();
    assert!(err.contains("written in Rust"), "{err}");
}

#[test]
fn page_server_without_component_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        "src/routes/orphan/+page.server.rs",
        "pub async fn load() {}",
    );
    let err = render(
        root,
        &root.join("src/routes"),
        &root.join("src/hooks.server.rs"),
    )
    .unwrap_err();
    assert!(err.contains("need a +page.svelte"), "{err}");
}

#[test]
fn endpoint_without_handlers_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "src/routes/api/+server.rs", "fn private() {}");
    let err = render(
        root,
        &root.join("src/routes"),
        &root.join("src/hooks.server.rs"),
    )
    .unwrap_err();
    assert!(err.contains("exports no handler"), "{err}");
}

#[test]
fn layout_resets_are_recorded() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "src/routes/(app)/admin/+page@(app).svelte", "");
    write(root, "src/routes/(app)/+layout@.svelte", "");
    let dirs = scan_routes(&root.join("src/routes")).unwrap();
    let admin = dirs.iter().find(|d| d.id == "/(app)/admin").unwrap();
    assert_eq!(admin.page_reset.as_deref(), Some("(app)"));
    let app = dirs.iter().find(|d| d.id == "/(app)").unwrap();
    assert_eq!(app.layout_reset.as_deref(), Some(""));
}

#[test]
fn route_files_are_named_relative_to_a_path_on_their_directory_module() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "src/routes/blog/[slug]/+page.svelte", "");
    write(
        root,
        "src/routes/blog/[slug]/+page.server.rs",
        "pub async fn load() {}",
    );
    write(
        root,
        "src/routes/blog/[slug]/+server.rs",
        "pub async fn GET() {}",
    );
    let source = render(
        root,
        &root.join("src/routes"),
        &root.join("src/hooks.server.rs"),
    )
    .unwrap();
    let route_dir = path_string(&root.join("src/routes/blog/[slug]"));
    let module = format!("#[path = {route_dir:?}]\npub mod route_blog_p_slug {{");
    assert!(source.contains(&module), "{source}");
    assert!(
        source.contains("    #[path = \"+page.server.rs\"]\n    pub mod page;"),
        "{source}"
    );
    assert!(
        source.contains("    #[path = \"+server.rs\"]\n    pub mod server;"),
        "{source}"
    );
}

#[test]
fn optional_params_are_options_and_keywords_are_escaped() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "src/routes/[[type]]/+page.svelte", "");
    write(
        root,
        "src/routes/[[type]]/+page.server.rs",
        "pub async fn load() {}",
    );
    let source = render(
        root,
        &root.join("src/routes"),
        &root.join("src/hooks.server.rs"),
    )
    .unwrap();
    assert!(source.contains("#[serde(rename = \"type\")]"), "{source}");
    assert!(
        source.contains("pub r#type: ::std::option::Option<::std::string::String>"),
        "{source}"
    );
}

#[test]
fn remote_files_register_each_kind_under_a_path_based_id() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "src/routes/+page.svelte", "");
    write(
        root,
        "src/routes/blog/data.remote.rs",
        "pub mod query { pub async fn likes() {} fn hidden() {} }\npub mod command { pub async fn like() {} }\npub mod form { pub async fn comment() {} }\npub mod prerender { pub async fn quote() {} }",
    );
    let source = render(
        root,
        &root.join("src/routes"),
        &root.join("src/hooks.server.rs"),
    )
    .unwrap();
    assert!(source.contains("b.remote_query(\"routes/blog/data/likes\", route_remote_routes_blog_data::query::likes);"), "{source}");
    assert!(source.contains(
        "b.remote_command(\"routes/blog/data/like\", route_remote_routes_blog_data::command::like);"
    ));
    assert!(source.contains(
        "b.remote_form(\"routes/blog/data/comment\", route_remote_routes_blog_data::form::comment);"
    ));
    assert!(source.contains("b.remote_prerender(\"routes/blog/data/quote\", route_remote_routes_blog_data::prerender::quote);"));
    assert!(source.contains(
        "RemoteFile { path: \"src/routes/blog/data.remote.rs\", id: \"routes/blog/data\" }"
    ));
    assert!(!source.contains("hidden"));
}

#[test]
fn duplicate_remote_names_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        "src/lib/x.remote.rs",
        "pub mod query { pub async fn a() {} }\npub mod command { pub async fn a() {} }",
    );
    let err = render(
        root,
        &root.join("src/routes"),
        &root.join("src/hooks.server.rs"),
    )
    .unwrap_err();
    assert!(err.contains("defined twice"), "{err}");
}

#[test]
fn batch_queries_register_separately() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        "src/lib/likes.remote.rs",
        "pub mod query_batch { pub async fn likes_of() {} }",
    );
    let source = render(
        root,
        &root.join("src/routes"),
        &root.join("src/hooks.server.rs"),
    )
    .unwrap();
    assert!(source.contains("b.remote_query_batch(\"lib/likes/likes_of\", route_remote_lib_likes::query_batch::likes_of);"), "{source}");
}

#[test]
fn live_queries_and_sockets_register_with_their_kind() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        "src/routes/fleet/feed.remote.rs",
        "pub mod query_live { pub async fn stats() {} }\npub mod socket { pub async fn console() {} }",
    );
    let source = render(
        root,
        &root.join("src/routes"),
        &root.join("src/hooks.server.rs"),
    )
    .unwrap();
    assert!(
        source.contains("b.remote_query_live(\"routes/fleet/feed/stats\", route_remote_routes_fleet_feed::query_live::stats);"),
        "{source}"
    );
    assert!(
        source.contains("b.remote_socket(\"routes/fleet/feed/console\", route_remote_routes_fleet_feed::socket::console);"),
        "{source}"
    );
}

#[test]
fn a_socket_name_must_not_repeat_another_kind() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        "src/lib/feed.remote.rs",
        "pub mod query { pub async fn feed() {} }\npub mod socket { pub async fn feed() {} }",
    );
    let err = render(
        root,
        &root.join("src/routes"),
        &root.join("src/hooks.server.rs"),
    )
    .unwrap_err();
    assert!(err.contains("defined twice"), "{err}");
}

#[test]
fn static_private_env_reads_mode_files_without_public_variables() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        ".env",
        "DATABASE_URL=sqlite://dev.db\nPUBLIC_NAME=demo\nSECRET=base\n",
    );
    write(root, ".env.production", "SECRET=\"prod value\"\n");
    let prod = static_private_env(root, "production", "PUBLIC_");
    assert!(
        prod.contains("pub const DATABASE_URL: &str = \"sqlite://dev.db\";"),
        "{prod}"
    );
    assert!(
        prod.contains("pub const SECRET: &str = \"prod value\";"),
        "{prod}"
    );
    assert!(!prod.contains("PUBLIC_NAME"));
    let dev = static_private_env(root, "development", "PUBLIC_");
    assert!(dev.contains("pub const SECRET: &str = \"base\";"), "{dev}");
    let custom = static_private_env(root, "production", "SECRET");
    assert!(
        custom.contains("PUBLIC_NAME") && !custom.contains("SECRET"),
        "{custom}"
    );
}

#[test]
fn only_release_builds_that_embed_pages_fail_without_the_vite_output() {
    let dir = Path::new("build");
    let fails = |release, web| {
        matches!(
            missing_build(dir, release, web),
            Some(MissingBuild::Fail(_))
        )
    };
    assert!(fails(true, WebBuild::Check));
    assert!(fails(true, WebBuild::Run));
    assert!(!fails(true, WebBuild::Skip));
    assert!(!fails(false, WebBuild::Check));
}

#[test]
fn debug_builds_warn_about_missing_vite_output_unless_told_to_skip_it() {
    let dir = Path::new("build");
    assert!(matches!(
        missing_build(dir, false, WebBuild::Check),
        Some(MissingBuild::Warn(_))
    ));
    assert_eq!(missing_build(dir, false, WebBuild::Skip), None);
    assert_eq!(missing_build(dir, true, WebBuild::Skip), None);
}

#[test]
fn vite_is_found_in_the_project_or_a_workspace_above_it() {
    let workspace = tempfile::tempdir().unwrap();
    let project = workspace.path().join("apps/site");
    fs::create_dir_all(&project).unwrap();
    assert_eq!(vite_executable(&project), None);

    let name = if cfg!(windows) { "vite.cmd" } else { "vite" };
    let hoisted = Path::new("node_modules/.bin").join(name);
    write(workspace.path(), hoisted.to_str().unwrap(), "");
    assert_eq!(
        vite_executable(&project),
        Some(workspace.path().join(&hoisted))
    );
}
