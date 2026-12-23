//! Reads and adds to WebView2's own saved passwords. The runtime saves and fills
//! them but offers no page or API to list, import or delete them one by one.
use rusqlite::{Connection, OpenFlags, params};
use serde_json::{Value, json};
use std::path::Path;
use windows::Win32::{Foundation::*, Security::Cryptography::*};

/// One login from an exported CSV file: address, user name, password.
type Login = (url::Url, String, String);

fn open(dir: &Path, write: bool) -> Result<Connection, String> {
    let path = dir.join("EBWebView/Default/Login Data");
    let fail = |e: rusqlite::Error| e.to_string();
    if write {
        let db =
            Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE).map_err(fail)?;
        // The runtime holds the file until its last process for this folder exits.
        db.busy_timeout(std::time::Duration::from_secs(8))
            .map_err(fail)?;
        return Ok(db);
    }
    crate::import::immutable(&path).map_err(fail)
}
/// The key that protects saved passwords, itself protected for this Windows user.
fn key(dir: &Path) -> Result<Vec<u8>, String> {
    let state = std::fs::read(dir.join("EBWebView/Local State")).map_err(|e| e.to_string())?;
    let state: Value = serde_json::from_slice(&state).map_err(|e| e.to_string())?;
    let encoded = state["os_crypt"]["encrypted_key"]
        .as_str()
        .ok_or("Missing password key")?;
    let mut bytes = vec![0u8; encoded.len()];
    let mut size = bytes.len() as u32;
    unsafe {
        CryptStringToBinaryW(
            &encoded.encode_utf16().collect::<Vec<_>>(),
            CRYPT_STRING_BASE64,
            Some(bytes.as_mut_ptr()),
            &mut size,
            None,
            None,
        )
        .map_err(|e| e.to_string())?;
        let sealed = bytes[..size as usize]
            .strip_prefix(b"DPAPI")
            .ok_or("Unknown password key")?;
        let input = CRYPT_INTEGER_BLOB {
            cbData: sealed.len() as u32,
            pbData: sealed.as_ptr().cast_mut(),
        };
        let mut out = CRYPT_INTEGER_BLOB::default();
        CryptUnprotectData(&input, None, None, None, None, 0, &mut out)
            .map_err(|e| e.to_string())?;
        let key = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(out.pbData.cast())));
        Ok(key)
    }
}
/// AES-256-GCM in the layout "v10", 12-byte nonce, text, 16-byte tag.
fn aes(key: &[u8], nonce: &mut [u8], tag: &mut [u8], data: &[u8], seal: bool) -> Option<Vec<u8>> {
    let mut out = vec![0u8; data.len()];
    let mut size = 0;
    unsafe {
        let mut handle = BCRYPT_KEY_HANDLE::default();
        BCryptGenerateSymmetricKey(BCRYPT_AES_GCM_ALG_HANDLE, &mut handle, None, key, 0)
            .ok()
            .ok()?;
        let info = BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
            cbSize: size_of::<BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO>() as u32,
            dwInfoVersion: BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION,
            pbNonce: nonce.as_mut_ptr(),
            cbNonce: nonce.len() as u32,
            pbTag: tag.as_mut_ptr(),
            cbTag: tag.len() as u32,
            ..Default::default()
        };
        let info = Some((&raw const info).cast());
        let run = if seal { BCryptEncrypt } else { BCryptDecrypt };
        let flags = BCRYPT_FLAGS(0);
        let status = run(
            handle,
            Some(data),
            info,
            None,
            Some(&mut out),
            &mut size,
            flags,
        );
        let _ = BCryptDestroyKey(handle);
        status.ok().ok()?;
    }
    Some(out)
}
fn seal(key: &[u8], text: &str) -> Option<Vec<u8>> {
    let (mut nonce, mut tag) = ([0u8; 12], [0u8; 16]);
    unsafe {
        BCryptGenRandom(None, &mut nonce, BCRYPT_USE_SYSTEM_PREFERRED_RNG)
            .ok()
            .ok()?;
    }
    let body = aes(key, &mut nonce, &mut tag, text.as_bytes(), true)?;
    Some([b"v10".as_slice(), &nonce, &body, &tag].concat())
}
fn unseal(key: &[u8], bytes: &[u8]) -> Option<String> {
    let bytes = bytes.strip_prefix(b"v10").filter(|b| b.len() >= 28)?;
    let (nonce, rest) = bytes.split_at(12);
    let (body, tag) = rest.split_at(rest.len() - 16);
    let text = aes(key, &mut nonce.to_vec(), &mut tag.to_vec(), body, false)?;
    String::from_utf8(text).ok()
}

