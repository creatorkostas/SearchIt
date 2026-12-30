//! A live tab can change renderers without exposing its cookies to the shell.
//! Only the native controllers see values. Remember keys to propagate sign-outs
//! without deleting unrelated cookies that already belong to the other engine.
use crate::{Browser, Cmd, native};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use url::Url;

#[derive(Default)]
pub(super) struct Handoffs {
    pending: HashMap<u64, Transfer>,
    shared: HashMap<String, HashSet<Key>>,
}
struct Transfer {
    token: u64,
    container: String,
    url: Url,
    to_web: bool,
    // Commit deletion tracking only when the receiving engine acknowledges.
    received: HashSet<Key>,
}

#[derive(Clone, Hash, PartialEq, Eq)]
struct Key {
    name: String,
    domain: String,
    path: String,
    secure: bool,
}

fn scope(address: &str) -> Option<Url> {
    let mut url = Url::parse(address).ok()?;
    let host = url.host_str()?;
    if !(url.scheme() == "https"
        || url.scheme() == "http" && matches!(host, "localhost" | "127.0.0.1"))
    {
        return None;
    }
    url.set_query(None);
    url.set_fragment(None);
    url.set_username("").ok()?;
    url.set_password(None).ok()?;
    Some(url)
}

impl Key {
    fn matches(&self, url: &Url) -> bool {
        let host = url.host_str().unwrap_or_default();
        let domain = &self.domain;
        let path = &self.path;
        !domain.is_empty()
            && path.starts_with('/')
            && (!self.secure || url.scheme() == "https")
            && (host == domain
                || domain.starts_with('.') && (host == &domain[1..] || host.ends_with(domain)))
            && url
                .path()
                .strip_prefix(path)
                .is_some_and(|tail| tail.is_empty() || path.ends_with('/') || tail.starts_with('/'))
    }
}

impl Handoffs {
    pub fn pending(&self, id: u64) -> bool {
        self.pending.contains_key(&id)
    }
    pub fn cancel(&mut self, id: u64) {
        self.pending.remove(&id);
    }
    pub fn clear(&mut self, name: &str) {
        self.pending.retain(|_, t| t.container != name);
        self.shared.remove(name);
    }
}

// Use a strict subset of CDP CookieParam. A host-only cookie must be set by
// URL, without a Domain attribute. Neither engine can translate partitions.
fn snapshot(keys: &HashSet<Key>, t: &mut Transfer, rows: &[Value]) -> Vec<Value> {
    let url = &t.url;
    let mut cookies = vec![];
    let mut current = HashSet::new();
    for row in rows {
        if !row["partitionKey"].is_null() || row["partitionKeyOpaque"] == true {
            continue;
        }
        let (Some(name), Some(value), Some(domain), Some(path)) = (
            row["name"].as_str(),
            row["value"].as_str(),
            row["domain"].as_str(),
            row["path"].as_str(),
        ) else {
            continue;
        };
        let key = Key {
            name: name.into(),
            domain: domain.into(),
            path: path.into(),
            secure: row["secure"] == true,
        };
        if !key.matches(url) {
            continue;
        }
        let mut c = json!({"name":name,"value":value,"path":path,"domain":domain,
            "secure":key.secure,"httpOnly":row["httpOnly"]==true});
        if matches!(row["sameSite"].as_str(), Some("Strict" | "Lax" | "None")) {
            c["sameSite"] = row["sameSite"].clone();
        }
        if row["session"] != true && row["expires"].as_f64().is_some_and(|n| n >= 0.) {
            c["expires"] = row["expires"].clone();
        }
        current.insert(key);
        cookies.push(c);
    }
    let mut changes = vec![];
    // Apply expirations first. A replacement can change its Secure attribute
    // while still addressing the same cookie in the destination jar.
    for old in keys.difference(&current).filter(|k| k.matches(url)) {
        changes.push(json!({"name":old.name,"value":"","path":old.path,
            "domain":old.domain,"secure":old.secure,"expires":1}));
    }
    changes.append(&mut cookies);
    t.received = current;
    if t.to_web {
        for c in &mut changes {
            c["url"] = url.as_str().into();
            if !c["domain"].as_str().unwrap_or_default().starts_with('.') {
                c.as_object_mut().unwrap().remove("domain");
            }
        }
    }
    changes
}

impl Browser {
    pub(super) fn start_handoff(&mut self, id: u64, a: &Value) {
        let token = a["token"].as_u64().unwrap_or_default();
        let started = (|| {
            let url = scope(a["url"].as_str()?)?;
            let to_web = self.servo.has(id);
            let container = if let Some(name) = self.servo.container(id) {
                name.to_owned()
            } else {
                let tab = self.tabs.get(&id)?;
                if scope(&tab.view.url().ok()?)? != url {
                    return None;
                }
                tab.container.clone()
            };
            if to_web {
                self.servo
                    .tell(id, json!({"op":"handoff","token":token,"url":url.as_str()}));
            } else {
                let proxy = self.proxy.clone();
                native::cdp(
                    &self.tabs.get(&id)?.view,
                    "Network.getCookies",
                    json!({"urls":[url.as_str()]}),
                    move |result| {
                        let rows = result.ok().map(|mut v| v["cookies"].take());
                        let _ = proxy.send_event(Cmd::Handoff(id, token, rows));
                    },
                )
                .ok()?;
            }
            self.handoffs.pending.insert(
                id,
                Transfer {
                    token,
                    container,
                    url,
                    to_web,
                    received: HashSet::new(),
                },
            );
            Some(())
        })();
        if started.is_none() {
            self.emit(json!(["handoff", id, token, false]));
        }
    }

