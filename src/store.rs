//! Download and verify a Chrome Web Store CRX3 before offering it to WebView2.
use base64::{Engine, engine::general_purpose::STANDARD};
use prost::Message;
use ring::{digest, signature};
use serde_json::{Value, json};
use spki::{SubjectPublicKeyInfoRef, der::Decode};
use std::{
    fs,
    io::{self, Cursor, Read},
    path::{Path, PathBuf},
};

#[derive(Message)]
struct Header {
    #[prost(message, repeated, tag = "2")]
    rsa: Vec<Proof>,
    #[prost(message, repeated, tag = "3")]
    ec: Vec<Proof>,
    #[prost(bytes, tag = "10000")]
    signed: Vec<u8>,
}
#[derive(Message)]
struct Proof {
    #[prost(bytes, tag = "1")]
    key: Vec<u8>,
    #[prost(bytes, tag = "2")]
    signature: Vec<u8>,
}
#[derive(Message)]
struct Signed {
    #[prost(bytes, tag = "1")]
    id: Vec<u8>,
}

// Chromium components/crx_file/crx_verifier.cc, production Web Store publisher.
const PUBLISHER: [u8; 32] = [
    0x61, 0xf7, 0xf2, 0xa6, 0xbf, 0xcf, 0x74, 0xcd, 0x0b, 0xc1, 0xfe, 0x24, 0x97, 0xcc, 0x9b, 0x04,
    0x25, 0x4c, 0x65, 0x8f, 0x79, 0xf2, 0x14, 0x53, 0x92, 0x86, 0x7e, 0xa8, 0x36, 0x63, 0x67, 0xcf,
];

pub fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| (b'a'..=b'p').contains(&b))
}

fn verify<'a>(data: &'a [u8], id: &str) -> Option<(&'a [u8], String)> {
    if !valid_id(id) || data.get(..8)? != b"Cr24\x03\0\0\0" {
        return None;
    }
    let size = u32::from_le_bytes(data.get(8..12)?.try_into().ok()?) as usize;
    if size > 1024 * 1024 {
        return None;
    }
    let header = Header::decode(data.get(12..12 + size)?).ok()?;
    let archive = &data[12 + size..];
    let signed = Signed::decode(header.signed.as_slice()).ok()?;
    let expected: Vec<_> = id
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| ((p[0] - b'a') << 4) | (p[1] - b'a'))
        .collect();
    if signed.id != expected || header.rsa.len() + header.ec.len() > 16 {
        return None;
    }
    let message = [
        b"CRX3 SignedData\0".as_slice(),
        &(header.signed.len() as u32).to_le_bytes(),
        &header.signed,
        archive,
    ]
    .concat();
    let mut developer = None;
    let mut published = false;
    for (proofs, alg) in [
        (
            header.rsa,
            &signature::RSA_PKCS1_1024_8192_SHA256_FOR_LEGACY_USE_ONLY
                as &dyn signature::VerificationAlgorithm,
        ),
        (header.ec, &signature::ECDSA_P256_SHA256_ASN1),
    ] {
        for proof in proofs {
            let hash = digest::digest(&digest::SHA256, &proof.key);
            let publisher = hash.as_ref() == PUBLISHER;
            if !publisher && hash.as_ref()[..16] != expected {
                continue;
            }
            let info = SubjectPublicKeyInfoRef::from_der(&proof.key).ok()?;
            signature::UnparsedPublicKey::new(alg, info.subject_public_key.as_bytes()?)
                .verify(&message, &proof.signature)
                .ok()?;
            if publisher {
                published = true
            } else {
                developer = Some(STANDARD.encode(proof.key))
            }
        }
    }
    published.then_some((archive, developer?))
}

