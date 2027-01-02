//! The session of a desktop window, in SQLite. The shell sends changed fields and list splices in
//! order, and only the rows they name are written, however long the history is.
use indexmap::IndexMap;
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use serde::Deserialize;
use serde_json::value::{RawValue, to_raw_value};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::mpsc::{RecvTimeoutError, SyncSender, sync_channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const FILE: &str = "session.db";
/// The session of SearchIt 0.2.5 and older, kept once it is copied.
const OLD: &str = "session.old.json";
/// Lists the shell keeps across a restart, so it only sends their changes.
const KEPT: [&str; 2] = ["history", "bookmarks"];
/// Free numbers between two rows, for rows that come between them later.
const GAP: i64 = 1 << 20;
/// Site icons are about 2 KB. Pages of 4 KB hold only one of them and waste the rest.
const PAGE: i64 = 16384;
/// How long a change may stay in the -wal file, which also holds rows deleted since.
const FOLD: Duration = Duration::from_secs(1);

// Keep writing off the window thread.
// One bounded FIFO preserves splice order and limits memory on a slow disk.
pub struct Writer {
    queue: SyncSender<Job>,
    worker: JoinHandle<()>,
}

enum Job {
    Restore(Vec<String>),
    Save(String),
    Drain(SyncSender<()>),
}

impl Writer {
    pub fn start(
        root: std::path::PathBuf,
        failed: impl Fn(String) + Send + 'static,
    ) -> std::io::Result<Self> {
        let (queue, pending) = sync_channel(4);
        let worker = thread::Builder::new()
            .name("session-writer".into())
            .spawn(move || {
                let mut session = Session::default();
                loop {
                    let job = match session.fold_at {
                        Some(at) => {
                            pending.recv_timeout(at.saturating_duration_since(Instant::now()))
                        }
                        None => pending.recv().map_err(|_| RecvTimeoutError::Disconnected),
                    };
                    let job = match job {
                        Ok(job) => job,
                        Err(RecvTimeoutError::Timeout) => {
                            session.fold();
                            continue;
                        }
                        Err(RecvTimeoutError::Disconnected) => break,
                    };
                    let result = match job {
                        Job::Restore(kept) => session.restore(&root, kept),
                        Job::Save(text) => session.update(&root, &text),
                        Job::Drain(done) => {
                            let _ = done.send(());
                            continue;
                        }
                    };
                    if let Err(error) = result {
                        failed(error);
                    }
                }
            })?;
        Ok(Self { queue, worker })
    }

    /// Tells the writer which saved collections the shell was given.
    pub fn restore(&self, saved: &Value) -> Result<(), String> {
        let mut kept: Vec<String> = KEPT
            .iter()
            .filter(|k| saved[**k].is_array())
            .map(|k| k.to_string())
            .collect();
        if saved["icons"].is_object() {
            kept.push("icons".into());
        }
        self.queue
            .send(Job::Restore(kept))
            .map_err(|_| "Session writer stopped".into())
    }

    pub fn save(&self, text: String) -> Result<(), String> {
        self.queue
            .send(Job::Save(text))
            .map_err(|_| "Session writer stopped".into())
    }

    // On a shell reload the saved session must include all earlier edits.
    pub fn drain(&self) -> Result<(), String> {
        let (done, wait) = sync_channel(1);
        self.queue
            .send(Job::Drain(done))
            .map_err(|_| "Session writer stopped")?;
        wait.recv().map_err(|_| "Session writer stopped".into())
    }

    pub fn finish(self) {
        drop(self.queue);
        let _ = self.worker.join();
    }
}

/// Start, count and new rows. Every index refers to the list before the change.
type Splice = (usize, usize, Vec<Box<RawValue>>);

#[derive(Deserialize)]
struct Changes {
    seq: u64,
    set: BTreeMap<String, Box<RawValue>>,
    lists: BTreeMap<String, Vec<Splice>>,
    remove: Vec<String>,
    #[serde(default)]
    icons: Option<IndexMap<String, Option<Box<RawValue>>>>,
}

fn open(root: &Path) -> rusqlite::Result<Connection> {
    let db = Connection::open(root.join(FILE))?;
    db.busy_timeout(Duration::from_secs(1))?;
    // Cleared history must not stay readable in unused parts of the file.
    db.execute_batch("PRAGMA secure_delete=ON;")?;
    if db.query_row("PRAGMA page_size", [], |r| r.get::<_, i64>(0))? != PAGE {
        // Only possible outside WAL. If it fails, the file just stays larger.
        let _ = db.execute_batch(&format!(
            "PRAGMA journal_mode=DELETE; PRAGMA page_size={PAGE}; VACUUM;"
        ));
    }
    // A save in WAL waits for neither the disk nor a reader. A power cut can lose the last
    // second, but never damages the file.
    db.execute_batch(
        "PRAGMA journal_mode=WAL;
        PRAGMA synchronous=NORMAL;
        CREATE TABLE IF NOT EXISTS field(name TEXT PRIMARY KEY, data TEXT NOT NULL) WITHOUT ROWID;
        CREATE TABLE IF NOT EXISTS list(name TEXT, pos INTEGER, data TEXT NOT NULL, PRIMARY KEY(name,pos)) WITHOUT ROWID;
        CREATE TABLE IF NOT EXISTS icon(age INTEGER PRIMARY KEY, host TEXT NOT NULL UNIQUE, data TEXT NOT NULL);",
    )?;
    Ok(db)
}

fn read(root: &Path) -> rusqlite::Result<Value> {
    // Startup waits for this, so it leaves the setup of the file to the writer.
    // Every open connection has a -wal file. Alone, SQLite can skip the file it shares with others.
    let alone = !root.join("session.db-wal").exists();
    let db = Connection::open(root.join(FILE))?;
    db.busy_timeout(Duration::from_secs(1))?;
    if alone {
        db.execute_batch("PRAGMA locking_mode=EXCLUSIVE;")?;
    }
    let mut saved = Map::new();
    // The last table. Without it, the first start ended before anything was saved.
    if !db.table_exists(None, "icon")? {
        return Ok(Value::Object(saved));
    }
    let parse = |row: &Row| {
        serde_json::from_str::<Value>(row.get_ref(1)?.as_str()?)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))
    };
    let mut query = db.prepare("SELECT name,data FROM field")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        saved.insert(row.get(0)?, parse(row)?);
    }
    let mut query = db.prepare("SELECT name,data FROM list ORDER BY name,pos")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let name = row.get_ref(0)?.as_str()?;
        if !saved.contains_key(name) {
            saved.insert(name.into(), Value::Array(vec![]));
        }
        if let Some(Value::Array(list)) = saved.get_mut(name) {
            list.push(parse(row)?);
        }
    }
    let mut icons = Map::new();
    let mut query = db.prepare("SELECT host,data FROM icon ORDER BY age")?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        icons.insert(row.get(0)?, parse(row)?);
    }
    if !icons.is_empty() {
        saved.insert("icons".into(), icons.into());
    }
    Ok(Value::Object(saved))
}

