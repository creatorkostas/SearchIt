//! Cookie handoff uses only the native pipe. Page scripts never receive the snapshot.
use cookie::{Cookie, SameSite, time::OffsetDateTime};
use serde_json::{Value, json};
use servo::{CookieSource, SiteDataManager};
use std::collections::HashMap;
use url::Url;

// Servo serializes its jar on exit. Keep removal instructions, without values,
// so cookies brought over from WebView2 don't end up in that file.
#[derive(Default)]
pub struct Imported(HashMap<(String, String, String), (Url, Cookie<'static>)>);

impl Imported {
    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn forget(&mut self, data: &SiteDataManager) {
        for (_, (url, removal)) in self.0.drain() {
            data.set_cookie_for_url(url, removal, None);
        }
    }

    pub fn exchange(
        &mut self,
        data: &SiteDataManager,
        request: &Value,
        current: Option<Url>,
    ) -> Option<Value> {
        let url = Url::parse(request["url"].as_str()?).ok()?;
        let host = url.host_str()?;
        if let Some(rows) = request["cookies"].as_array() {
            for row in rows {
                let name = row["name"].as_str()?;
                let path = row["path"].as_str()?;
                let domain = row["domain"].as_str()?;
                let mut c = Cookie::new(name.to_owned(), row["value"].as_str()?.to_owned());
                if domain.starts_with('.') {
                    c.set_domain(domain.to_owned());
                } else if domain != host {
                    return None;
                }
                c.set_path(path.to_owned());
                c.set_secure(row["secure"] == true);
                c.set_http_only(row["httpOnly"] == true);
                c.set_same_site(match row["sameSite"].as_str() {
                    Some("Strict") => Some(SameSite::Strict),
                    Some("Lax") => Some(SameSite::Lax),
                    Some("None") => Some(SameSite::None),
                    _ => None,
                });
                if let Some(seconds) = row["expires"].as_f64() {
                    c.set_expires(OffsetDateTime::from_unix_timestamp(seconds as i64).ok()?);
                }
                data.set_cookie_for_url(url.clone(), c.clone(), None);
                c.make_removal();
                let key = (
                    domain.trim_start_matches('.').to_owned(),
                    path.to_owned(),
                    name.to_owned(),
                );
                self.0.insert(key, (url.clone(), c));
            }
            return Some(Value::Bool(true));
        }
        let page = current?;
        if page.origin() != url.origin() || page.path() != url.path() {
            return None;
        }
        let mut rows = vec![];
        for c in data.cookies_for_url(url.clone(), CookieSource::HTTP) {
            if c.partitioned() == Some(true) {
                continue;
            }
            let domain = c.domain()?;
            // The public API strips the host-only flag. A parent domain is
            // unambiguous. For an exact match never grant subdomain access.
            let domain = if domain == host {
                domain.to_owned()
            } else {
                format!(".{domain}")
            };
            rows.push(json!({
                "name":c.name(), "value":c.value(), "path":c.path()?, "domain":domain,
                "httpOnly":c.http_only().unwrap_or(false), "secure":c.secure().unwrap_or(false),
                "sameSite":c.same_site().map(|s| s.to_string()),
                "expires":c.expires_datetime().map(|d| d.unix_timestamp()),
            }));
        }
        Some(Value::Array(rows))
    }
}
