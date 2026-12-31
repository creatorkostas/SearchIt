//! Records page load times, one JSON entry per line.
//! The log stays on this PC and stores only site names and ports.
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
/// Notes what the interface is told about a page.
pub fn see(v: &Value) {
    let Some(s) = &mut *state() else { return };
    let (Some(id), what) = (v[1].as_u64(), &v[2]) else {
        return;
    };
    if v[0] == "loaded" {
        let page = s.pages.entry(id).or_default();
        page.1 = site(what.as_str().unwrap_or(""));
        let ms = page.0.take().map(|t| t.elapsed().as_millis() as u64);
        let entry = json!({"loaded":page.1,"ms":ms,"engine":"webview"});
        s.write(entry);
    } else if v[0] == "page" && what["loading"] == true {
        s.pages.entry(id).or_default().0 = Some(Instant::now());
    }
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
    }
}
