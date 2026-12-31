//! The shell sends changed fields and list splices in order. Keep the original
//! JSON fragments, so writing a complete, restartable session never rebuilds
//! the history, bookmarks and icon data as a second tree of JSON values.
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::collections::BTreeMap;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::sync::mpsc::{SyncSender, sync_channel};
use std::thread::{self, JoinHandle};

// Keep parsing, serializing and replacing session.json off the window thread.
// One bounded FIFO preserves splice order and limits memory on a slow disk.
pub struct Writer {
    queue: SyncSender<Job>,
    worker: JoinHandle<()>,
}

enum Job {
    Restore(serde_json::Value),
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
                for job in pending {
                    let result = match job {
                        Job::Restore(saved) => session.restore(saved),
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

    pub fn restore(&self, saved: serde_json::Value) -> Result<(), String> {
        self.queue
            .send(Job::Restore(saved))
            .map_err(|_| "Session writer stopped".into())
    }

    pub fn save(&self, text: String) -> Result<(), String> {
        self.queue
            .send(Job::Save(text))
            .map_err(|_| "Session writer stopped".into())
    }

    // On a shell reload the disk snapshot must include all earlier edits.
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

#[derive(Serialize)]
#[serde(untagged)]
enum Field {
    Plain(Box<RawValue>),
    Rows(Vec<Box<RawValue>>),
    Icons(IndexMap<String, Box<RawValue>>),
}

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

#[derive(Default)]
pub struct Session {
    seq: u64,
    fields: BTreeMap<String, Field>,
}

impl Session {
    // Both sides already have these large collections at startup. Sequence 1
    // remains reserved for a complete replacement after a failed write.
    fn restore(&mut self, saved: serde_json::Value) -> Result<(), String> {
        use serde_json::value::to_raw_value;
        let raw = |v| to_raw_value(v).map_err(|e| e.to_string());
        self.fields.clear();
        for key in ["history", "bookmarks"] {
            if let Some(rows) = saved[key].as_array() {
                let rows = rows.iter().map(raw).collect::<Result<_, _>>()?;
                self.fields.insert(key.into(), Field::Rows(rows));
            }
        }
        if let Some(data) = saved["icons"].as_object() {
            let mut icons = IndexMap::with_capacity(data.len());
            for (host, value) in data {
                icons.insert(host.clone(), raw(value)?);
            }
            self.fields.insert("icons".into(), Field::Icons(icons));
        }
        self.seq = 1;
        Ok(())
    }

    fn apply(&mut self, text: &str) -> Result<(), String> {
        let changes: Changes = serde_json::from_str(text).map_err(|e| e.to_string())?;
        // A newly loaded shell starts with a complete snapshot.
        if changes.seq != 1 && self.seq.checked_add(1) != Some(changes.seq) {
            return Err("Missing session update".into());
        }
        for (key, ranges) in &changes.lists {
            let len = match self.fields.get(key) {
                Some(Field::Rows(rows)) if changes.seq != 1 => rows.len(),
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
        if changes.seq == 1 {
            self.fields.clear();
        }
        for key in changes.remove {
            self.fields.remove(&key);
        }
        for (key, raw) in changes.set {
            self.fields.insert(key, Field::Plain(raw));
        }
        if let Some(changes) = changes.icons {
            let field = self
                .fields
                .entry("icons".into())
                .or_insert_with(|| Field::Icons(IndexMap::new()));
            let Field::Icons(icons) = field else {
                return Err("Invalid icon cache".into());
            };
            // Updated sites become the most recent entries in the eviction order.
            for (host, data) in changes {
                icons.shift_remove(&host);
                if let Some(data) = data {
                    icons.insert(host, data);
                }
            }
        }
        for (key, ranges) in changes.lists {
            let field = self
                .fields
                .entry(key)
                .or_insert_with(|| Field::Rows(Vec::new()));
            if !matches!(field, Field::Rows(_)) {
                *field = Field::Rows(Vec::new());
            }
            if let Field::Rows(old) = field {
                // Every index refers to the previous snapshot.
                for (start, count, rows) in ranges.into_iter().rev() {
                    old.splice(start..start + count, rows);
                }
            }
        }
        self.seq = changes.seq;
        Ok(())
    }

    pub fn update(&mut self, root: &Path, text: &str) -> Result<(), String> {
        self.apply(text)?;
        let temp = root.join("session.tmp");
        let write = || -> std::io::Result<()> {
            let mut out = BufWriter::new(std::fs::File::create(&temp)?);
            serde_json::to_writer(&mut out, &self.fields)?;
            out.flush()?;
            drop(out);
            std::fs::rename(&temp, root.join("session.json"))
        };
        write().map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ordered_edits_keep_unchanged_rows_and_reject_gaps() {
        let mut session = Session::default();
        let first = r#"{"seq":1,"set":{"active":1,"extra":false},"lists":{"tabs":[[0,0,[{"id":1},{"id":2}]]]},"remove":[]}"#;
        session.apply(first).unwrap();
        let before = serde_json::to_value(&session.fields).unwrap();
        for bad in [
            r#"{"seq":3,"set":{},"lists":{},"remove":[]}"#,
            r#"{"seq":2,"set":{},"lists":{"tabs":[[2,1,[]]]},"remove":[]}"#,
            r#"{"seq":2,"set":{},"lists":{"tabs":[[0,2,[]],[1,1,[]]]},"remove":[]}"#,
        ] {
            assert!(session.apply(bad).is_err());
            assert_eq!(serde_json::to_value(&session.fields).unwrap(), before);
        }
        session.apply(r#"{"seq":2,"set":{"active":2},"lists":{"tabs":[[0,1,[{"id":3}]]]},"remove":["extra"]}"#).unwrap();
        assert_eq!(
            serde_json::to_value(&session.fields).unwrap(),
            json!({"active":2,"tabs":[{"id":3},{"id":2}]})
        );
        session.apply(first).unwrap();
        assert_eq!(serde_json::to_value(&session.fields).unwrap(), before);
    }
}