/// The saved session. Copies the file of an older version the first time.
pub fn load(root: &Path) -> Option<Value> {
    let path = root.join(FILE);
    if path.exists() {
        match read(root) {
            Ok(saved) => {
                if saved.as_object().is_some_and(|s| !s.is_empty()) {
                    return Some(saved);
                }
            }
            Err(_) => {
                // Keep an unreadable session instead of overwriting it.
                let _ = std::fs::rename(&path, root.join("session.damaged.db"));
                let _ = std::fs::rename(
                    root.join("session.db-wal"),
                    root.join("session.damaged.db-wal"),
                );
                return None;
            }
        }
    }
    let path = root.join("session.json");
    let bytes = std::fs::read(&path).ok()?;
    let Ok(saved) = serde_json::from_slice::<Value>(&bytes) else {
        let _ = std::fs::rename(&path, path.with_extension("damaged.json"));
        return None;
    };
    // If this fails, the shell is told to send everything and the old file stays.
    if Session::default().import(root, &saved).is_ok() {
        let _ = std::fs::rename(&path, root.join(OLD));
    }
    Some(saved)
}

/// Clearing the history also has to clear the copy from before the upgrade.
pub fn forget_old(root: &Path) {
    let _ = std::fs::remove_file(root.join(OLD));
}