    fn finish_handoff(&mut self, id: u64, ok: bool) {
        if let Some(t) = self.handoffs.pending.remove(&id) {
            if ok {
                let keys = self.handoffs.shared.entry(t.container).or_default();
                keys.retain(|key| !key.matches(&t.url));
                keys.extend(t.received);
            }
            self.emit(json!(["handoff", id, t.token, ok]));
        }
    }

    pub(super) fn web_session_reply(&mut self, id: u64, token: u64, result: Option<Value>) {
        let Some(t) = self
            .handoffs
            .pending
            .get_mut(&id)
            .filter(|t| t.token == token)
        else {
            return;
        };
        if t.to_web {
            return self.finish_handoff(id, result.is_some());
        }
        let Some(Value::Array(rows)) = result else {
            return self.finish_handoff(id, false);
        };
        let keys = self.handoffs.shared.entry(t.container.clone()).or_default();
        let cookies = snapshot(keys, t, &rows);
        if cookies.is_empty() {
            return self.finish_handoff(id, true);
        }
        let request =
            json!({"op":"handoff","id":id,"token":token,"url":t.url.as_str(),"cookies":cookies});
        let container = t.container.clone();
        let (folder, flags) = self.servo_start(&container);
        if self
            .servo
            .handoff(&container, &folder, flags, &self.proxy, request)
            .is_err()
        {
            self.finish_handoff(id, false);
        }
    }

    pub(super) fn session_reply(&mut self, container: &str, mut reply: Value) {
        let Some(id) = reply["id"].as_u64() else {
            return;
        };
        let Some(t) = self.handoffs.pending.get_mut(&id) else {
            return;
        };
        if t.container != container || reply["handoff"] != t.token {
            return;
        }
        if !t.to_web {
            return self.finish_handoff(id, reply["result"] == true);
        }
        let Value::Array(rows) = reply["result"].take() else {
            return self.finish_handoff(id, false);
        };
        let token = t.token;
        let keys = self
            .handoffs
            .shared
            .entry(container.to_owned())
            .or_default();
        let cookies = snapshot(keys, t, &rows);
        if cookies.is_empty() {
            return self.finish_handoff(id, true);
        }
        if !self.tabs.contains_key(&id) {
            if self.create(id, container, "").is_err() {
                return self.finish_handoff(id, false);
            }
            self.tabs.get_mut(&id).unwrap().prepared = true;
        }
        let tab = &self.tabs[&id];
        if !tab.prepared || tab.container != container {
            return self.finish_handoff(id, false);
        }
        let proxy = self.proxy.clone();
        if native::cdp(
            &tab.view,
            "Network.setCookies",
            json!({"cookies":cookies}),
            move |result| {
                let _ = proxy.send_event(Cmd::Handoff(id, token, result.ok()));
            },
        )
        .is_err()
        {
            self.finish_handoff(id, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn transfer() -> Transfer {
        Transfer {
            token: 1,
            container: "work".into(),
            url: scope("https://mail.example.test/inbox/1?private#fragment").unwrap(),
            to_web: false,
            received: HashSet::new(),
        }
    }

    #[test]
    fn scoped_handoff() {
        let mut t = transfer();
        assert_eq!(t.url.as_str(), "https://mail.example.test/inbox/1");
        assert!(scope("http://mail.example.test/").is_none());
        assert!(scope("file:///C:/test").is_none());
        let session = json!({"domain":"mail.example.test","name":"__Host-id","value":"example",
            "httpOnly":true,"secure":true,"path":"/","sameSite":"Strict","session":true,"expires":-1});
        let pref = json!({"domain":".example.test","name":"pref","value":"1","path":"/inbox","expires":2000000000});
        let mut rows = vec![session.clone(), pref.clone()];
        for (attr, value) in [
            ("domain", json!(".ample.test")),
            ("domain", json!("example.test")),
            ("path", json!("/in")),
            ("partitionKey", json!({"topLevelSite":"https://other.test"})),
            ("partitionKeyOpaque", json!(true)),
        ] {
            let mut excluded = session.clone();
            excluded[attr] = value;
            rows.push(excluded);
        }
        let copy = snapshot(&HashSet::new(), &mut t, &rows);
        assert_eq!(copy.len(), 2);
        assert_eq!(copy[0]["sameSite"], "Strict");
        assert_eq!(copy[0]["secure"], true);
        assert_eq!(copy[0]["httpOnly"], true);
        assert!(copy[0].get("expires").is_none());
        assert_eq!(copy[1]["expires"], 2000000000);
        t.to_web = true;
        let known = t.received.clone();
        let back = snapshot(&known, &mut t, &copy);
        assert_eq!(back[0]["url"], t.url.as_str());
        assert!(back[0].get("domain").is_none());
        assert_eq!(back[1]["domain"], ".example.test");
        let signed_out = snapshot(&known, &mut t, &[pref]);
        assert_eq!(signed_out[0]["name"], "__Host-id");
        assert_eq!(signed_out[0]["expires"], 1);
        t.url = scope("https://other.example.test/").unwrap();
        assert!(snapshot(&known, &mut t, &[]).is_empty());
    }
}
