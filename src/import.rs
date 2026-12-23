use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};
use std::path::Path;
fn collect(v: &Value, out: &mut Vec<Value>) {
    if let Some(url) = v["url"].as_str().filter(|s| crate::web_url(s)) {
        out.push(json!([v["name"].as_str().unwrap_or(url), url]));
    }
    if let Some(nodes) = v.as_array().or_else(|| v["children"].as_array()) {
        for n in nodes {
            collect(n, out);
        }
    }
}
// Installed Zen and Helium profiles, so nobody has to look up a folder.
pub fn find() -> Vec<Value> {
    let mut out = vec![];
    for (app, base, folder, file) in [
        ("Zen", "APPDATA", "zen/Profiles", "places.sqlite"),
        (
            "Helium",
            "LOCALAPPDATA",
            "imput/Helium/User Data",
            "Bookmarks",
        ),
    ] {
        let Some(base) = std::env::var_os(base) else {
            continue;
        };
        for entry in std::fs::read_dir(Path::new(&base).join(folder))
            .into_iter()
            .flatten()
            .flatten()
        {
            if entry.path().join(file).is_file() {
                out.push(json!([
                    app,
                    entry.file_name().to_string_lossy(),
                    entry.path()
                ]));
            }
        }
    }
    out
}
pub fn read(path: &Path) -> Result<Value, String> {
    let mut bookmarks = vec![];
    let mut history = vec![];
    let zen = path.join("places.sqlite").is_file();
    if !zen {
        let bytes = std::fs::read(path.join("Bookmarks")).map_err(|e| e.to_string())?;
        let data: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        for node in data["roots"].as_object().ok_or("Missing roots")?.values() {
            collect(node, &mut bookmarks);
        }
    }
    let db = path.join(if zen { "places.sqlite" } else { "History" });
    if db.is_file() {
        let conn = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|e| e.to_string())?;
        let query = |sql: &str| -> rusqlite::Result<Vec<Value>> {
            let mut stmt = conn.prepare(sql)?;
            stmt.query_map([], |r| {
                let url: String = r.get(1)?;
                Ok(json!([
                    r.get::<_, Option<String>>(0)?
                        .unwrap_or_else(|| url.clone()),
                    url
                ]))
            })?
            .filter(|r| {
                r.as_ref()
                    .is_ok_and(|v| v[1].as_str().is_some_and(crate::web_url))
            })
            .collect()
        };
        if zen {
            bookmarks=query("SELECT b.title,p.url FROM moz_bookmarks b JOIN moz_places p ON p.id=b.fk WHERE b.type=1").map_err(|e|e.to_string())?;
        }
        history=query(if zen{"SELECT title,url FROM moz_places WHERE visit_count>0 ORDER BY last_visit_date DESC LIMIT 2000"}else{"SELECT title,url FROM urls ORDER BY last_visit_time DESC LIMIT 2000"}).map_err(|e|e.to_string())?;
    }
    Ok(json!({"bookmarks":bookmarks,"history":history}))
}

#[test]
fn import_profiles() {
    let p = std::env::temp_dir().join(format!("searchit-import-{}", std::process::id()));
    std::fs::create_dir_all(&p).unwrap();
    std::fs::write(p.join("Bookmarks"),r#"{"roots":{"bar":{"children":[{"name":"Example","url":"https://example.com/"},{"url":"javascript:test()"}]}}}"#).unwrap();
    assert_eq!(read(&p).unwrap()["bookmarks"].as_array().unwrap().len(), 1);
    let db = Connection::open(p.join("places.sqlite")).unwrap();
    db.execute_batch("CREATE TABLE moz_bookmarks(title,type,fk); CREATE TABLE moz_places(id,url,title,visit_count,last_visit_date); INSERT INTO moz_places VALUES(1,'https://example.org','Site',2,1); INSERT INTO moz_bookmarks VALUES('Zen',1,1);").unwrap();
    assert_eq!(read(&p).unwrap()["bookmarks"][0][0], "Zen");
    assert_eq!(read(&p).unwrap()["history"][0][0], "Site");
    drop(db);
    std::fs::remove_dir_all(p).unwrap();
}