fn extract(bytes: &[u8], dir: &Path) -> io::Result<()> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes))?;
    let mut remaining = 256 * 1024 * 1024u64;
    if zip.len() > 20000 {
        return Err(io::Error::other("Too many files"));
    }
    for i in 0..zip.len() {
        let mut file = zip.by_index(i)?;
        let path = file
            .enclosed_name()
            .ok_or_else(|| io::Error::other("Invalid path"))?;
        if file.is_symlink()
            || file.name().contains([':', '\\'])
            || file.name().split('/').any(|p| p.ends_with(['.', ' ']))
        {
            return Err(io::Error::other("Invalid extension file"));
        }
        if file.is_dir() || path.starts_with("_metadata") {
            continue;
        }
        let dest = dir.join(path);
        fs::create_dir_all(dest.parent().unwrap())?;
        let mut out = fs::File::create_new(dest)?;
        let count = io::copy(&mut (&mut file).take(remaining + 1), &mut out)?;
        remaining = remaining
            .checked_sub(count)
            .ok_or_else(|| io::Error::other("Extension too large"))?;
    }
    Ok(())
}

fn access(manifest: &Value) -> std::collections::BTreeSet<&str> {
    let mut permissions = required(manifest);
    for key in ["optional_permissions", "optional_host_permissions"] {
        permissions.extend(
            manifest[key]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str),
        );
    }
    permissions
}

fn required(manifest: &Value) -> std::collections::BTreeSet<&str> {
    let mut permissions = std::collections::BTreeSet::new();
    for field in [&manifest["permissions"], &manifest["host_permissions"]]
        .into_iter()
        .chain(
            manifest["content_scripts"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|s| &s["matches"]),
        )
    {
        permissions.extend(
            field
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str),
        );
    }

    permissions
}

fn version(text: &str) -> Option<[u16; 4]> {
    let mut parts = [0; 4];
    for (i, p) in text.split('.').enumerate() {
        if !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *parts.get_mut(i)? = p.parse().ok()?;
    }
    Some(parts)
}

pub fn installed(store: &Path, id: &str) -> Option<Value> {
    if !valid_id(id) {
        return None;
    }
    let bytes = fs::read(store.join(id).join("manifest.json")).ok()?;
    serde_json::from_slice(&bytes).ok()
}

const WINDOWS_SHIM: &str = include_str!("extension-windows.js");

/// Appends the window shim to the service worker in `dir`. True if the file changed.
pub fn patch(dir: &Path) -> bool {
    let Ok(raw) = fs::read(dir.join("manifest.json")) else {
        return false;
    };
    let raw = raw.strip_prefix(&[239, 187, 191]).unwrap_or(&raw);
    let Ok(manifest) = serde_json::from_slice::<Value>(raw) else {
        return false;
    };
    let Some(worker) = manifest["background"]["service_worker"].as_str() else {
        return false;
    };
    // The path comes from the extension, so it must stay inside its folder.
    let worker = Path::new(worker.trim_start_matches('/'));
    if !worker.components().all(|c| matches!(c, std::path::Component::Normal(_))) {
        return false;
    }
    let worker = dir.join(worker);
    let Ok(mut code) = fs::read_to_string(&worker) else {
        return false;
    };
    // The web store ships LF. A checkout may have given the shim CRLF, which still matches itself.
    if code.ends_with(WINDOWS_SHIM) {
        return false;
    }
    // After the extension's own code, so a "use strict" at its top keeps working.
    code.push_str("\n;\n");
    code.push_str(WINDOWS_SHIM);
    fs::write(worker, code).is_ok()
}

/// Only expose the popup declared by this extension, on its own origin.
pub fn popup(id: &str, manifest: &Value) -> Option<String> {
    if !valid_id(id) {
        return None;
    }
    let path = manifest["action"]["default_popup"]
        .as_str()
        .or_else(|| manifest["browser_action"]["default_popup"].as_str())?;
    if path.trim().is_empty() {
        return None;
    }
    let base = url::Url::parse(&format!("chrome-extension://{id}/")).ok()?;
    let url = base.join(path).ok()?;
    url.as_str().starts_with(base.as_str()).then(|| url.to_string())
}

pub struct Package {
    previous: Option<Value>,
    pub id: String,
    pub review: Value,
    dir: tempfile::TempDir,
}

impl Package {
    pub fn updating(&self) -> bool {
        self.previous.is_some()
    }

