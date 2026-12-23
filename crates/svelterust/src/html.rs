use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::manifest::Manifest;

/// Holds streamed values that arrive before the client runtime starts.
const STREAM_BOOTSTRAP: &str = "__svelterust = { r: {}, w: {}, resolve(id, v) { const w = this.w[id]; if (w) { delete this.w[id]; w(v); } else this.r[id] = v; } };";

const LIVE_RELOAD_CLIENT: &str = "(() => { let connected = false; const es = new EventSource('/_svelterust/live'); es.onopen = () => { if (connected) location.reload(); connected = true; }; es.addEventListener('reload', () => location.reload()); })();";

const RESTART_RELOAD_CLIENT: &str = "(() => { let connected = false; const es = new EventSource('/_svelterust/live'); es.onopen = () => { if (connected) location.reload(); connected = true; }; })();";

const DEV_CLIENT_ENTRY: &str = "/@id/__x00__virtual:svelterust/client-entry";

pub(crate) struct PageParts<'a> {
    pub(crate) head: &'a str,
    pub(crate) body: &'a str,
    pub(crate) nodes: &'a [usize],
    pub(crate) payload: Option<&'a str>,
    pub(crate) nonce: Option<&'a str>,
    pub(crate) env: &'a BTreeMap<String, String>,
    pub(crate) dev: bool,
    pub(crate) assets: &'a str,
    pub(crate) vite: Option<&'a str>,
}

pub(crate) fn assets_base(manifest: &Manifest) -> &str {
    if manifest.assets.is_empty() {
        &manifest.base
    } else {
        &manifest.assets
    }
}

pub(crate) fn render_page(manifest: &Manifest, parts: &PageParts<'_>) -> String {
    let assets = parts.assets;
    let nonce_attr = parts
        .nonce
        .map(|n| format!(" nonce=\"{}\"", escape_attr(n)))
        .unwrap_or_default();

    let mut css: Vec<&str> = manifest.client.css.iter().map(String::as_str).collect();
    let mut js: Vec<&str> = Vec::new();
    if parts.payload.is_some() && parts.vite.is_none() {
        js.extend(manifest.client.imports.iter().map(String::as_str));
    }
    for &index in parts.nodes {
        if let Some(node) = manifest.nodes.get(index) {
            css.extend(node.css.iter().map(String::as_str));
            if parts.payload.is_some() && parts.vite.is_none() {
                js.extend(node.imports.iter().map(String::as_str));
            }
        }
    }
    dedup(&mut css);
    dedup(&mut js);

    let mut head = String::new();
    for file in &css {
        writeln!(
            head,
            "\t\t<link href=\"{assets}/{file}\" rel=\"stylesheet\">"
        )
        .unwrap();
    }
    for file in &js {
        writeln!(
            head,
            "\t\t<link href=\"{assets}/{file}\" rel=\"modulepreload\">"
        )
        .unwrap();
    }
    if let (Some(vite), Some(_)) = (parts.vite, parts.payload) {
        writeln!(
            head,
            "\t\t<script type=\"module\" src=\"{vite}/@vite/client\"{nonce_attr}></script>"
        )
        .unwrap();
    }
    head.push_str(parts.head);

    let mut body = String::new();
    write!(
        body,
        "<div data-svelterust-root style=\"display: contents\">{}</div>",
        parts.body
    )
    .unwrap();
    if let Some(payload) = parts.payload {
        let entry = match parts.vite {
            Some(vite) => format!("{vite}{DEV_CLIENT_ENTRY}"),
            None => format!("{assets}/{}", manifest.client.start),
        };
        // A classic script runs while the response is still streaming. A module script would wait
        // for the whole document.
        write!(
            body,
            "\n\t\t\t<script{nonce_attr}>\n\t\t\t\t{STREAM_BOOTSTRAP}\n\t\t\t\tconst __p = {payload};\n\t\t\t\tglobalThis.__svelterust_env = __p.env;\n\t\t\t\timport(\"{entry}\").then((m) => m.start(document.querySelector(\"[data-svelterust-root]\"), __p));\n\t\t\t</script>",
            payload = script_json(payload),
        )
        .unwrap();
    }

    if parts.dev {
        let client = if parts.vite.is_some() {
            RESTART_RELOAD_CLIENT
        } else {
            LIVE_RELOAD_CLIENT
        };
        write!(body, "\n\t\t\t<script{nonce_attr}>{client}</script>").unwrap();
    }

    fill_template(
        &manifest.app_template,
        manifest,
        parts.env,
        parts.nonce,
        &[("head", &head), ("body", &body), ("assets", assets)],
    )
}

pub(crate) fn render_error_template(
    manifest: &Manifest,
    status: u16,
    message: &str,
    env: &BTreeMap<String, String>,
) -> String {
    let status = status.to_string();
    let message = escape_html(message);
    fill_template(
        &manifest.error_template,
        manifest,
        env,
        None,
        &[("status", &status), ("error.message", &message)],
    )
}

