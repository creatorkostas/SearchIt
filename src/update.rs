//! Updates from the GitHub releases of the repository named in Cargo.toml.
use serde_json::{Value, json};
use std::{
    fs, io,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
};

const ASSET: &str = "SearchIt-Windows-x64.zip";

/// Debug builds only check a test server, so tests never contact GitHub.
fn api() -> Result<String, String> {
    if cfg!(debug_assertions) {
        return std::env::var("SEARCHIT_UPDATE_URL").map_err(|_| "No test update server".into());
    }
    let repo = env!("CARGO_PKG_REPOSITORY").trim_start_matches("https://github.com/");
    Ok(format!(
        "https://api.github.com/repos/{repo}/releases/latest"
    ))
}
/// Windows 10 and 11 include curl and tar, so SearchIt needs no HTTP or ZIP library.
/// Paths stay relative to `dir`: tar cannot open one with, for example, Greek letters.
fn tool(dir: &Path, name: &str, args: &[&str]) -> Result<Vec<u8>, String> {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let root = std::env::var_os("SystemRoot").ok_or("Missing SystemRoot")?;
    let out = Command::new(Path::new(&root).join("System32").join(name))
        .args(args)
        .current_dir(dir)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("{name}: {e}"))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    }
}
pub fn curl(dir: &Path, url: &str, args: &[&str]) -> Result<Vec<u8>, String> {
    let proto = if cfg!(debug_assertions) {
        "=http,https"
    } else {
        "=https"
    };
    let base = [
        "-q",
        "-fsSL",
        "--proto",
        proto,
        "--proto-redir",
        proto,
        "--connect-timeout",
        "15",
        "-A",
        "SearchIt",
    ];
    tool(dir, "curl.exe", &[&base, args, &["--", url]].concat())
}
fn version(s: &str) -> Option<[u64; 3]> {
    let parts: Result<Vec<_>, _> = s
        .strip_prefix('v')
        .unwrap_or(s)
        .split('.')
        .map(str::parse)
        .collect();
    parts.ok()?.try_into().ok()
}
/// The version and download address in a release, when it is newer than `current`.
fn newer(release: &Value, current: &str) -> Option<(String, String)> {
    let tag = release["tag_name"].as_str()?;
    if version(tag)? <= version(current)? {
        return None;
    }
    let asset = release["assets"]
        .as_array()?
        .iter()
        .find(|a| a["name"] == ASSET)?;
    Some((
        tag.trim_start_matches('v').to_owned(),
        asset["browser_download_url"].as_str()?.to_owned(),
    ))
}
fn latest() -> Result<Option<(String, String)>, String> {
    let body = curl(&folder()?, &api()?, &["--max-time", "30"])?;
    let release = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    Ok(newer(&release, env!("CARGO_PKG_VERSION")))
}
/// Moves every item in `new` into `dir` and the ones it replaces into `old`.
/// Windows allows renaming a running executable. Any failure restores `dir`.
fn swap(new: &Path, dir: &Path, old: &Path) -> io::Result<()> {
    let mut moved = Vec::new();
    let result = (|| {
        for entry in fs::read_dir(new)?.collect::<io::Result<Vec<_>>>()? {
            let name = entry.file_name();
            if dir.join(&name).exists() {
                fs::rename(dir.join(&name), old.join(&name))?;
            }
            moved.push(name.clone());
            fs::rename(new.join(&name), dir.join(&name))?;
        }
        Ok(())
    })();
    if result.is_err() {
        for name in moved.iter().rev() {
            let _ = fs::rename(dir.join(name), new.join(name));
            let _ = fs::rename(old.join(name), dir.join(name));
        }
    }
    result
}
fn folder() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok(exe.parent().ok_or("Missing folder")?.to_owned())
}
/// Held while an update folder is in use, because profiles share one installation.
fn lock() -> Result<fs::File, String> {
    let file = fs::File::create(std::env::temp_dir().join("searchit-update.lock"))
        .map_err(|e| e.to_string())?;
    file.try_lock()
        .map_err(|_| "Another SearchIt window is updating")?;
    Ok(file)
}
/// Looks for a release and removes what an earlier update left behind.
pub fn check() -> Value {
    if let (Ok(_lock), Ok(dir)) = (lock(), folder()) {
        let _ = fs::remove_dir_all(dir.join("update"));
    }
    match latest() {
        Ok(Some((version, _))) => json!({"version":version}),
        Ok(None) => json!({"current":true}),
        Err(e) if e.ends_with("404") => json!({"error":"No release has been published yet."}),
        Err(e) => json!({"error":"Could not check for updates.","detail":e}),
    }
}
/// Downloads and installs the latest release. It runs from the next start.
pub fn install() -> Value {
    let run = || {
        let _lock = lock()?;
        let (version, url) = latest()?.ok_or("No newer release")?;
        let dir = folder()?;
        // An older copy still in use can keep its folder, so each update has its own.
        let _ = fs::remove_dir_all(dir.join("update"));
        let work = dir.join("update").join(std::process::id().to_string());
        let (new, old) = (work.join("new"), work.join("old"));
        for d in [&new, &old] {
            fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        curl(&work, &url, &["--max-time", "900", "-o", ASSET])?;
        tool(&work, "tar.exe", &["-xf", ASSET, "-C", "new"])?;
        if !new.join("searchit.exe").is_file() {
            return Err("The release has no searchit.exe".to_owned());
        }
        swap(&new, &dir, &old).map_err(|e| e.to_string())?;
        crate::native::installed_version(&version);
        Ok(version)
    };
    match run() {
        Ok(version) => json!({"version":version,"ready":true}),
        Err(e) => json!({"error":"Could not install the update. Nothing was changed.","detail":e}),
    }
}
/// Starts the installed version with this window's options once this process has exited.
pub fn restart() -> io::Result<()> {
    let mut args = std::env::args().skip(1).peekable();
    if args.peek().is_some_and(|a| crate::address(a).is_some()) {
        args.next();
    }
    let mut keep = Vec::new();
    while let Some(a) = args.next() {
        if a == "--wait-pid" {
            args.next();
        } else if a != "--open" && !crate::web_url(&a) {
            keep.push(a);
        }
    }
    Command::new(std::env::current_exe()?)
        .args(keep)
        .args(["--wait-pid", &std::process::id().to_string()])
        .spawn()
        .map(drop)
}

#[test]
fn offers_only_newer_complete_releases() {
    let release =
        |tag, name| json!({"tag_name":tag,"assets":[{"name":name,"browser_download_url":"u"}]});
    let offered = |tag, name| newer(&release(tag, name), "0.9.2").is_some();
    assert!(offered("v0.10.0", ASSET) && offered("1.0.0", ASSET));
    assert!(!offered("v0.9.2", ASSET) && !offered("v0.9.1", ASSET));
    assert!(!offered("nightly", ASSET) && !offered("v1.0.0", "source.zip"));
}
#[test]
fn failed_swap_restores_the_installation() {
    let root = std::env::temp_dir().join(format!("searchit-swap-{}", std::process::id()));
    let [new, dir, old] = ["new", "dir", "old"].map(|n| root.join(n));
    for d in [&new, &dir, &old] {
        fs::create_dir_all(d).unwrap();
    }
    for name in ["a", "b"] {
        fs::write(new.join(name), "new").unwrap();
        fs::write(dir.join(name), "old").unwrap();
    }
    // A folder already at the destination makes moving "b" fail.
    fs::create_dir_all(old.join("b").join("x")).unwrap();
    assert!(swap(&new, &dir, &old).is_err());
    let read = |n: &str| fs::read_to_string(dir.join(n)).unwrap();
    assert_eq!([read("a"), read("b")], ["old", "old"]);
    fs::remove_dir_all(old.join("b")).unwrap();
    swap(&new, &dir, &old).unwrap();
    assert_eq!([read("a"), read("b")], ["new", "new"]);
    fs::remove_dir_all(root).unwrap();
}
