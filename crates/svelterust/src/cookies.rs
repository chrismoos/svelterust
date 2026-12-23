use std::sync::Mutex;

use cookie::{Cookie, SameSite};
use http::{HeaderMap, HeaderValue, header};

pub(crate) struct CookieJar {
    jar: Mutex<cookie::CookieJar>,
    secure_default: bool,
}

impl CookieJar {
    pub(crate) fn from_headers(headers: &HeaderMap, secure_default: bool) -> Self {
        let mut jar = cookie::CookieJar::new();
        for value in headers.get_all(header::COOKIE) {
            let Ok(value) = value.to_str() else { continue };
            for c in Cookie::split_parse_encoded(value.to_owned()).flatten() {
                jar.add_original(c.into_owned());
            }
        }
        Self {
            jar: Mutex::new(jar),
            secure_default,
        }
    }

    pub(crate) fn get(&self, name: &str) -> Option<String> {
        self.jar
            .lock()
            .unwrap()
            .get(name)
            .map(|c| c.value().to_owned())
    }

    pub(crate) fn all(&self) -> Vec<(String, String)> {
        self.jar
            .lock()
            .unwrap()
            .iter()
            .map(|c| (c.name().to_owned(), c.value().to_owned()))
            .collect()
    }

    pub(crate) fn add_original(&self, name: String, value: String) {
        self.jar
            .lock()
            .unwrap()
            .add_original(Cookie::new(name, value));
    }

    pub(crate) fn add(&self, cookie: Cookie<'static>) {
        self.jar.lock().unwrap().add(cookie);
    }

    pub(crate) fn remove(&self, cookie: Cookie<'static>) {
        self.jar.lock().unwrap().remove(cookie);
    }

    pub(crate) fn set_cookie_headers(&self) -> Vec<HeaderValue> {
        self.jar
            .lock()
            .unwrap()
            .delta()
            .filter_map(|c| HeaderValue::from_str(&c.encoded().to_string()).ok())
            .collect()
    }

    pub(crate) fn header_value(&self) -> Option<String> {
        let jar = self.jar.lock().unwrap();
        let pairs: Vec<String> = jar
            .iter()
            .map(|c| c.stripped().encoded().to_string())
            .collect();
        (!pairs.is_empty()).then(|| pairs.join("; "))
    }

    pub(crate) fn secure_default(&self) -> bool {
        self.secure_default
    }
}

/// Options for [`Cookies::set`]. The defaults match SvelteKit: `path=/`, `HttpOnly`,
/// `SameSite=Lax`, and `Secure` unless the site is served over plain HTTP on localhost.
#[derive(Debug, Clone, Default)]
pub struct CookieOptions {
    pub path: Option<String>,
    pub domain: Option<String>,
    pub max_age: Option<std::time::Duration>,
    pub http_only: Option<bool>,
    pub secure: Option<bool>,
    pub same_site: Option<SameSite>,
}

impl CookieOptions {
    pub fn path(mut self, path: impl Into<String>) -> Self {
        self.path = Some(path.into());
        self
    }
    pub fn max_age(mut self, max_age: std::time::Duration) -> Self {
        self.max_age = Some(max_age);
        self
    }
    pub fn http_only(mut self, http_only: bool) -> Self {
        self.http_only = Some(http_only);
        self
    }
    pub fn secure(mut self, secure: bool) -> Self {
        self.secure = Some(secure);
        self
    }
    pub fn same_site(mut self, same_site: SameSite) -> Self {
        self.same_site = Some(same_site);
        self
    }
    pub fn domain(mut self, domain: impl Into<String>) -> Self {
        self.domain = Some(domain.into());
        self
    }
}

/// Reads and writes cookies in a load, action or endpoint.
#[derive(Clone)]
pub struct Cookies {
    pub(crate) ctx: std::sync::Arc<crate::context::RequestContext>,
}

impl Cookies {
    /// The value of a cookie, including one set earlier in this request.
    pub fn get(&self, name: &str) -> Option<String> {
        self.ctx.cookies.get(name)
    }

    /// Every cookie as `(name, value)` pairs.
    pub fn get_all(&self) -> Vec<(String, String)> {
        self.ctx.cookies.all()
    }

    /// Sets a cookie with SvelteKit's defaults, adjusted by `options`.
    pub fn set(&self, name: impl Into<String>, value: impl Into<String>, options: CookieOptions) {
        let mut c = Cookie::new(name.into(), value.into());
        c.set_path(options.path.unwrap_or_else(|| "/".into()));
        c.set_http_only(options.http_only.unwrap_or(true));
        c.set_secure(options.secure.unwrap_or(self.ctx.cookies.secure_default()));
        c.set_same_site(options.same_site.unwrap_or(SameSite::Lax));
        if let Some(domain) = options.domain {
            c.set_domain(domain);
        }
        if let Some(max_age) = options.max_age {
            c.set_max_age(cookie::time::Duration::seconds(max_age.as_secs() as i64));
        }
        self.ctx.cookies.add(c);
    }

    /// Deletes a cookie. `path` must match the path it was set with. `None` means `/`.
    pub fn delete(&self, name: impl Into<String>, path: Option<&str>) {
        let mut c = Cookie::new(name.into(), "");
        c.set_path(path.unwrap_or("/").to_owned());
        self.ctx.cookies.remove(c);
    }

    /// Sets a fully configured cookie.
    pub fn set_cookie(&self, cookie: Cookie<'static>) {
        self.ctx.cookies.add(cookie);
    }
}