    pub fn replace(self, store: &Path) -> Result<Replacement, String> {
        let current = installed(store, &self.id).ok_or("Extension was removed")?;
        if self.previous.as_ref() != Some(&current) || self.dir.path().parent() != Some(store) {
            return Err("Extension changed during update".into());
        }
        let path = store.join(&self.id);
        let backup = store.join(format!(".backup-{}", self.id));
        fs::rename(&path, &backup).map_err(|e| e.to_string())?;
        let swap = Replacement {
            path,
            backup,
            committed: false,
        };
        fs::rename(self.dir.path(), &swap.path).map_err(|e| e.to_string())?;
        Ok(swap)
    }

    pub fn install(self) -> Result<PathBuf, String> {
        let path = self.dir.path().parent().unwrap().join(&self.id);
        if path.exists() {
            return Err("Already downloaded. Remove the installed extension first.".into());
        }
        fs::rename(self.dir.path(), &path).map_err(|e| e.to_string())?;
        Ok(path)
    }
}

// Keep the previous files until WebView2 accepts the new version.
pub struct Replacement {
    pub path: PathBuf,
    backup: PathBuf,
    committed: bool,
}
impl Replacement {
    pub fn commit(mut self) {
        self.committed = true;
        let _ = fs::remove_dir_all(&self.backup);
    }
}
impl Drop for Replacement {
    fn drop(&mut self) {
        if !self.committed {
            let _ = fs::remove_dir_all(&self.path);
            let _ = fs::rename(&self.backup, &self.path);
        }
    }
}