#[derive(Default)]
pub struct Session {
    db: Option<Connection>,
    seq: u64,
    /// The row numbers of each list, in order.
    lists: BTreeMap<String, Vec<i64>>,
    /// Collections to keep at the next change after a restart. The shell sends the others again.
    kept: Option<Vec<String>>,
    /// When to move the -wal file into the database.
    fold_at: Option<Instant>,
}

impl Session {
    fn open(&mut self, root: &Path) -> Result<(), String> {
        if self.db.is_none() {
            self.db = Some(open(root).map_err(|e| e.to_string())?);
            // A crash can have left a -wal file.
            self.fold_at = Some(Instant::now() + FOLD);
        }
        Ok(())
    }

    /// Moves the -wal file into the database and empties it. Tries again if a reader is in the way.
    fn fold(&mut self) {
        let done = self.db.as_ref().is_none_or(|db| {
            db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0)) == Ok(0)
        });
        self.fold_at = (!done).then(|| Instant::now() + FOLD);
    }

    // Both sides already have these large collections at startup. Sequence 1
    // remains reserved for a complete replacement after a failed write.
    fn restore(&mut self, root: &Path, kept: Vec<String>) -> Result<(), String> {
        // Until this has worked, only a complete session is accepted.
        self.seq = 0;
        self.lists.clear();
        self.open(root)?;
        let db = self.db.as_ref().ok_or("Session unavailable")?;
        for name in kept.iter().filter(|k| *k != "icons") {
            let rows = db
                .prepare("SELECT pos FROM list WHERE name=? ORDER BY pos")
                .and_then(|mut q| q.query_map([name], |r| r.get(0))?.collect())
                .map_err(|e| e.to_string())?;
            self.lists.insert(name.clone(), rows);
        }
        self.kept = Some(kept);
        self.seq = 1;
        Ok(())
    }

    fn import(&mut self, root: &Path, saved: &Value) -> Result<(), String> {
        let raw = |v: &Value| to_raw_value(v).map_err(|e| e.to_string());
        let mut changes = Changes {
            seq: 1,
            set: BTreeMap::new(),
            lists: BTreeMap::new(),
            remove: vec![],
            icons: None,
        };
        for (key, value) in saved.as_object().ok_or("Not a session")? {
            match value {
                Value::Array(rows) if KEPT.contains(&key.as_str()) => {
                    let rows = rows.iter().map(raw).collect::<Result<_, _>>()?;
                    changes.lists.insert(key.clone(), vec![(0, 0, rows)]);
                }
                Value::Object(icons) if key == "icons" => {
                    let icons = icons.iter().map(|(k, v)| Ok((k.clone(), Some(raw(v)?))));
                    changes.icons = Some(icons.collect::<Result<_, String>>()?);
                }
                _ => {
                    changes.set.insert(key.clone(), raw(value)?);
                }
            }
        }
        self.open(root)?;
        self.apply(changes)
    }

    fn apply(&mut self, changes: Changes) -> Result<(), String> {
        // A newly loaded shell starts with a complete snapshot.
        if changes.seq != 1 && self.seq.checked_add(1) != Some(changes.seq) {
            return Err("Missing session update".into());
        }
        for (key, ranges) in &changes.lists {
            let len = match self.lists.get(key) {
                Some(rows) if changes.seq != 1 => rows.len(),
                _ => 0,
            };
            if changes.set.contains_key(key) || changes.remove.contains(key) {
                return Err("Invalid session range".into());
            }
            let mut end = 0;
            for (start, count, _) in ranges {
                if *start < end || *start > len || *count > len - *start {
                    return Err("Invalid session range".into());
                }
                end = start + count;
            }
        }
        let seq = changes.seq;
        let history = |lists: &BTreeMap<String, Vec<i64>>| lists.get("history").map_or(0, Vec::len);
        let before = history(&self.lists);
        // After a failed write, only a complete session is accepted.
        self.seq = 0;
        self.write(changes).map_err(|e| e.to_string())?;
        self.seq = seq;
        self.kept = None;
        self.fold_at.get_or_insert_with(|| Instant::now() + FOLD);
        // Cleared history leaves the disk at once.
        if seq == 1 || history(&self.lists) < before {
            self.fold();
        }
        Ok(())
    }

    fn write(&mut self, changes: Changes) -> rusqlite::Result<()> {
        let db = self.db.as_mut().ok_or(rusqlite::Error::InvalidQuery)?;
        let lists = &mut self.lists;
        let tx = db.transaction()?;
        let kept = if changes.seq == 1 {
            lists.clear();
            Some(&[][..])
        } else {
            self.kept.as_deref()
        };
        if let Some(kept) = kept {
            tx.execute("DELETE FROM field", [])?;
            let keeps = |name: &str| kept.iter().any(|k| k == name);
            tx.execute(
                "DELETE FROM list WHERE NOT (name='history' AND ?1 OR name='bookmarks' AND ?2)",
                [keeps("history"), keeps("bookmarks")],
            )?;
            if !keeps("icons") {
                tx.execute("DELETE FROM icon", [])?;
            }
        }
        // A name can change between a plain value and a list.
        for key in changes.remove.iter().chain(changes.set.keys()) {
            if lists.remove(key).is_some() {
                tx.execute("DELETE FROM list WHERE name=?", [key])?;
            }
        }
        for key in changes.remove.iter().chain(changes.lists.keys()) {
            tx.prepare_cached("DELETE FROM field WHERE name=?")?
                .execute([key])?;
        }
        if changes.remove.iter().any(|k| k == "icons") {
            tx.execute("DELETE FROM icon", [])?;
        }
        for (key, raw) in &changes.set {
            tx.prepare_cached("INSERT OR REPLACE INTO field VALUES(?,?)")?
                .execute([key, raw.get()])?;
        }
        // Updated sites become the most recent entries in the eviction order.
        for (host, data) in changes.icons.iter().flatten() {
            tx.prepare_cached("DELETE FROM icon WHERE host=?")?
                .execute([host])?;
            if let Some(data) = data {
                tx.prepare_cached("INSERT INTO icon(host,data) VALUES(?,?)")?
                    .execute([host, data.get()])?;
            }
        }
        for (key, ranges) in changes.lists {
            let list = lists.entry(key.clone()).or_default();
            // Every index refers to the previous snapshot.
            for (start, count, rows) in ranges.into_iter().rev() {
                splice(&tx, &key, list, start, count, &rows)?;
            }
        }
        tx.commit()
    }

    pub fn update(&mut self, root: &Path, text: &str) -> Result<(), String> {
        self.open(root)?;
        self.apply(serde_json::from_str(text).map_err(|e| e.to_string())?)
    }
}

