use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};
use std::path::Path;
/// Adds [title, address, folder] rows. Folder names are joined with " / ".
fn collect(v: &Value, folder: &str, out: &mut Vec<Value>) {
    if let Some(url) = v["url"].as_str().filter(|s| crate::web_url(s)) {
        out.push(json!([v["name"].as_str().unwrap_or(url), url, folder]));
    }
    for n in v["children"].as_array().into_iter().flatten() {
        if n["children"].is_array() {
            collect(n, &join(folder, n["name"].as_str().unwrap_or("")), out);
        } else {
            collect(n, folder, out);
        }
    }
}
fn join(folder: &str, name: &str) -> String {
    // The separator would otherwise create a level that never existed.
    let name = name.replace(" / ", "/");
    match (folder.is_empty(), name.trim().is_empty()) {
        (_, true) => folder.to_owned(),
        (true, _) => name,
        _ => format!("{folder} / {name}"),
    }
}
/// Opens a database another program has locked. Its newest entries may be missing.
pub fn immutable(path: &Path) -> rusqlite::Result<Connection> {
    let mut uri = url::Url::from_file_path(path)
        .map_err(|_| rusqlite::Error::InvalidPath(path.to_owned()))?;
    uri.set_query(Some("immutable=1"));
    Connection::open_with_flags(
        uri.as_str(),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )
}
// Installed browser profiles, so nobody has to look up a folder.
pub fn find() -> Vec<Value> {
    let mut out = vec![];
    for (app, base, folder, file) in [
        (
            "Chrome",
            "LOCALAPPDATA",
            "Google/Chrome/User Data",
            "Bookmarks",
        ),
        (
            "Edge",
            "LOCALAPPDATA",
            "Microsoft/Edge/User Data",
            "Bookmarks",
        ),
        (
            "Firefox",
            "APPDATA",
            "Mozilla/Firefox/Profiles",
            "places.sqlite",
        ),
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
            // Chromium only writes Bookmarks once there is one.
            if entry.path().join(file).is_file() || entry.path().join("History").is_file() {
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
    let firefox = path.join("places.sqlite").is_file();
    let db = path.join(if firefox { "places.sqlite" } else { "History" });
    if !firefox {
        let file = path.join("Bookmarks");
        if file.is_file() {
            let bytes = std::fs::read(file).map_err(|e| e.to_string())?;
            let data: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
            for (root, node) in data["roots"].as_object().ok_or("Missing roots")? {
                // The bookmarks bar is where most people keep their own top level.
                let name = node["name"].as_str().filter(|_| root != "bookmark_bar");
                collect(node, name.unwrap_or(""), &mut bookmarks);
            }
        } else if !db.is_file() {
            return Err("No browser profile found in this folder".into());
        }
    }
    if db.is_file() {
        let sql = if firefox {
            "SELECT title,url,'' FROM moz_places WHERE visit_count>0 ORDER BY last_visit_date DESC LIMIT 2000"
        } else {
            "SELECT title,url,'' FROM urls ORDER BY last_visit_time DESC LIMIT 2000"
        };
        let load = |conn: Connection| -> rusqlite::Result<(Vec<Value>, Vec<Value>)> {
            let query = |sql: &str| -> rusqlite::Result<Vec<Value>> {
                let mut stmt = conn.prepare(sql)?;
                stmt.query_map([], |r| {
                    let url: String = r.get(1)?;
                    Ok(json!([
                        r.get::<_, Option<String>>(0)?
                            .unwrap_or_else(|| url.clone()),
                        url,
                        r.get::<_, String>(2)?
                    ]))
                })?
                .filter(|r| {
                    r.as_ref()
                        .is_ok_and(|v| v[1].as_str().is_some_and(crate::web_url))
                })
                .collect()
            };
            // The walk starts below the unnamed root and its built-in folders.
            let marks = if firefox {
                query(
                    "WITH RECURSIVE f(id,path) AS (SELECT id,'' FROM moz_bookmarks WHERE parent IN (SELECT id FROM moz_bookmarks WHERE parent=0) UNION ALL SELECT b.id,CASE f.path WHEN '' THEN '' ELSE f.path||' / ' END||replace(coalesce(b.title,''),' / ','/') FROM moz_bookmarks b JOIN f ON b.parent=f.id WHERE b.type=2) SELECT b.title,p.url,coalesce(f.path,'') FROM moz_bookmarks b JOIN moz_places p ON p.id=b.fk LEFT JOIN f ON f.id=b.parent WHERE b.type=1 ORDER BY b.parent,b.position",
                )?
            } else {
                vec![]
            };
            Ok((marks, query(sql)?))
        };
        // A running browser keeps its database locked.
        let (marks, visits) = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .and_then(|c| c.busy_timeout(std::time::Duration::ZERO).map(|_| c))
            .and_then(load)
            .or_else(|_| immutable(&db).and_then(load))
            .map_err(|e| e.to_string())?;
        if firefox {
            bookmarks = marks;
        }
        history = visits.into_iter().map(|v| json!([v[0], v[1]])).collect();
    }
    Ok(json!({"bookmarks":bookmarks,"history":history}))
}

#[test]
fn import_profiles() {
    let p = std::env::temp_dir().join(format!("searchit import {}", std::process::id()));
    std::fs::create_dir_all(&p).unwrap();
    std::fs::write(p.join("Bookmarks"),r#"{"roots":{"bookmark_bar":{"name":"Bar","children":[{"name":"Example","url":"https://example.com/"},{"url":"javascript:test()"},{"name":"Work","children":[{"name":"A / B","children":[{"name":"Deep","url":"https://deep.example/"}]}]}]},"other":{"name":"Other","children":[{"name":"O","url":"https://o.example/"}]},"version":1}}"#).unwrap();
    assert_eq!(
        read(&p).unwrap()["bookmarks"],
        json!([
            ["Example", "https://example.com/", ""],
            ["Deep", "https://deep.example/", "Work / A/B"],
            ["O", "https://o.example/", "Other"]
        ])
    );
    let db = Connection::open(p.join("places.sqlite")).unwrap();
    db.execute_batch("CREATE TABLE moz_bookmarks(id INTEGER,title,type,fk,parent,position); CREATE TABLE moz_places(id,url,title,visit_count,last_visit_date); INSERT INTO moz_places VALUES(1,'https://example.org','Site',2,1); INSERT INTO moz_bookmarks VALUES(1,'',2,NULL,0,0),(2,'menu',2,NULL,1,0),(3,'Work',2,NULL,2,0),(4,'Deep',2,NULL,3,0),(5,'Zen',1,1,2,0),(6,'In',1,1,4,0);").unwrap();
    let expected = json!([
        ["Zen", "https://example.org", ""],
        ["In", "https://example.org", "Work / Deep"]
    ]);
    assert_eq!(read(&p).unwrap()["bookmarks"], expected);
    assert_eq!(read(&p).unwrap()["history"][0][0], "Site");
    // A running browser holds an exclusive lock.
    db.execute_batch("PRAGMA locking_mode=EXCLUSIVE; BEGIN EXCLUSIVE")
        .unwrap();
    assert_eq!(read(&p).unwrap()["bookmarks"], expected);
    drop(db);
    std::fs::remove_dir_all(p).unwrap();
}