pub fn download(profile: &Path, id: &str, major: u64) -> Result<Package, String> {
    if !valid_id(id) {
        return Err("Invalid Chrome Web Store ID".into());
    }
    let store = profile.join("store-extensions");
    let previous = installed(&store, id);
    let current = previous
        .as_ref()
        .and_then(|v| v["version"].as_str())
        .unwrap_or("0");
    let old_version = version(current).ok_or("Invalid installed version")?;
    let url = format!(
        "https://clients2.google.com/service/update2/crx?response=redirect&prodversion={major}.0.0.0&acceptformat=crx3&x=id%3D{id}%26v%3D{current}%26installsource%3Dondemand%26uc"
    );
    fs::create_dir_all(&store).map_err(|e| e.to_string())?;

    let dir = tempfile::tempdir_in(&store).map_err(|e| e.to_string())?;
    let fetch = || {
        crate::update::curl(
            &store,
            &url,
            &[
                "--max-time",
                "90",
                "--max-filesize",
                "67108864",
                "--proto-redir",
                "=https",
            ],
        )
    };
    // Retry an interrupted receive once with a fresh connection and empty output.
    // Never append a second response to a partial CRX or skip verification.
    let data = match fetch() {
        Err(e) if e.contains("curl: (56)") => fetch()?,
        result => result?,
    };
    if data.is_empty() {
        if previous.is_some() {
            return Err("This extension is up to date.".into());
        }
        return Err("This listing is unavailable for direct installation.".into());
    }
    let (bytes, key) = verify(&data, id).ok_or("Could not verify the Chrome Web Store package.")?;
    extract(bytes, dir.path()).map_err(|e| format!("Cannot unpack extension: {e}"))?;
    let path = dir.path().join("manifest.json");
    let raw = fs::read(&path).map_err(|e| e.to_string())?;
    let mut manifest: Value =
        serde_json::from_slice(raw.strip_prefix(&[239, 187, 191]).unwrap_or(&raw))
            .map_err(|_| "Invalid extension manifest")?;
    if !manifest.is_object() || manifest["theme"].is_object() || manifest["app"].is_object() {
        return Err("Only browser extensions are supported.".into());
    }
    let new_version = manifest["version"]
        .as_str()
        .and_then(version)
        .ok_or("Invalid extension version")?;
    if new_version <= old_version {
        return Err("This extension is up to date.".into());
    }
    manifest["key"] = Value::String(key);
    fs::write(path, manifest.to_string()).map_err(|e| e.to_string())?;
    patch(dir.path());
    let permissions = access(&manifest);
    let mut name = manifest["name"].as_str().unwrap_or(id).to_string();
    if let Some(key) = name
        .strip_prefix("__MSG_")
        .and_then(|s| s.strip_suffix("__"))
    {
        for locale in ["en", manifest["default_locale"].as_str().unwrap_or("")] {
            if locale.is_empty()
                || !locale
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_')
            {
                continue;
            }
            let messages = dir
                .path()
                .join("_locales")
                .join(locale)
                .join("messages.json");
            if let Ok(raw) = fs::read(messages)
                && let Ok(v) = serde_json::from_slice::<Value>(&raw)
                && let Some(text) = v[key]["message"].as_str()
            {
                name = text.to_owned();
                break;
            }
        }
    }
    let added: Vec<_> = previous
        .as_ref()
        .map(|old| {
            permissions
                .difference(&access(old))
                .chain(required(&manifest).difference(&required(old)))
                .copied()
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect()
        })
        .unwrap_or_default();
    let review = json!({"added":added,"updating":previous.is_some(),"name":name,"id":id,"version":manifest["version"],"permissions":permissions});
    Ok(Package {
        previous,
        id: id.to_owned(),
        review,
        dir,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patches_the_service_worker_once() {
        let dir = tempfile::tempdir().unwrap();
        let manifest = dir.path().join("manifest.json");
        fs::write(&manifest, r#"{"background":{"service_worker":"b.js"}}"#).unwrap();
        fs::write(dir.path().join("b.js"), "'use strict'").unwrap();
        assert!(patch(dir.path()));
        assert!(!patch(dir.path()));
        let code = fs::read_to_string(dir.path().join("b.js")).unwrap();
        assert!(code.starts_with("'use strict'") && code.ends_with(WINDOWS_SHIM));
        fs::write(&manifest, r#"{"background":{"service_worker":"../b.js"}}"#).unwrap();
        assert!(!patch(dir.path()));
    }

    #[test]
    fn update_policy() {
        assert!(version("1.10") > version("1.9.9"));
        assert_eq!(version("2"), version("2.0.0"));
        assert_eq!(version("1.2.3.4.5"), None);
        let old = json!({"permissions":["storage"]});
        let new = json!({"permissions":["storage","tabs"],"content_scripts":[{"matches":["https://example.org/*"]}]});
        assert_eq!(
            access(&new)
                .difference(&access(&old))
                .copied()
                .collect::<Vec<_>>(),
            ["https://example.org/*", "tabs"]
        );
    }

    #[test]
    fn failed_replacement_restores_old_files() {
        let root = tempfile::tempdir().unwrap();
        let id = "a".repeat(32);
        let path = root.path().join(&id);
        fs::create_dir(&path).unwrap();
        let old = json!({"version":"1"});
        fs::write(path.join("manifest.json"), old.to_string()).unwrap();
        let package = || {
            let dir = tempfile::tempdir_in(root.path()).unwrap();
            fs::write(dir.path().join("manifest.json"), r#"{"version":"2"}"#).unwrap();
            Package {
                id: id.clone(),
                previous: Some(old.clone()),
                review: Value::Null,
                dir,
            }
        };
        drop(package().replace(root.path()).unwrap());
        assert_eq!(installed(root.path(), &id), Some(old.clone()));
        package().replace(root.path()).unwrap().commit();
        assert_eq!(installed(root.path(), &id).unwrap()["version"], "2");
        assert!(package().replace(root.path()).is_err());
    }

    #[test]
    #[ignore = "downloads a live Google Translate package, without installing it"]
    fn review_store_extension() {
        let profile = tempfile::tempdir().unwrap();
        let package = download(profile.path(), "aapbdbdomjkkjkaonfhkkikfgjllcleb", 145).unwrap();
        assert!(package.review["permissions"].is_array());
        assert!(package.dir.path().join("manifest.json").is_file());
        let id = package.id.clone();
        let dir = package.install().unwrap();
        fs::write(
            dir.join("manifest.json"),
            r#"{"version":"1.0","permissions":["storage"]}"#,
        )
        .unwrap();
        let newer = download(profile.path(), &id, 145).unwrap();
        assert!(newer.updating());
        assert!(!newer.review["added"].as_array().unwrap().is_empty());
    }
}