fn splice(
    tx: &Transaction,
    name: &str,
    list: &mut Vec<i64>,
    start: usize,
    count: usize,
    rows: &[Box<RawValue>],
) -> rusqlite::Result<()> {
    // Changed rows keep their number. The rest is removed or squeezed in behind them.
    let same = count.min(rows.len());
    let at = start + same;
    for pos in list.drain(at..start + count) {
        tx.prepare_cached("DELETE FROM list WHERE name=? AND pos=?")?
            .execute(params![name, pos])?;
    }
    let extra = (rows.len() - same) as i64;
    if extra > 0 {
        let ends = |list: &[i64]| {
            let before = at.checked_sub(1).map(|i| list[i]);
            (before, list.get(at).copied())
        };
        if let (Some(a), Some(b)) = ends(list)
            && b - a <= extra
        {
            renumber(tx, name, list, extra)?;
        }
        let (first, step) = match ends(list) {
            (Some(a), Some(b)) => {
                let step = (b - a) / (extra + 1);
                (a + step, step)
            }
            (Some(a), None) => (a + GAP, GAP),
            (None, Some(b)) => (b - GAP * extra, GAP),
            (None, None) => (0, GAP),
        };
        list.splice(at..at, (0..extra).map(|i| first + i * step));
    }
    for (pos, row) in list[start..].iter().zip(rows) {
        tx.prepare_cached("INSERT OR REPLACE INTO list VALUES(?,?,?)")?
            .execute(params![name, pos, row.get()])?;
    }
    Ok(())
}

