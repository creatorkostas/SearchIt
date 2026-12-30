//! The shell sends changed fields and list splices in order. Keep the original
//! JSON fragments, so writing a complete, restartable session never rebuilds
//! the history, bookmarks and icon data as a second tree of JSON values.
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::collections::BTreeMap;
use std::io::{BufWriter, Write};
use std::path::Path;

#[derive(Serialize)]
#[serde(untagged)]
enum Field {
    Plain(Box<RawValue>),
    Rows(Vec<Box<RawValue>>),
}

type Splice = (usize, usize, Vec<Box<RawValue>>);

#[derive(Deserialize)]
struct Changes {
    seq: u64,
    set: BTreeMap<String, Box<RawValue>>,
    lists: BTreeMap<String, Vec<Splice>>,
    remove: Vec<String>,
}

#[derive(Default)]
pub struct Session {
    seq: u64,
    fields: BTreeMap<String, Field>,
}

impl Session {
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
