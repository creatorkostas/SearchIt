//! The debug log: how fast pages load, how smoothly they run and what goes wrong, one JSON entry
//! per line. It stays on this PC and names sites without the rest of their addresses.
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs::File,
    io::Write,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

const LIMIT: u64 = 5_000_000;
/// A page that fails in a loop must not fill the disk.
const PER_MINUTE: u32 = 300;

#[derive(Default)]
struct State {
    path: PathBuf,
    file: Option<File>,
    size: u64,
    minute: u64,
    written: u32,
    /// When each page started to load, and the site it showed last.
    pages: HashMap<u64, (Option<Instant>, String)>,
}
static STATE: Mutex<Option<State>> = Mutex::new(None);
fn state() -> MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn file(root: &Path) -> PathBuf {
    root.join("debug.log")
}
fn older(path: &Path) -> PathBuf {
    path.with_extension("old.log")
}
pub fn set(on: bool, root: &Path) {
    let mut state = state();
    if on == state.is_some() {
        return;
    }
    *state = on.then(|| State {
        path: file(root),
        ..State::default()
    });
    if let Some(s) = &mut *state {
        s.write(json!({
            "start":env!("CARGO_PKG_VERSION"),
            "threads":std::thread::available_parallelism().map_or(0, usize::from),
        }));
    }
}
/// Forgets everything, together with the history.
pub fn erase(root: &Path) {
    if let Some(s) = &mut *state() {
        s.file = None;
        s.pages.clear();
    }
    let path = file(root);
    let _ = std::fs::remove_file(older(&path));
    let _ = std::fs::remove_file(path);
}
pub fn write(v: Value) {
    if let Some(s) = &mut *state() {
        s.write(v);
    }
}
/// Notes what the interface is told about a page.
pub fn see(v: &Value, servo: bool) {
    let Some(s) = &mut *state() else { return };
    let (Some(id), what) = (v[1].as_u64(), &v[2]) else {
        return;
    };
    let engine = if servo { "servo" } else { "webview" };
    // Known before the page has loaded, so that its first errors have a site too.
    if v[0] == "page"
        && let Some(url) = what["url"].as_str()
    {
        s.pages.entry(id).or_default().1 = site(url);
    }
    if v[0] == "loaded" {
        let page = s.pages.entry(id).or_default();
        page.1 = site(what.as_str().unwrap_or(""));
        let ms = page.0.take().map(|t| t.elapsed().as_millis() as u64);
        let entry = json!({"loaded":page.1,"ms":ms,"engine":engine});
        s.write(entry);
    } else if v[0] == "page" && what["loading"] == true {
        s.pages.entry(id).or_default().0 = Some(Instant::now());
    } else if v[0] == "page"
        && let Some(why) = ["broken", "switch", "needs"]
            .iter()
            .find(|k| !what[**k].is_null())
    {
        let last = s.pages.get(&id).map(|p| p.1.clone());
        let why = json!({*why:clean(what[*why].as_str().unwrap_or("")),"site":last,"engine":engine,"at":what["at"]});
        s.write(why);
    }
}
/// Notes what Servo measured or what went wrong in one of its pages.
pub fn servo(id: u64, mut v: Value) {
    let Some(s) = &mut *state() else { return };
    clean_all(&mut v);
    let site = s.pages.get(&id).map(|p| p.1.clone());
    s.write(json!({"servo":v,"site":site}));
}

impl State {
    fn write(&mut self, mut v: Value) {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = now.map_or(0, |d| d.as_millis() as u64);
        if self.minute != now / 60_000 {
            (self.minute, self.written) = (now / 60_000, 0);
        }
        self.written += 1;
        if self.written > PER_MINUTE {
            return;
        }
        if self.size > LIMIT {
            self.file = None;
            let _ = std::fs::rename(&self.path, older(&self.path));
        }
        if self.file.is_none() {
            let file = File::options().create(true).append(true).open(&self.path);
            self.file = file.ok();
            let size = self.file.as_ref().and_then(|f| f.metadata().ok());
            self.size = size.map_or(0, |m| m.len());
        }
        v["t"] = now.into();
        let line = format!("{v}\n");
        if let Some(file) = &mut self.file {
            let _ = file.write_all(line.as_bytes());
            self.size += line.len() as u64;
        }
    }
}
fn site(url: &str) -> String {
    let rest = url.split_once("://").map_or("", |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    host.rsplit('@').next().unwrap_or("").to_owned()
}
/// Cuts every address in a text down to its site, and the text to a sensible length.
pub fn clean(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("://") {
        let end = |c: char| c.is_whitespace() || "\"'`<>()[]{},".contains(c);
        let start = rest[..at].rfind(|c: char| !c.is_ascii_alphanumeric());
        let start = start.map_or(0, |i| {
            i + rest[i..].chars().next().map_or(1, char::len_utf8)
        });
        let stop = rest[at + 3..].find(end).map_or(rest.len(), |i| at + 3 + i);
        out += &rest[..start];
        out += &site(&rest[start..stop]);
        rest = &rest[stop..];
    }
    out += rest;
    out.chars().take(400).collect()
}
fn clean_all(v: &mut Value) {
    match v {
        Value::String(s) => *s = clean(s),
        Value::Array(a) => a.iter_mut().for_each(clean_all),
        Value::Object(o) => o.values_mut().for_each(clean_all),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_only_the_site_of_an_address() {
        assert_eq!(
            site("https://me:pw@a.example:8080/private?q=1"),
            "a.example:8080"
        );
        assert_eq!(site("about:blank"), "");
        assert_eq!(
            clean("é(https://a.example/x?token=1) failed at blob:https://b.example/2:1:5, then"),
            "é(a.example) failed at blob:b.example, then"
        );
        let mut v = json!({"error":["see http://c.example/secret"]});
        clean_all(&mut v);
        assert_eq!(v, json!({"error":["see c.example"]}));
        assert_eq!(clean(&"ü".repeat(900)).chars().count(), 400);
    }
}