/// Spreads the rows out again when there is no number left between two of them.
fn renumber(tx: &Transaction, name: &str, list: &mut [i64], room: i64) -> rusqlite::Result<()> {
    let last = tx
        .query_row("SELECT max(pos) FROM list WHERE name=?", [name], |r| {
            r.get::<_, Option<i64>>(0)
        })
        .optional()?
        .flatten()
        .unwrap_or(0);
    // All new numbers lie behind the old ones, so none is taken.
    for (i, pos) in list.iter_mut().enumerate() {
        let new = last + (i as i64 + 1) * (GAP + room);
        tx.prepare_cached("UPDATE list SET pos=? WHERE name=? AND pos=?")?
            .execute(params![new, name, *pos])?;
        *pos = new;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ordered_edits_keep_unchanged_rows_and_reject_gaps() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mut session = Session::default();
        let first = r#"{"seq":1,"set":{"active":1,"extra":false},"lists":{"tabs":[[0,0,[{"id":1},{"id":2}]]]},"remove":[]}"#;
        session.update(root, first).unwrap();
        let before = read(root).unwrap();
        assert_eq!(before, json!({"active":1,"extra":false,"tabs":[{"id":1},{"id":2}]}));
        for bad in [
            r#"{"seq":3,"set":{},"lists":{},"remove":[]}"#,
            r#"{"seq":2,"set":{},"lists":{"tabs":[[2,1,[]]]},"remove":[]}"#,
            r#"{"seq":2,"set":{},"lists":{"tabs":[[0,2,[]],[1,1,[]]]},"remove":[]}"#,
        ] {
            assert!(session.update(root, bad).is_err());
            assert_eq!(read(root).unwrap(), before);
        }
        session.update(root, r#"{"seq":2,"set":{"active":2},"lists":{"tabs":[[0,1,[{"id":3}]]]},"remove":["extra"]}"#).unwrap();
        assert_eq!(
            read(root).unwrap(),
            json!({"active":2,"tabs":[{"id":3},{"id":2}]})
        );
        session.update(root, first).unwrap();
        assert_eq!(read(root).unwrap(), before);
    }

    #[test]
    fn rows_stay_in_order_after_any_splice() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mut session = Session::default();
        session
            .update(root, r#"{"seq":1,"set":{},"lists":{"history":[[0,0,[0,1,2,3]]]},"remove":[]}"#)
            .unwrap();
        let mut expected: Vec<u64> = vec![0, 1, 2, 3];
        let mut random = 7u64;
        for seq in 2..400 {
            random = random.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let pick = |shift: u32, n: usize| (random >> shift) as usize % n;
            // Mostly the same place, which uses up the numbers between two rows.
            let start = if seq % 3 == 0 { pick(20, expected.len() + 1) } else { 1 };
            let count = pick(30, 3).min(expected.len() - start);
            let rows: Vec<u64> = (0..pick(40, 5) as u64).map(|i| seq * 10 + i).collect();
            expected.splice(start..start + count, rows.clone());
            let change = json!({"seq":seq,"set":{},"lists":{"history":[[start,count,rows]]},"remove":[]});
            session.update(root, &change.to_string()).unwrap();
            if expected.is_empty() {
                break;
            }
        }
        assert_eq!(read(root).unwrap()["history"], json!(expected));
    }

    #[test]
    fn copies_an_older_session_and_sends_only_edits_after_it() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let old = json!({"active":1,"tabs":[{"id":1}],"history":[["A","https://a.test/",1]],"bookmarks":[],"icons":{"b.test":"2","a.test":"1"}});
        std::fs::write(root.join("session.json"), old.to_string()).unwrap();
        assert_eq!(load(root).unwrap(), old);
        assert!(!root.join("session.json").exists() && root.join(OLD).exists());
        let saved = load(root).unwrap();
        assert_eq!(saved["history"], old["history"]);
        assert_eq!(saved["tabs"], old["tabs"]);
        let writer = Writer::start(root.to_owned(), |e| panic!("{e}")).unwrap();
        writer.restore(&saved).unwrap();
        writer.save(r#"{"seq":2,"set":{"active":2},"lists":{"history":[[0,0,[["B","https://b.test/",2]]]],"tabs":[[0,0,[{"id":2}]]]},"remove":[],"icons":{"a.test":null}}"#.into()).unwrap();
        writer.finish();
        assert_eq!(
            load(root).unwrap(),
            json!({"active":2,"tabs":[{"id":2}],"history":[["B","https://b.test/",2],["A","https://a.test/",1]],"icons":{"b.test":"2"}})
        );
        std::fs::write(root.join(FILE), "not a database, but long enough to look at".repeat(40)).unwrap();
        assert!(load(root).is_none());
        assert!(root.join("session.damaged.db").exists());
    }

    #[test]
    fn cleared_history_leaves_no_trace_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let found = || {
            std::fs::read_dir(root).unwrap().any(|f| {
                let bytes = std::fs::read(f.unwrap().path()).unwrap();
                bytes.windows(6).any(|w| w == b"secret")
            })
        };
        let row = |i: usize| json!([format!("secret {i}"), "x".repeat(i * 37 % 900), i]);
        let mut session = Session::default();
        let rows: Vec<_> = (0..500).map(row).collect();
        session.update(root, &json!({"seq":1,"set":{"active":1},"lists":{"history":[[0,0,rows]]},"remove":[]}).to_string()).unwrap();
        // Revisits move rows between pages.
        for i in 2..400 {
            let change = json!({"seq":i,"set":{},"lists":{"history":[[0,0,[row(i * 7)]],[i,1,[]]]},"remove":[]});
            session.update(root, &change.to_string()).unwrap();
        }
        assert!(found());
        session.update(root, r#"{"seq":400,"set":{},"lists":{"history":[[0,500,[["kept"]]]]},"remove":[]}"#).unwrap();
        assert!(session.db.is_some() && !found());
        assert_eq!(read(root).unwrap(), json!({"active":1,"history":[["kept"]]}));
    }

    #[test]
    fn opens_the_first_database_layout_and_an_unfinished_one() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join(FILE), "").unwrap();
        std::fs::write(root.join("session.json"), r#"{"active":1}"#).unwrap();
        assert_eq!(load(root).unwrap(), json!({"active":1}));
        let size = |db: &Connection| db.query_row("PRAGMA page_size", [], |r| r.get::<_, i64>(0));
        let db = Connection::open(root.join(FILE)).unwrap();
        db.execute_batch("PRAGMA journal_mode=TRUNCATE; PRAGMA page_size=4096; VACUUM;").unwrap();
        assert_eq!(size(&db), Ok(4096));
        drop(db);
        assert_eq!(load(root).unwrap(), json!({"active":1}));
        assert_eq!(size(&open(root).unwrap()), Ok(PAGE));
        assert_eq!(load(root).unwrap(), json!({"active":1}));
    }
}