fn fill_template(
    template: &str,
    manifest: &Manifest,
    env: &BTreeMap<String, String>,
    nonce: Option<&str>,
    values: &[(&str, &str)],
) -> String {
    let mut out =
        String::with_capacity(template.len() + values.iter().map(|(_, v)| v.len()).sum::<usize>());
    let mut rest = template;
    while let Some(start) = rest.find("%sveltekit.") {
        out.push_str(&rest[..start]);
        let after = &rest[start + "%sveltekit.".len()..];
        let Some(end) = after.find('%') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let key = &after[..end];
        let replacement = if let Some((_, v)) = values.iter().find(|(k, _)| *k == key) {
            Some((*v).to_owned())
        } else if key == "assets" {
            Some(assets_base(manifest).to_owned())
        } else if key == "nonce" {
            Some(nonce.unwrap_or("").to_owned())
        } else if key == "version" {
            Some(manifest.version.clone())
        } else if let Some(name) = key.strip_prefix("env.") {
            if manifest.is_public_env(name) {
                let value = env
                    .get(name)
                    .or_else(|| manifest.static_public_env.get(name))
                    .map(String::as_str)
                    .unwrap_or("");
                Some(escape_html(value))
            } else {
                None
            }
        } else {
            None
        };
        match replacement {
            Some(r) => out.push_str(&r),
            None => out.push_str(&rest[start..start + "%sveltekit.".len() + end + 1]),
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

fn dedup(v: &mut Vec<&str>) {
    let mut seen = std::collections::HashSet::new();
    v.retain(|x| seen.insert(*x));
}

/// The result is safe inside a `<script>` element.
pub(crate) fn script_json(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        match c {
            '<' => out.push_str("\\u003C"),
            '>' => out.push_str("\\u003E"),
            '&' => out.push_str("\\u0026"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            c => out.push(c),
        }
    }
    out
}

pub(crate) fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

fn escape_attr(s: &str) -> String {
    escape_html(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn manifest() -> Manifest {
        serde_json::from_value(json!({
            "version": "v1",
            "base": "",
            "assets": "",
            "public_env": ["PUBLIC_NAME"],
            "app_template": "<head>%sveltekit.head%</head><body>%sveltekit.body%</body><p>%sveltekit.env.PUBLIC_NAME%|%sveltekit.env.SECRET%|%sveltekit.assets%|%sveltekit.unknown%</p>",
            "error_template": "<h1>%sveltekit.status%</h1><p>%sveltekit.error.message%</p>",
            "nodes": [
                { "index": 0, "kind": "layout", "id": "/", "imports": ["a.js"], "css": ["a.css"] },
                { "index": 1, "kind": "error", "id": "/", "imports": ["e.js"], "css": [] },
                { "index": 2, "kind": "page", "id": "/", "imports": ["p.js", "a.js"], "css": ["p.css"] }
            ],
            "routes": [],
            "client": { "start": "start.js", "imports": ["start.js"], "css": ["global.css"] },
            "ssr": "server/ssr.js"
        }))
        .unwrap()
    }

    #[test]
    fn script_json_cannot_close_the_script_element() {
        let s = script_json(&json!({ "x": "</script><!--" }).to_string());
        assert!(!s.contains("</script>"));
        assert!(!s.contains("<!--"));
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&s).unwrap()["x"],
            "</script><!--"
        );
    }

    #[test]
    fn page_links_assets_once_and_hydrates() {
        let m = manifest();
        let env = BTreeMap::from([
            ("PUBLIC_NAME".to_string(), "<demo>".to_string()),
            ("SECRET".to_string(), "s".to_string()),
        ]);
        let payload = json!({ "node_ids": [0, 2] }).to_string();
        let html = render_page(
            &m,
            &PageParts {
                head: "<title>t</title>",
                body: "<h1>hi</h1>",
                nodes: &[0, 2],
                payload: Some(&payload),
                nonce: None,
                env: &env,
                dev: false,
                assets: "",
                vite: None,
            },
        );
        assert_eq!(html.matches("href=\"/a.js\"").count(), 1);
        assert!(html.contains("href=\"/global.css\" rel=\"stylesheet\""));
        assert!(html.contains("href=\"/p.css\" rel=\"stylesheet\""));
        assert!(
            html.contains(
                "<div data-svelterust-root style=\"display: contents\"><h1>hi</h1></div>"
            )
        );
        assert!(html.contains("import(\"/start.js\").then((m) => m.start("));
        assert!(
            html.contains("&lt;demo&gt;|%sveltekit.env.SECRET%|"),
            "{html}"
        );
        assert!(html.contains("%sveltekit.unknown%"));
    }

    #[test]
    fn dev_server_pages_load_the_client_from_vite() {
        let m = manifest();
        let env = BTreeMap::new();
        let payload = json!({}).to_string();
        let html = render_page(
            &m,
            &PageParts {
                head: "",
                body: "",
                nodes: &[0, 2],
                payload: Some(&payload),
                nonce: None,
                env: &env,
                dev: true,
                assets: "",
                vite: Some("http://127.0.0.1:5173"),
            },
        );
        assert!(html.contains(
            "<script type=\"module\" src=\"http://127.0.0.1:5173/@vite/client\"></script>"
        ));
        assert!(html.contains(
            "import(\"http://127.0.0.1:5173/@id/__x00__virtual:svelterust/client-entry\")"
        ));
        assert!(!html.contains("modulepreload"));
        assert!(
            !html.contains("addEventListener('reload'"),
            "hot replacement, not page reloads"
        );
    }

    #[test]
    fn csr_off_sends_no_javascript() {
        let m = manifest();
        let env = BTreeMap::new();
        let html = render_page(
            &m,
            &PageParts {
                head: "",
                body: "",
                nodes: &[0, 2],
                payload: None,
                nonce: None,
                env: &env,
                dev: false,
                assets: "",
                vite: None,
            },
        );
        assert!(!html.contains(".js"));
        assert!(html.contains("p.css"));
    }

    #[test]
    fn error_template_escapes_the_message() {
        let html = render_error_template(&manifest(), 500, "<b>boom</b>", &BTreeMap::new());
        assert_eq!(html, "<h1>500</h1><p>&lt;b&gt;boom&lt;/b&gt;</p>");
    }
}
