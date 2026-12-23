use std::collections::BTreeMap;

use regex::Regex;
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Manifest {
    pub(crate) version: String,
    #[serde(default)]
    pub(crate) base: String,
    #[serde(default)]
    pub(crate) assets: String,
    #[serde(default = "default_public_prefix")]
    pub(crate) public_prefix: String,
    #[serde(default)]
    pub(crate) public_env: Vec<String>,
    #[serde(default)]
    pub(crate) static_public_env: BTreeMap<String, String>,
    pub(crate) app_template: String,
    pub(crate) error_template: String,
    pub(crate) nodes: Vec<ManifestNode>,
    pub(crate) routes: Vec<ManifestRoute>,
    pub(crate) client: ClientEntry,
    #[serde(default)]
    pub(crate) reroute: bool,
    #[serde(default)]
    pub(crate) relative: bool,
    #[serde(default)]
    pub(crate) remote_schemas: Vec<String>,
    #[serde(default)]
    pub(crate) js_remotes: Vec<JsRemote>,
    pub(crate) ssr: String,
}

impl Manifest {
    pub(crate) fn js_remote(&self, id: &str) -> Option<JsRemoteKind> {
        self.js_remotes.iter().find(|r| r.id == id).map(|r| r.kind)
    }

    pub(crate) fn is_public_env(&self, name: &str) -> bool {
        self.public_env.iter().any(|k| k == name) || self.static_public_env.contains_key(name)
    }
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct JsRemote {
    pub(crate) id: String,
    pub(crate) kind: JsRemoteKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum JsRemoteKind {
    Query,
    QueryBatch,
    Command,
    Form,
    Prerender,
}

fn default_public_prefix() -> String {
    "PUBLIC_".into()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum NodeKind {
    Layout,
    Error,
    Page,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct ManifestNode {
    pub(crate) index: usize,
    pub(crate) kind: NodeKind,
    pub(crate) id: String,
    #[serde(default)]
    pub(crate) server: Option<String>,
    #[serde(default)]
    pub(crate) universal: Option<String>,
    #[serde(default)]
    pub(crate) options: Option<serde_json::Map<String, serde_json::Value>>,
    /// The build could not read every option, so an engine must evaluate the module.
    #[serde(default)]
    pub(crate) options_dynamic: bool,
    #[serde(default)]
    pub(crate) imports: Vec<String>,
    #[serde(default)]
    pub(crate) css: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct ManifestParam {
    pub(crate) name: String,
    pub(crate) matcher: Option<String>,
    pub(crate) rest: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct ManifestRoute {
    pub(crate) id: String,
    pub(crate) pattern: String,
    pub(crate) params: Vec<ManifestParam>,
    pub(crate) layouts: Vec<Option<usize>>,
    pub(crate) errors: Vec<Option<usize>>,
    pub(crate) page: Option<usize>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct ClientEntry {
    pub(crate) start: String,
    pub(crate) imports: Vec<String>,
    pub(crate) css: Vec<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct Route {
    pub(crate) def: ManifestRoute,
    pub(crate) regex: Regex,
}

impl Route {
    /// `None` marks a level without a layout. Server data and invalidation flags use the same
    /// indexes.
    pub(crate) fn chain(&self) -> Vec<Option<usize>> {
        let mut chain = self.def.layouts.clone();
        chain.push(self.def.page);
        chain
    }

    /// The caller checks the matchers.
    pub(crate) fn captures(&self, path: &str) -> Option<BTreeMap<String, String>> {
        let caps = self.regex.captures(path)?;
        let mut out = BTreeMap::new();
        for (i, param) in self.def.params.iter().enumerate() {
            match caps.get(i + 1) {
                Some(m) => {
                    let decoded = percent_encoding::percent_decode_str(m.as_str())
                        .decode_utf8()
                        .ok()?;
                    out.insert(param.name.clone(), decoded.into_owned());
                }
                None if param.rest => {
                    out.insert(param.name.clone(), String::new());
                }
                None => {}
            }
        }
        Some(out)
    }
}

impl Manifest {
    pub(crate) fn parse(bytes: &[u8]) -> Result<(Manifest, Vec<Route>), String> {
        let manifest: Manifest =
            serde_json::from_slice(bytes).map_err(|e| format!("invalid manifest.json: {e}"))?;
        if manifest.public_prefix.is_empty() {
            return Err(
                "manifest.json has an empty public_prefix, which would make every environment \
                 variable public"
                    .into(),
            );
        }
        let routes = manifest
            .routes
            .iter()
            .map(|r| {
                Regex::new(&r.pattern)
                    .map(|regex| Route {
                        def: r.clone(),
                        regex,
                    })
                    .map_err(|e| format!("route {} has an invalid pattern: {e}", r.id))
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok((manifest, routes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route(id: &str, pattern: &str, params: &[(&str, bool)]) -> Route {
        Route {
            def: ManifestRoute {
                id: id.into(),
                pattern: pattern.into(),
                params: params
                    .iter()
                    .map(|(n, rest)| ManifestParam {
                        name: (*n).into(),
                        matcher: None,
                        rest: *rest,
                    })
                    .collect(),
                layouts: vec![Some(0), None],
                errors: vec![Some(1), None],
                page: Some(2),
            },
            regex: Regex::new(pattern).unwrap(),
        }
    }

    #[test]
    fn an_empty_public_prefix_is_refused() {
        let manifest = serde_json::json!({
            "version": "v1",
            "public_prefix": "",
            "app_template": "",
            "error_template": "",
            "nodes": [],
            "routes": [],
            "client": { "start": "start.js", "imports": [], "css": [] },
            "ssr": "server/ssr.js"
        });
        let err = Manifest::parse(manifest.to_string().as_bytes()).unwrap_err();
        assert!(err.contains("public_prefix"), "{err}");
    }

    #[test]
    fn captures_decode_parameters() {
        let r = route("/blog/[slug]", "^/blog/([^/]+?)/?$", &[("slug", false)]);
        let params = r.captures("/blog/hello%20world").unwrap();
        assert_eq!(params["slug"], "hello world");
        assert!(r.captures("/blog/").is_none());
    }

    #[test]
    fn missing_rest_parameters_are_empty_strings() {
        let r = route("/docs/[...path]", "^/docs(?:/(.*))?/?$", &[("path", true)]);
        assert_eq!(r.captures("/docs").unwrap()["path"], "");
        assert_eq!(r.captures("/docs/a/b").unwrap()["path"], "a/b");
    }

    #[test]
    fn chain_appends_the_page_to_the_layout_levels() {
        let r = route("/blog/[slug]", "^/blog/([^/]+?)/?$", &[("slug", false)]);
        assert_eq!(r.chain(), vec![Some(0), None, Some(2)]);
    }
}