/// Rows of [id, address, user name], without the passwords.
pub fn list(dir: &Path) -> Result<Vec<Value>, String> {
    let db = open(dir, false)?;
    let mut rows = db
        .prepare("SELECT id,origin_url,username_value FROM logins WHERE blacklisted_by_user=0 ORDER BY signon_realm,username_value")
        .map_err(|e| e.to_string())?;
    rows.query_map([], |r| {
        Ok(json!([
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?
        ]))
    })
    .and_then(Iterator::collect)
    .map_err(|e| e.to_string())
}
pub fn reveal(dir: &Path, id: i64) -> Result<String, String> {
    let sealed: Vec<u8> = open(dir, false)?
        .query_row("SELECT password_value FROM logins WHERE id=?", [id], |r| {
            r.get(0)
        })
        .map_err(|e| e.to_string())?;
    unseal(&key(dir)?, &sealed).ok_or("This password cannot be read".into())
}
/// Every page using `dir` must be closed before `forget` and `add`.
pub fn forget(dir: &Path, id: i64) -> Result<(), String> {
    open(dir, true)?
        .execute("DELETE FROM logins WHERE id=?", [id])
        .map(drop)
        .map_err(|e| e.to_string())
}
/// Adds logins and returns how many were new. Existing ones are never changed.
pub fn add(dir: &Path, logins: &[Login]) -> Result<usize, String> {
    let key = key(dir)?;
    let mut db = open(dir, true)?;
    let fail = |e: rusqlite::Error| e.to_string();
    let tx = db.transaction().map_err(fail)?;
    // Chromium counts microseconds from 1601.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_micros() as i64
        + 11_644_473_600_000_000;
    let mut added = 0;
    for (url, user, password) in logins {
        let realm = format!("{}/", url.origin().ascii_serialization());
        let sealed = seal(&key, password).ok_or("Could not encrypt a password")?;
        added += tx
            .execute(
                "INSERT INTO logins(origin_url,action_url,username_element,username_value,password_element,password_value,submit_element,signon_realm,date_created,blacklisted_by_user,scheme,password_type,times_used,form_data,display_name,icon_url,federation_url,skip_zero_click,generation_upload_status,possible_username_pairs,date_password_modified)
                 SELECT ?1,'','',?2,'',?3,'',?4,?5,0,0,0,0,x'','','','',0,0,x'',?5
                 WHERE NOT EXISTS(SELECT 1 FROM logins WHERE signon_realm=?4 AND username_value=?2 AND blacklisted_by_user=0)",
                params![url.as_str(), user, sealed, realm, now],
            )
            .map_err(fail)?;
    }
    tx.commit().map_err(fail)?;
    Ok(added)
}

fn records(text: &str) -> Vec<Vec<String>> {
    let (mut rows, mut row, mut cell, mut quoted) = (vec![], vec![], String::new(), false);
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' => quoted = !quoted,
            ',' if !quoted => row.push(std::mem::take(&mut cell)),
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            '\r' if !quoted => {}
            _ => cell.push(c),
        }
    }
    row.push(cell);
    rows.push(row);
    rows
}
/// Reads the CSV that Chrome, Edge, Firefox, Bitwarden and others export.
/// Also returns how many rows were skipped, such as logins of phone apps.
pub fn parse(text: &str) -> Result<(Vec<Login>, usize), String> {
    let mut rows = records(text).into_iter();
    let head = rows.next().unwrap_or_default();
    let column = |names: &[&str]| {
        head.iter()
            .position(|h| names.contains(&h.trim().to_ascii_lowercase().as_str()))
    };
    let (Some(url), Some(user), Some(password)) = (
        column(&["url", "login_uri"]),
        column(&["username", "login_username"]),
        column(&["password", "login_password"]),
    ) else {
        return Err(
            "This is not a password export. Expected columns named url, username and password."
                .into(),
        );
    };
    let (mut logins, mut skipped) = (vec![], 0);
    for row in rows.filter(|r| r.iter().any(|c| !c.is_empty())) {
        let cell = |i: usize| row.get(i).cloned().unwrap_or_default();
        match url::Url::parse(&cell(url)) {
            Ok(mut u) if crate::web_url(u.as_str()) && !cell(password).is_empty() => {
                u.set_query(None);
                u.set_fragment(None);
                logins.push((u, cell(user), cell(password)));
            }
            _ => skipped += 1,
        }
    }
    Ok((logins, skipped))
}

#[test]
fn reads_password_exports() {
    let (logins, skipped) = parse("\u{feff}name,url,username,password\r\nA,https://a.example/login?x=1,me,\"p,\"\"q\"\"\n2\"\r\nB,android://app,me,x\r\n").unwrap();
    assert_eq!((logins.len(), skipped), (1, 1));
    assert_eq!(logins[0].0.as_str(), "https://a.example/login");
    assert_eq!(logins[0].2, "p,\"q\"\n2");
    assert!(parse("title,link\n1,2").is_err());
}
#[test]
fn seals_and_opens() {
    let key = [7u8; 32];
    let mut sealed = seal(&key, "s3cret-π").unwrap();
    assert_eq!(unseal(&key, &sealed).unwrap(), "s3cret-π");
    *sealed.last_mut().unwrap() ^= 1;
    assert!(unseal(&key, &sealed).is_none());
}
