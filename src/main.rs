// Opening SearchIt from Explorer must not bring up a console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod agent;
mod app_id;
#[cfg(feature = "desktop-bench")]
mod bench;
mod block;
mod block_stats;
mod resources;
mod debug;
mod edge;
mod import;
mod lists;
mod mcp;
mod native;
mod passwords;
mod record;
mod removed;
mod secure;
mod session_store;
mod store;
mod tasks;
mod unlock;
mod update;
mod window;
use mcp::{Event as Cmd, Reply};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    fs,
    path::PathBuf,
    rc::Rc,
};
use tao::{
    dpi::{LogicalPosition, LogicalSize},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    platform::windows::{IconExtWindows, WindowExtWindows},
    window::{Fullscreen, Icon, ResizeDirection, Theme, Window, WindowBuilder},
};
use wry::{
    NewWindowResponse, PageLoadEvent, Rect, WebContext, WebView, WebViewBuilder,
    WebViewBuilderExtWindows,
};

fn web_url(s: &str) -> bool {
    url::Url::parse(s).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.has_host())
}
/// Pages the desktop window opens: web pages and files on this PC, not network shares.
fn page_url(s: &str) -> bool {
    web_url(s) || s.starts_with("file:///")
}
/// The page an argument names, either as an address or as a path to a file.
fn address(arg: &str) -> Option<String> {
    if page_url(arg) {
        return Some(arg.to_owned());
    }
    let path = std::path::absolute(arg).ok().filter(|p| p.is_file())?;
    let url = url::Url::from_file_path(path).ok()?.to_string();
    page_url(&url).then_some(url)
}
/// The page to open at launch. Only the first argument may be a path, because
/// later ones can be option values that happen to match a file.
fn start_page() -> Option<String> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let first = usize::from(args.first().is_some_and(|a| a == "--open"));
    args.get(first)
        .and_then(|a| address(a))
        .or_else(|| args.into_iter().find(|a| web_url(a)))
}
fn bounds(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect {
        position: LogicalPosition::new(x, y).into(),
        size: LogicalSize::new(w.max(1.), h.max(1.)).into(),
    }
}
fn nav(v: &WebView, action: &str) -> wry::Result<()> {
    match action {
        "back" => v.go_back(),
        "forward" => v.go_forward(),
        "stop" => v.evaluate_script("window.stop()"),
        _ => v.reload(),
    }
}
fn shortcuts() -> Rc<RefCell<HashSet<String>>> {
    thread_local! {static KEYS:Rc<RefCell<HashSet<String>>>=Rc::default();}
    KEYS.with(Clone::clone)
}
fn safe_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
struct Tab {
    id: u64,
    browser_process: u32,
    view: Rc<WebView>,
    log: native::Log,
    frames: native::Frames,
    busy: native::Busy,
    /// What happened during an agent's action, such as a dialog or a blocked popup.
    notes: Vec<String>,
    /// The control an agent used last, for saved tasks.
    did: Rc<RefCell<Value>>,
    loading: bool,
    url: String,
    pending: Option<Reply>,
    wait_dom: bool,
    navigation: Option<u64>,
    container: String,
    extension: Option<String>,
    booting: Option<String>,
    boot_deadline: Option<std::time::Instant>,
    replace_blank: bool,
    queued: String,
    geometry: Option<[f64; 4]>,
    prepared: bool,
    secure: Rc<secure::Attempt>,
    /// Lets Edge filter the requests of this page while it is open.
    _filter: Option<Rc<edge::Page>>,
}
impl Tab {
    fn navigate(&mut self, url: &str) -> Result<(), String> {
        if self.extension.is_none() {
            self.queued = url.to_string();
            return Ok(());
        }
        if self.replace_blank && web_url(url) {
            self.replace_blank = false;
            return self
                .view
                .evaluate_script(&format!("location.replace({})", json!(url)))
                .map_err(|e| e.to_string());
        }
        self.view.load_url(url).map_err(|e| e.to_string())
    }
}
struct Browser {
    tabs: HashMap<u64, Tab>,
    bar: Option<WebView>,
    minimized: bool,
    session: Option<session_store::Writer>,
    startup: Option<Value>,
    window: Window,
    proxy: EventLoopProxy<Cmd>,
    root: PathBuf,
    policy: Rc<block::Policy>,
    private: bool,
    agent: bool,
    download: Option<PathBuf>,
    popup: bool,
    /// Whether the uBlock Origin extension filters instead of the built-in lists.
    ubo: bool,
    /// Keep the original profile directory, including its sign-ins and extensions.
    site: bool,
    auto_reject: bool,
    /// Settings → Labs: stop looking for banners a while after a page opened.
    brief_reject: bool,
    page_args: String,
    fingerprint: u8,
    store_checks: HashMap<PathBuf, std::time::Instant>,
    store_major: u64,
    store_generation: u64,
    store_review: Option<(u64, store::Package)>,
    dark: Option<bool>,
    smartscreen: bool,
    passwords: bool,
    /// Closed tabs that stay until their downloads finish.
    parked: Vec<Tab>,
    recording: Option<record::Recording>,
    /// Whether every filter list blocks, or only the basic ones.
    full: bool,
    /// The page folder being opened ahead of time, until the first real page takes over.
    warm: Option<(PathBuf, Rc<std::cell::RefCell<native::Warm>>)>,
}
impl Browser {
    fn folder(&self, container: &str) -> PathBuf {
        page_folder(&self.root, self.site, container)
    }
    /// The folder of a container named by the interface.
    fn profile(&self, a: &Value) -> Result<PathBuf, String> {
        let name = a["container"].as_str().filter(|s| safe_name(s));
        Ok(self.folder(name.ok_or("Invalid container")?))
    }
    /// Closes every page so the runtime releases its files, then reopens them.
    fn offline<T>(&mut self, work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        if native::downloading(None) {
            return Err("Wait until your downloads finish, then try again".into());
        }
        self.tabs.clear();
        let result = work();
        self.emit(json!(["reset"]));
        result
    }
    fn emit(&self, v: Value) {
        self.emit_ref(&v);
    }
    fn emit_ref(&self, v: &Value) {
        debug::see(v);
        if let Some(b) = &self.bar {
            let _ = b.evaluate_script(&format!("window.receive?.({v})"));
        }
    }
    fn only(&self, id: u64) {
        let size = self
            .window
            .inner_size()
            .to_logical::<f64>(self.window.scale_factor());
        for (i, t) in &self.tabs {
            if *i == id {
                let _ = t.view.set_bounds(bounds(0., 0., size.width, size.height));
            }
            let _ = t.view.set_visible(*i == id);
        }
    }
    fn create(&mut self, id: u64, container: &str, url: &str) -> Result<(), String> {
        self.create_at(id, container, url, bounds(-2., -2., 1., 1.), "")
    }
    /// `behind` is the address of the page an extension popup opens over.
    fn create_at(
        &mut self,
        id: u64,
        container: &str,
        url: &str,
        initial: Rect,
        behind: &str,
    ) -> Result<(), String> {
        if !safe_name(container) || self.tabs.contains_key(&id) {
            return Err("Invalid tab or container".into());
        }
        let dir = self.folder(container);
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        if !self.ubo {
            block::prepare();
        }
        let mut context = WebContext::new(Some(dir.clone()));
        let p = self.proxy.clone();
        let pt = p.clone();
        let pd = p.clone();
        let pp = p.clone();
        let policy = self.policy.clone();
        let popup = self.popup;
        let popup_policy = policy.clone();
        let ubo = self.ubo;
        let opener = Rc::new(RefCell::new(String::new()));
        let at = opener.clone();
        let middle = Rc::new(RefCell::new(None::<(String, std::time::Instant)>));
        let gesture = middle.clone();
        let downloads = self.download.clone();
        let agent = self.agent;
        let files = !agent && policy.allow.is_empty() && !policy.readonly;
        let mut init = include_str!("privacy.js").to_owned();
        if self.fingerprint != 0 {
            init.push_str(";\n");
            let script = include_str!("fingerprint.js");
            if self.fingerprint == 2 {
                init.push_str(&script.replace("/*strict*/false", "true"));
            } else {
                init.push_str(script);
            }
        }
        if policy.disabled.contains("animations") {
            init.push_str(";addEventListener('DOMContentLoaded',()=>{let s=document.createElement('style');s.textContent='*{animation:none!important;transition:none!important}';document.head.append(s)})");
        }
        // Agents and private or restricted sessions only make requests they asked for.
        if !agent && !self.private && !policy.readonly && policy.allow.is_empty() {
            init.push_str(";\n");
            init.push_str(include_str!("preload.js"));
        }
        if !agent {
            init.push_str(";\n");
            init.push_str(include_str!("typed.js"));
            if self.auto_reject {
                init.push_str(";\n");
                let script = include_str!("auto-reject.js");
                if self.brief_reject {
                    init.push_str(&script.replace("/*brief*/false", "true"));
                } else {
                    init.push_str(script);
                }
            }
        }
        let extension_popup = url.starts_with("chrome-extension://");
        if extension_popup {
            init.push_str(";\n");
            init.push_str(include_str!("extension-popup.js").trim());
            init.push_str(&format!("({})", json!(behind)));
        }
        let builder = WebViewBuilder::new_with_web_context(&mut context)
            .with_browser_extensions_enabled(self.site || (!agent && !self.private))
            .with_incognito(self.private)
            .with_visible(false)
            .with_focused(false)
            .with_bounds(initial)
            .with_background_color(if self.dark.unwrap_or(self.window.theme() == Theme::Dark) {
                (32, 38, 40, 255)
            } else {
                (249, 250, 250, 255)
            })
            .with_initialization_script_for_main_only(init, false)
            .with_navigation_handler(move |s| {
                policy.permits(&s)
                    || s == "about:blank"
                    || (!agent && s.starts_with("chrome-extension://"))
                    || (files && s.starts_with("file:///"))
            })
            .with_document_title_changed_handler(move |s| {
                let _ = pt.send_event(Cmd::Title(id, s));
            })
            .with_new_window_req_handler(move |s, features| {
                let unwanted = if ubo {
                    block::blocked_url(&s)
                } else {
                    block::popup(&s, &at.borrow())
                };
                if unwanted {
                    return NewWindowResponse::Deny;
                }
                // Extension windows, such as a passkey prompt. Edge keeps pages away from the
                // extension files that are not meant for them.
                if !agent && s.starts_with("chrome-extension://") {
                    return NewWindowResponse::Allow;
                }
                // Sign-in flows open sized popups and need window.opener to report back.
                if !agent && features.size.is_some() && popup_policy.permits(&s) {
                    return NewWindowResponse::Allow;
                }
                if (popup || agent) && web_url(&s) {
                    let background = middle.borrow_mut().take().is_some_and(|(url, time)| {
                        url == s && time.elapsed() < std::time::Duration::from_secs(1)
                    });
                    let _ = pp.send_event(Cmd::Popup(id, s, background));
                }
                NewWindowResponse::Deny
            })
            .with_on_page_load_handler(move |state, s| {
                opener.replace(s.clone());
                if !agent && matches!(state, PageLoadEvent::Finished) && s != "about:blank" {
                    let _ = p.send_event(Cmd::Loaded(id, None, s));
                }
            });
        let builder = if agent {
            builder
                .with_download_started_handler(move |_, path| {
                    let Some(root) = &downloads else { return false };
                    let Some(name) = path.file_name() else {
                        return false;
                    };
                    *path = root.join(format!(
                        "{}-{}",
                        std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .unwrap_or_default()
                            .as_nanos(),
                        name.to_string_lossy()
                    ));
                    true
                })
                .with_download_completed_handler(move |_, path, ok| {
                    let _ = pd.send_event(Cmd::Download(
                        id,
                        if ok {
                            path.unwrap_or_default().display().to_string()
                        } else {
                            "Failed".into()
                        },
                    ));
                })
        } else {
            builder
                .with_devtools(true)
                .with_hotkeys_zoom(true)
                .with_additional_browser_args(&self.page_args)
        };
        // A web message can only affect focus for a matching, policy-checked popup.
        let builder = if agent {
            builder
        } else {
            builder.with_ipc_handler(move |request| {
                if let Some(url) = request.body().strip_prefix("middle:")
                    && url.len() <= 65536
                    && web_url(url)
                {
                    gesture.replace(Some((url.to_owned(), std::time::Instant::now())));
                }
            })
        };
        let builder = if self.private {
            builder.with_profile_name(format!("Private{}", std::process::id()))
        } else {
            builder
        };
        // The warm page may only close once the real one keeps its process alive.
        let warm = self.warm.take();
        let builder = match warm
            .as_ref()
            .and_then(|(path, w)| (*path == dir).then(|| w.borrow().environment.clone())?)
        {
            Some(env) => builder.with_environment(env),
            None => builder,
        };
        let view = Rc::new(
            builder
                .build_as_child(&self.window)
                .map_err(|e| e.to_string())?,
        );
        if let Some((_, w)) = warm {
            w.borrow_mut().close();
        }
        native::low_memory(&view, true);
        native::color_scheme(&view, self.dark);
        if std::env::args().any(|a| a == "--light-pages") {
            native::cdp(
                &view,
                "Emulation.setEmulatedMedia",
                json!({"features":[{"name":"prefers-color-scheme","value":"light"}]}),
                |_| {},
            )
            .map_err(|e| e.to_string())?;
        }
        let own = (!agent && !self.private).then_some((dir.as_path(), !url.is_empty()));
        let filter = block::install(&view, self.policy.clone(), !self.ubo, own, url)
            .map_err(|e| e.to_string())?;
        if !self.ubo && !agent && !self.private {
            let _ = native::stop_extension(&view, &dir);
        }
        let log = native::Log::default();
        let busy = native::Busy::default();
        let attempt = Rc::new(secure::Attempt::default());
        let frames = native::watch_frames(&view).map_err(|e| e.to_string())?;
        let mut browser_process = 0;
        if !agent {
            native::keys(&view, self.proxy.clone()).map_err(|e| e.to_string())?;
            browser_process = native::watch_page(&view, id, self.proxy.clone()).map_err(|e| e.to_string())?;
            if extension_popup {
                native::watch_close(&view, id, self.proxy.clone()).map_err(|e| e.to_string())?;
            }
            native::watch_downloads(&view, id, browser_process, self.proxy.clone()).map_err(|e| e.to_string())?;
            secure::watch(&view, id, attempt.clone(), self.proxy.clone())
                .map_err(|e| e.to_string())?;
            native::protect(&view, self.smartscreen, self.passwords && !self.private)
                .map_err(|e| e.to_string())?;
        }
        let proxy = self.proxy.clone();
        // WebView2 installs extensions per profile. Re-registering the package
        // for every new tab restarts the extension and its filter initialization.
        let installed = self
            .tabs
            .values()
            .filter(|t| t.container == container)
            .filter_map(|t| t.extension.as_deref())
            .find(|id| !id.is_empty());
        if let Some(ext) = installed.filter(|_| self.ubo) {
            let _ = self.proxy.send_event(Cmd::Extension(id, ext.to_owned()));
        } else if !self.ubo {
            let open = move || {
                let _ = proxy.send_event(Cmd::Extension(id, String::new()));
            };
            match own {
                Some((profile, _)) => edge::sync(profile, false, Some(Box::new(open))),
                None => open(),
            }
        } else if native::extension(&view, &dir, move |s| {
                let _ = proxy.send_event(if agent || s.is_empty() {
                    Cmd::Extension(id, s)
                } else {
                    Cmd::WarmExtension(id, s)
                });
            })
            .is_err()
        {
            let _ = self.proxy.send_event(Cmd::Extension(id, String::new()));
        }
        self.tabs.insert(
            id,
            Tab {
                id,
                browser_process,
                view,
                log,
                frames,
                busy,
                notes: vec![],
                did: Rc::default(),
                loading: false,
                url: String::new(),
                pending: None,
                wait_dom: false,
                navigation: None,
                container: container.to_owned(),
                extension: None,
                booting: None,
                boot_deadline: None,
                replace_blank: false,
                queued: url.to_string(),
                geometry: None,
                prepared: false,
                secure: attempt,
                _filter: filter,
            },
        );
        if agent {
            self.watch(id).map_err(|e| e.to_string())?;
        } else {
            self.check_store(id);
        }
        Ok(())
    }
    /// Reports what a page does to the agent that works in it.
    fn watch(&self, id: u64) -> windows_core::Result<()> {
        let Some(t) = self.tabs.get(&id) else {
            return Ok(());
        };
        native::watch_navigation(&t.view, id, self.proxy.clone())?;
        let proxy = self.proxy.clone();
        native::observe(&t.view, t.log.clone(), t.busy.clone(), move |v| {
            let _ = proxy.send_event(Cmd::Dialog(id, v));
        })
    }
    /// Adds a step to the recording of a tab and reports it to the interface.
    fn recorded(&mut self, id: u64, step: Value) {
        let Some(r) = self.recording.as_mut().filter(|r| r.tab == id) else {
            return;
        };
        let secret = step["did"]["secret"] == true;
        let missed = step["missed"].clone();
        let steps = if missed.is_null() { r.add(step) } else { 0 };
        self.emit(json!(["record", {"steps":steps,"secret":secret,"missed":missed}]));
    }
    fn stop_recording(&mut self) {
        self.recording = None;
    }
    /// Copies a saved password once Windows confirmed the user. The interface never sees it.
    fn copy_password(&self, a: &Value, sure: bool) -> Result<(), String> {
        if !sure {
            return Err("Password not copied. Windows did not confirm it was you".into());
        }
        let secret = passwords::reveal(&self.profile(a)?, a["row"].as_i64().unwrap_or(0))?;
        // Tests must not replace what the user has on the clipboard.
        #[cfg(debug_assertions)]
        if a["test"] == true {
            self.emit(json!(["copied", secret]));
            return Ok(());
        }
        native::copy_text(self.window.hwnd(), &secret).map_err(|e| e.to_string())?;
        self.emit(json!(["copied"]));
        Ok(())
    }
    fn check_store(&mut self, id: u64) {
        if self.private || self.agent { return }
        let Some(tab) = self.tabs.get(&id) else { return };
        let dir = self.folder(&tab.container);
        if self.store_checks.get(&dir).is_some_and(|at| at.elapsed().as_secs() < 3600)
            || !dir.join("store-extensions").is_dir() { return }
        self.store_checks.insert(dir.clone(), std::time::Instant::now());
        let _ = native::store_updates(&tab.view, dir, self.store_major, None, self.proxy.clone());
    }
    fn manage_extensions(&self, a: &Value, install: Option<&std::path::Path>) -> Result<(), String> {
        if self.private || self.agent {
            return Err("Extensions require a regular WebView2 window".into());
        }
        let tab = self.tabs.get(&a["id"].as_u64().unwrap_or(0))
            .filter(|t| a["container"] == t.container)
            .ok_or("Reopen Extensions to connect to this container")?;
        native::manage_extensions(&tab.view, &self.folder(&tab.container), install, a, self.proxy.clone())
            .map_err(|e| format!("WebView2 could not manage extensions ({e})"))
    }
    /// Finishes what the interface asked for once a file is chosen.
    fn picked(&mut self, a: &Value, path: &std::path::Path) -> Result<(), String> {
        let text = || {
            let bytes = fs::read(path).map_err(|e| e.to_string())?;
            String::from_utf8(bytes).map_err(|_| "This file is not UTF-8 text".to_owned())
        };
        match a["what"].as_str().unwrap_or("") {
            "page" => {
                let url = address(&path.to_string_lossy()).ok_or("Cannot open this file")?;
                self.emit(json!(["launch", url]));
            }
            "extension" => {
                if path.file_name().is_none_or(|s| s != "manifest.json") {
                    return Err("Choose the extension’s manifest.json file".into());
                }
                self.manage_extensions(a, path.parent())?;
            }
            "bookmarks" => self.emit(json!(["bookmarks", text()?])),
            "passwords" => {
                let (logins, skipped) = passwords::parse(&text()?)?;
                let (dir, total) = (self.profile(a)?, logins.len());
                let added = self.offline(|| passwords::add(&dir, &logins))?;
                self.emit(json!(["imported", added, total - added, skipped]));
            }
            _ => {
                // The save dialog adds no extension by itself.
                let mut path = path.to_owned();
                if path.extension().is_none() {
                    path.set_extension("html");
                }
                fs::write(path, a["html"].as_str().unwrap_or("")).map_err(|e| e.to_string())?;
                self.emit(json!(["exported"]));
            }
        }
        Ok(())
    }
    fn save_local(&self, file: &str, state: &str) -> Result<(), String> {
        let path = self.root.join(file);
        let temp = path.with_extension("tmp");
        fs::write(&temp, state)
            .and_then(|_| fs::rename(temp, path))
            .map_err(|e| e.to_string())
    }

    fn ui(&mut self, s: String, desk: &mut window::Desk) -> Result<(), String> {
        if !self.private && s.starts_with(r#"{"op":"save","#) {
            let result = self.session.as_ref().ok_or("Session unavailable")?.save(s);
            if result.is_err() {
                self.emit(json!(["resync-session"]));
            }
            return result;
        }
        let a: Value = serde_json::from_str(&s).map_err(|e| e.to_string())?;
        let id = a["id"].as_u64().unwrap_or(0);
        let op = a["op"].as_str().unwrap_or("");
        if op.starts_with("agent") {
            return desk.ui(self, &a);
        }
        // A pending preview timer can fire after minimize. WebView2 needs
        // a visible frame to finish a capture, so release the request now.
        if self.minimized && op == "thumbnail" {
            self.emit(json!(["page", id, {"thumbnail":null,"token":a["token"]}]));
            return Ok(());
        }
        if op == "clear" {
            if a["history"] == true {
                block_stats::report(true);
                debug::erase(&self.root);
                session_store::forget_old(&self.root);
            }
        }
        match op {
            "resources" => self.emit(json!(["resources", resources::sample(self)])),
            "snapshots" if !self.private => {
                if a["items"].is_array() {
                    self.save_local("snapshots.json", &a["items"].to_string())?;
                } else {
                    let items = match fs::read(self.root.join("snapshots.json")) {
                        Ok(bytes) => serde_json::from_slice::<Vec<Value>>(&bytes)
                            .map_err(|_| "Could not read the saved snapshots")?,
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
                        Err(e) => return Err(e.to_string()),
                    };
                    self.emit(json!(["snapshots", items]));
                }
            }
            "wallpaper" if !self.private => {
                let path = self.root.join("wallpaper.txt");
                if let Some(data) = a["data"].as_str() {
                    if data.is_empty() {
                        if path.exists() {
                            fs::remove_file(path).map_err(|e| e.to_string())?;
                        }
                    } else if data.starts_with("data:image/jpeg;base64,") && data.len() <= 3_000_000 {
                        self.save_local("wallpaper.txt", data)?;
                    }
                } else if let Ok(data) = fs::read_to_string(path)
                    && data.starts_with("data:image/jpeg;base64,") && data.len() <= 3_000_000
                {
                    self.emit(json!(["wallpaper", data]));
                }
            }
            "memory" => self.emit(json!(["memory", resources::memory()])),
            "block-stats" => {
                self.emit(json!(["block-stats",a["token"],block_stats::report(a["reset"] == true)]));
            }
            "ready" => {
                let saved = if self.private {
                    None
                } else if cfg!(debug_assertions) && std::env::args().any(|a| a == "--test-ui") {
                    Some(json!({}))
                } else if let Some(saved) = self.startup.take() {
                    Some(saved)
                } else {
                    if let Some(writer) = &self.session {
                        writer.drain()?;
                    }
                    session_store::load(&self.root)
                };
                let mut init = json!(["init", null, self.private, self.ubo, start_page(), self.site]);
                init[1] = saved.unwrap_or_default();
                self.emit_ref(&init);
                if init[1].is_object() && let Some(writer) = &self.session {
                    writer.restore(&init[1])?;
                }
                self.window
                    .set_visible(!std::env::args().any(|a| a == "--test-ui"));
            }
            "consent" => {
                let enabled = a["enabled"] == true;
                if self.ubo != enabled {
                    self.tabs.clear();
                    self.ubo = enabled;
                }
            }
            "hidden" => {
                native::set_hidden(a["sites"].clone());
                for t in self.tabs.values() {
                    let _ = native::hide_removed(&wry::WebViewExtWindows::webview(&*t.view));
                }
            }
            // Sites the user switched blocking off for.
            "pause" => {
                let proxy = self.proxy.clone();
                let sites = a["sites"].as_array().into_iter().flatten();
                block::pause(
                    sites.filter_map(|s| s.as_str().map(String::from)).collect(),
                    // The page may only load again once the change holds.
                    move || {
                        if id > 0 {
                            let _ = proxy.send_event(Cmd::Paused(id));
                        }
                    },
                );
            }
            "lists" => {
                let proxy = self.proxy.clone();
                std::thread::spawn(move || {
                    if lists::update() == Ok(true) {
                        let _ = proxy.send_event(Cmd::Lists);
                    }
                });
            }
            "debug-file" => native::reveal(&debug::file(&self.root).to_string_lossy())?,
            "insecure" => secure::allow(a["host"].as_str().unwrap_or("")),
            "record" => {
                self.stop_recording();
                if a["on"] == true {
                    let t = self.tabs.get(&id).ok_or("Open a web page first")?;
                    let view = t.view.clone();
                    self.recording =
                        Some(record::Recording::start(view, id, self.proxy.clone())?);
                }
            }
            "record-picture" => {
                let steps = self.recording.as_mut().ok_or("Nothing is being recorded")?;
                let steps = steps.picture();
                self.emit(json!(["record", {"steps":steps}]));
            }
            "record-save" => {
                let made = self.recording.as_ref().ok_or("Nothing was recorded")?;
                made.save(a["name"].as_str().unwrap_or(""))?;
                self.stop_recording();
                self.emit(json!(["recorded", a["name"]]));
            }
            "keys" => {
                *shortcuts().borrow_mut() = a["keys"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|s| s.as_str().map(String::from))
                    .collect()
            }
            "profiles" => self.emit(json!(["profiles", import::find()])),
            "import" => self.emit(json!([
                "import",
                import::read(std::path::Path::new(a["path"].as_str().unwrap_or("")))?
            ])),
            "private" => {
                std::process::Command::new(std::env::current_exe().unwrap())
                    .arg("--private")
                    .spawn()
                    .map_err(|e| e.to_string())?;
            }
            "theme" => {
                self.dark = a["dark"].as_bool();
                for t in self.tabs.values() {
                    native::color_scheme(&t.view, self.dark);
                }
            }
            "about" => self.emit(json!([
                "about",
                {"version":env!("CARGO_PKG_VERSION"),"default":native::is_default_browser(),"exe":std::env::current_exe().unwrap_or_default()}
            ])),
            "default" => {
                native::register().map_err(|e| e.to_string())?;
                native::launch("ms-settings:defaultapps?registeredAppUser=SearchIt")?;
            }
            "store-check" => {
                for id in self.tabs.keys().copied().collect::<Vec<_>>() {
                    self.check_store(id);
                }
            }
            "prefs" => {
                self.store_major = a["major"].as_u64().filter(|n| (100..1000).contains(n)).unwrap_or(145);
                self.smartscreen = a["smartscreen"] != false;
                self.passwords = a["passwords"] != false;
                let keep = a["debug"] != false && !self.private;
                debug::set(keep, &self.root);
                secure::set(a["encrypt"] != false);
                block::set_counting(a["count"] == true);
                // Pages get their filters when they are made.
                self.full = a["full"] != false;
                let auto_reject = a["autoReject"] != false;
                let brief_reject = a["briefReject"] == true;
                let fingerprint = match a["fingerprint"].as_str() {
                    Some("off") => 0,
                    Some("strict") => 2,
                    _ => 1,
                };
                if block::set_full(self.full) || self.auto_reject != auto_reject || self.brief_reject != brief_reject || self.fingerprint != fingerprint {
                    self.fingerprint = fingerprint;
                    self.auto_reject = auto_reject;
                    self.brief_reject = brief_reject;
                    self.tabs.clear();
                }
                for t in self.tabs.values() {
                    native::protect(&t.view, self.smartscreen, self.passwords && !self.private)
                        .map_err(|e| e.to_string())?;
                }
            }
            "store-download" | "store-install" | "store-cancel" if !self.agent && !self.private => {
                self.store_generation += 1;
                let generation = self.store_generation;
                if op == "store-cancel" {
                    self.store_review = None;
                    return Ok(());
                }
                let tab = self.tabs.get(&id).ok_or("Reopen the store listing")?;
                let profile = self.folder(&tab.container);
                let key = a["extensionId"].as_str().filter(|s| store::valid_id(s))
                    .ok_or("Invalid Chrome Web Store listing")?.to_owned();
                if op == "store-download" {
                    self.store_review = None;
                    let version = a["major"].as_u64().filter(|n| (100..1000).contains(n)).unwrap_or(145);
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        let result = store::download(&profile, &key, version);
                        let _ = proxy.send_event(Cmd::Store(generation, id, key, result));
                    });
                } else if let Some((_, package)) = self.store_review.take()
                    .filter(|(owner,p)| *owner == id && p.id == key)
                {
                    if package.updating() {
                        return native::store_updates(&tab.view, profile, self.store_major, Some(package), self.proxy.clone())
                            .map_err(|e| e.to_string());
                    }
                    let path = package.install()?;
                    if let Err(e) = self.manage_extensions(&a, Some(&path)) {
                        let _ = fs::remove_dir_all(path);
                        return Err(e);
                    }
                } else {
                    return Err("Review the extension again before installing".into());
                }
            }
            "extensions" => self.manage_extensions(&a, None)?,
            "pick" => {
                let (filter, name) = match a["what"].as_str().unwrap_or("") {
                    "page" => (
                        "Web pages, PDFs and pictures|*.html;*.htm;*.xhtml;*.mhtml;*.pdf;*.svg;*.png;*.jpg;*.jpeg;*.gif;*.webp;*.avif;*.txt;*.json;*.xml;*.mp4;*.webm;*.mp3|All files|*.*",
                        None,
                    ),
                    "extension" => ("Unpacked Chrome extension|manifest.json", None),
                    "bookmarks" => ("Bookmark files|*.html;*.htm", None),
                    "passwords" => ("Password exports|*.csv", None),
                    _ => ("Bookmark file|*.html", Some("SearchIt bookmarks.html")),
                };
                let proxy = self.proxy.clone();
                #[cfg(debug_assertions)]
                if let Some(path) = a["test"].as_str().map(PathBuf::from) {
                    let _ = proxy.send_event(Cmd::Picked(a, path));
                    return Ok(());
                }
                native::pick(self.window.hwnd(), filter, name, move |path| {
                    let _ = proxy.send_event(Cmd::Picked(a, path));
                });
            }
            "logins" => {
                let rows = passwords::list(&self.profile(&a)?)?;
                self.emit(json!(["logins", rows]));
            }
            "reveal" => {
                let proxy = self.proxy.clone();
                #[cfg(debug_assertions)]
                if let Some(sure) = a["test"].as_bool() {
                    let _ = proxy.send_event(Cmd::Unlocked(a, sure));
                    return Ok(());
                }
                unlock::ask(self.window.hwnd(), move |sure| {
                    let _ = proxy.send_event(Cmd::Unlocked(a, sure));
                });
            }
            "forget" => {
                let (dir, row) = (self.profile(&a)?, a["row"].as_i64().unwrap_or(0));
                self.offline(|| passwords::forget(&dir, row))?;
            }
            "transfer" => native::steer_download(id, a["act"].as_str().unwrap_or(""))
                .map_err(|e| e.to_string())?,
            "file" => {
                let path = a["path"].as_str().unwrap_or("");
                if !std::path::Path::new(path).exists() {
                    return Err("This file was moved or deleted".into());
                }
                if a["show"] == true {
                    native::reveal(path)?;
                } else {
                    native::launch(path)?;
                }
            }
            "check" | "update" => {
                let work = if op == "check" {
                    update::check
                } else {
                    update::install
                };
                let proxy = self.proxy.clone();
                std::thread::spawn(move || {
                    let _ = proxy.send_event(Cmd::Update(work()));
                });
            }
            "restart" => {
                update::restart().map_err(|e| e.to_string())?;
                let _ = self.proxy.send_event(Cmd::Exit);
            }
            "drag" => {
                let _ = self.window.drag_window();
            }
            "resize" if !self.window.is_maximized() => {
                let edge = match a["edge"].as_str().unwrap_or("") {
                    "n" => ResizeDirection::North,
                    "s" => ResizeDirection::South,
                    "e" => ResizeDirection::East,
                    "w" => ResizeDirection::West,
                    "ne" => ResizeDirection::NorthEast,
                    "nw" => ResizeDirection::NorthWest,
                    "se" => ResizeDirection::SouthEast,
                    _ => ResizeDirection::SouthWest,
                };
                let _ = self.window.drag_resize_window(edge);
            }
            "fullscreen" => self
                .window
                .set_fullscreen((a["on"] == true).then_some(Fullscreen::Borderless(None))),
            "minimize" => self.window.set_minimized(true),
            "maximize" => self.window.set_maximized(!self.window.is_maximized()),
            "exit" => {
                let _ = self.proxy.send_event(Cmd::Exit);
            }
            "prepare" => {
                if !self.tabs.contains_key(&id) {
                    self.create(id, a["container"].as_str().unwrap_or("default"), "")?;
                    if let Some(t) = self.tabs.get_mut(&id) {
                        t.prepared = true;
                    }
                }
            }
            "discard" => {
                if self.tabs.get(&id).is_some_and(|t| t.prepared) {
                    self.tabs.remove(&id);
                }
            }
            "shape" => {
                // A toolbar overlay changed. Leave page bounds and Z order alone.
                if let Some(b) = &self.bar {
                    native::shape(b, self.window.scale_factor(), &a);
                }
            }
            "layout" => {
                let visible = a["visible"].as_array().ok_or("Missing layout")?;
                for (i, t) in &mut self.tabs {
                    if t.geometry.is_some() && !visible.iter().any(|r| r[0] == *i) {
                        t.geometry = None;
                        let _ = t.view.set_visible(false);
                        native::low_memory(&t.view, true);
                    }
                }
                for r in visible {
                    let i = r[0].as_u64().ok_or("Missing id")?;
                    let bounds_row = match r[1].as_u64() {
                        Some(index) => &a["regions"][index as usize],
                        None => &r[1],
                    };
                    let rect = [0usize, 1, 2, 3].map(|j| bounds_row[j].as_f64().unwrap_or_default());
                    if !self.tabs.contains_key(&i) {
                        let url = r[2].as_str().unwrap_or("");
                        let container = r[3].as_str().unwrap_or("default");
                        let popup = !self.agent && !self.private && safe_name(container)
                            && url.strip_prefix("chrome-extension://")
                                .and_then(|path| path.split_once('/'))
                                .and_then(|(id, _)| {
                                    let store = self.folder(container).join("store-extensions");
                                    store::popup(id, &store::installed(&store, id)?)
                                }).as_deref() == Some(url);
                        self.create_at(
                            i,
                            container,
                            if page_url(url) || popup { url } else { "" },
                            bounds(rect[0], rect[1], rect[2], rect[3]),
                            r[4].as_str().unwrap_or(""),
                        )?;
                    }
                    let t = self.tabs.get_mut(&i).ok_or("Missing tab")?;
                    if t.geometry != Some(rect) {
                        t.view
                            .set_bounds(bounds(rect[0], rect[1], rect[2], rect[3]))
                            .map_err(|e| e.to_string())?;
                    }
                    if t.prepared {
                        let url = r[2]
                            .as_str()
                            .filter(|s| page_url(s))
                            .ok_or("Invalid URL")?;
                        t.navigate(url)?;
                        t.prepared = false;
                    }
                    if t.geometry != Some(rect) {
                        if t.geometry.is_none() && (!self.minimized || desk.owns(i)) {
                            t.view.set_visible(true).map_err(|e| e.to_string())?;
                            native::low_memory(&t.view, false);
                        }
                        t.geometry = Some(rect);
                    }
                    native::raise(&t.view);
                }
                if let Some(b) = &self.bar {
                    native::raise(b);
                    if a["shaped"] != true {
                        native::shape(b, self.window.scale_factor(), &a);
                    }
                }
            }
            "drop" => {
                if let Some(t) = self.tabs.remove(&id)
                    && native::downloading(Some(id))
                {
                    let _ = t.view.set_visible(false);
                    let _ = t.view.load_url("about:blank");
                    self.parked.push(t);
                }
            }
            "focus" => {
                if let Some(b) = &self.bar {
                    let _ = b.focus();
                }
            }
            _ => {
                if let Some(t) = self.tabs.get_mut(&id) {
                    if op == "suspend" {
                        // The layout may have shown the page since the shell asked.
                        if (t.geometry.is_none() || self.minimized)
                            && !desk.owns(id)
                            && !native::downloading(Some(id))
                        {
                            native::suspend_hidden(&t.view);
                        }
                        return Ok(());
                    }
                    // A paused page cannot answer.
                    native::resume(&t.view);
                    match op {
                        "open" => t.secure.aim(a["url"].as_str().unwrap_or("")),
                        "back" | "forward" | "reload" | "stop" => drop(t.secure.give_up()),
                        _ => {}
                    }
                    match op {
                        "tab-search" => {
                            let token = a["token"].clone();
                            let script = format!("{}({},{})", include_str!("tab-search.js").trim(), a["query"], a["jump"] == true);
                            let proxy = self.proxy.clone();
                            native::cdp(&t.view, "Runtime.evaluate", json!({"expression":script,"returnByValue":true}), move |r| {
                                let result = r.ok().map(|mut v| v["result"]["value"].take());
                                let _ = proxy.send_event(Cmd::Page(id, json!({"tabSearch":result,"token":token})));
                            }).map_err(|e| e.to_string())?;
                        }
                        "thumbnail" => {
                            let proxy = self.proxy.clone();
                            let token = a["token"].clone();
                            // A scaled CDP clip temporarily shrinks WebView2's live
                            // surface. Capture at native size and resize in the shell.
                            let params = json!({"format":"jpeg","quality":65,"captureBeyondViewport":false});
                            let capture = native::cdp(&t.view, "Page.captureScreenshot", params, move |r| {
                                let data = r.ok().map(|mut v| v["data"].take())
                                    .filter(|v| v.as_str().is_some_and(|s| s.len() <= 4_000_000));
                                let _ = proxy.send_event(Cmd::Page(id, json!({"thumbnail":data,"token":token})));
                            });
                            if capture.is_err() {
                                self.emit(json!(["page", id, {"thumbnail":null,"token":a["token"]}]));
                            }
                        }
                        "open" => {
                            let url = a["url"].as_str().unwrap_or("");
                            if page_url(url) {
                                t.navigate(url)?;
                                self.recorded(id, json!({"action":"open","url":url}));
                            }
                        }
                        "back" | "forward" | "reload" | "stop" => {
                            let _ = nav(&t.view, op);
                            if op != "stop" {
                                self.recorded(id, json!({"action":op}));
                            }
                        }
                        // The encrypted site does not answer.
                        "slow" => {
                            if let Some(url) = t.secure.give_up() {
                                let _ = nav(&t.view, "stop");
                                let _ = self.proxy.send_event(Cmd::Insecure(id, url, false));
                            }
                        }
                        "find" => {
                            let _ = t.view.focus();
                            native::find(&t.view).map_err(|e| e.to_string())?;
                        }
                        "print" => native::print(&t.view).map_err(|e| e.to_string())?,
                        // Answers now, and again when the size changes or the reader closes.
                        "reader" => {
                            let _ = t.view.focus();
                            let proxy = self.proxy.clone();
                            let script = format!("({})({a})", include_str!("reader.js").trim());
                            native::cdp(
                                &t.view,
                                "Runtime.evaluate",
                                json!({"expression":script,"awaitPromise":true,"returnByValue":true}),
                                move |r| {
                                    let now = r.map(|r| r["result"]["value"].clone());
                                    let _ = proxy.send_event(Cmd::Page(id, json!({"reader":now.unwrap_or_default()})));
                                },
                            )
                            .map_err(|e| e.to_string())?;
                        }
                        "page" => {
                            let _ = t.view.focus();
                        }
                        "mute" => native::toggle_mute(&t.view),
                        // A page that cannot answer, or holds typed text, stays awake.
                        "sleep" => {
                            let proxy = self.proxy.clone();
                            let token = a["token"].clone();
                            let script = format!("{}({},false)", include_str!("sleep.js").trim(), a["url"]);
                            native::run_all(
                                &t.view,
                                &t.frames,
                                |slot| if slot == 0 { script.clone() } else { "!!window.__searchitTyped?.()".into() },
                                move |all| {
                                    let safe = all.iter().skip(1).all(|(_, v)| *v == false);
                                    let position = safe.then_some(&all[0].1);
                                    let _ = proxy.send_event(Cmd::Idle(id, json!({"token":token,"position":position})));
                                },
                            )?;
                        }
                        "resume" => {
                            let script = format!("{}({a})", include_str!("resume.js").trim());
                            t.view.evaluate_script(&script).map_err(|e| e.to_string())?;
                        }
                        "zap" => {
                            let _ = t.view.focus();
                            let proxy = self.proxy.clone();
                            native::cdp(
                                &t.view,
                                "Runtime.evaluate",
                                json!({"expression":include_str!("zap.js"),"awaitPromise":true,"returnByValue":true}),
                                move |r| {
                                    let found = r.map(|r| r["result"]["value"].clone());
                                    let _ = proxy.send_event(Cmd::Page(id, json!({"zap":found.unwrap_or_default()})));
                                },
                            )
                            .map_err(|e| e.to_string())?;
                        }
                        "rate" => {
                            let rate = a["rate"].as_f64().unwrap_or(1.).clamp(0.25, 4.);
                            let script = format!("{}({rate})", include_str!("video.js").trim_end());
                            let silent = a["silent"] == true;
                            let proxy = self.proxy.clone();
                            native::run_all(&t.view, &t.frames, |_| script.clone(), move |all| {
                                if silent { return; }
                                let found: u64 = all.iter().filter_map(|(_, n)| n.as_u64()).sum();
                                let _ = proxy.send_event(Cmd::Page(id, json!({"rate":rate,"videos":found})));
                            })?;
                        }
                        // The page may add its video a little later.
                        // The small window follows the video of the tab the user left.
                        "mini" => {
                            let script = if a["on"] == true {
                                "(()=>{const v=[...document.querySelectorAll('video')].find(v=>!v.paused&&!v.muted&&v.videoWidth);if(v&&!document.pictureInPictureElement)v.requestPictureInPicture().catch(()=>{})})()"
                            } else {
                                "document.pictureInPictureElement&&document.exitPictureInPicture()"
                            };
                            native::cdp(&t.view, "Runtime.evaluate", json!({"expression":script,"userGesture":true}), |_| {})
                                .map_err(|e| e.to_string())?;
                        }
                        "clear" => {
                            let proxy = self.proxy.clone();
                            native::clear_data(&t.view, &a, move |ok| {
                                let _ = proxy.send_event(Cmd::Page(id, json!({"cleared":ok})));
                            })
                            .map_err(|e| e.to_string())?;
                        }
                        "zoom" => {
                            let factor = a["factor"].as_f64().unwrap_or(1.).clamp(0.25, 5.);
                            t.view.zoom(factor).map_err(|e| e.to_string())?;
                        }
                        "tools" => native::dev_tools(&t.view).map_err(|e| e.to_string())?,
                        "sites" => {
                            native::sites(&t.view, self.proxy.clone()).map_err(|e| e.to_string())?
                        }
                        "permit" => {
                            let (view, proxy) = (t.view.clone(), self.proxy.clone());
                            native::permit(
                                &t.view,
                                a["kind"].as_i64().unwrap_or(0) as i32,
                                a["origin"].as_str().unwrap_or(""),
                                a["state"].as_i64().unwrap_or(0) as i32,
                                move || drop(native::sites(&view, proxy)),
                            )
                            .map_err(|e| e.to_string())?;
                        }
                        "ubo" => {
                            let ext = t.extension.as_deref().filter(|s| !s.is_empty()).ok_or(
                                "uBlock Origin unavailable. Run scripts/get-ubo.ps1 and restart.",
                            )?;
                            t.view
                                .load_url(&format!("chrome-extension://{ext}/dashboard.html"))
                                .map_err(|e| e.to_string())?;
                        }
                        "pip" => {
                            native::cdp(&t.view,"Runtime.evaluate",json!({"expression":"document.pictureInPictureElement ? document.exitPictureInPicture() : document.querySelector('video')?.requestPictureInPicture()","userGesture":true}),|_|{}).map_err(|e|e.to_string())?;
                        }
                        _ => {}
                    }
                }
            }
        }
        Ok(())
    }
}
// wry's defaults switch SmartScreen off and let sites play sound at once. Back and Forward reuse
// the last page as it was. WebView2 would drop that, and its caches, whenever another window
// becomes active, because it then acts as if memory ran out. The size limits both the cached files
// and the compiled scripts, which otherwise grow to several hundred megabytes each.
const PAGE_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msWebView2SimulateMemoryPressureWhenInactive --enable-features=BackForwardCache,BackForwardCacheSize:cache_size/1/foreground_cache_size/1 --autoplay-policy=document-user-activation-required --disk-cache-size=134217728";
fn page_folder(root: &std::path::Path, site: bool, container: &str) -> PathBuf {
    root.join(format!(
        "{}-{container}",
        if site { "site" } else { "native" }
    ))
}
fn main() {
    app_id::set();
    // The installer calls these to list SearchIt among the browsers and to remove it.
    match std::env::args().nth(1).as_deref() {
        Some("--register") => std::process::exit(native::register().is_err().into()),
        Some("--unregister") => return native::unregister(),
        _ => native::announce(),
    }
    if let Err(e) = run() {
        eprintln!("SearchIt: {e}");
        if !std::env::args().any(|a| a == "--mcp") {
            native::alert(&format!(
                "SearchIt could not start.\n\n{e}\n\nCheck that the Microsoft Edge WebView2 Runtime is installed."
            ));
        }
        std::process::exit(1);
    }
}
fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1).collect::<Vec<_>>();
    // Windows passes links as --open "address". Nothing in a link may become an option.
    if args.first().is_some_and(|a| a == "--open") {
        args.truncate(2);
    }
    let flag = |k: &str| args.iter().any(|a| a == k);
    for key in [
        "--allow",
        "--profile",
        "--uploads",
        "--downloads",
        "--max-tabs",
        "--idle",
        "--disable",
        "--wait-pid",
    ] {
        if args.iter().enumerate().any(|(i, k)| {
            k == key
                && args
                    .get(i + 1)
                    .is_none_or(|v| v.trim().is_empty() || v.starts_with("--"))
        }) {
            return Err(format!("Missing value for {key}").into());
        }
    }
    let opt = |k: &str| args.windows(2).find(|a| a[0] == k).map(|a| a[1].clone());
    if let Some(pid) = opt("--wait-pid") {
        native::wait_for_exit(pid.parse()?);
    }
    let agent = flag("--mcp");
    let test_port = if cfg!(debug_assertions) {
        opt("--test-ui").and_then(|s| s.parse::<u16>().ok())
    } else {
        None
    };
    let benchmark = cfg!(feature = "desktop-bench") && flag("--desktop-youtube") && !agent;
    if agent && flag("--window") {
        let profile = opt("--profile").unwrap_or("default".into());
        if !safe_name(&profile) {
            return Err("Use a simple profile name".into());
        }
        let home = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("No profile folder")?);
        let root = home.join("SearchIt").join(format!("Desktop-{profile}"));
        let link = mcp::Link::Far(RefCell::new(window::Client::new(root)));
        mcp::serve(link, opt("--idle").unwrap_or("0".into()).parse()?);
        return Ok(());
    }
    let profile = if benchmark && !flag("--profile") {
        Some(format!(
            "Perf{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_millis()
        ))
    } else {
        opt("--profile")
    };
    if profile.as_deref().is_some_and(|s| !safe_name(s)) {
        return Err("Use a simple profile name".into());
    }
    let private = flag("--private") || (agent && profile.is_none());
    let events = EventLoopBuilder::<Cmd>::with_user_event().build();
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("Missing LOCALAPPDATA")?)
        .join("SearchIt");
    let root = base.join(format!(
        "{}-{}",
        if agent {
            "Agent"
        } else if private {
            "Private"
        } else {
            "Desktop"
        },
        profile.as_deref().unwrap_or("default")
    ));
    fs::create_dir_all(&root)?;
    // Two windows on one profile would overwrite each other's session.
    if !agent && !private {
        let name = format!("SearchIt-{}", profile.as_deref().unwrap_or("default"));
        if let Some(url) = start_page() {
            fs::write(root.join(format!("open-{}.txt", std::process::id())), url)?;
        }
        let proxy = events.create_proxy();
        if !native::first_instance(&name, move || {
            let _ = proxy.send_event(Cmd::Launch);
        })? {
            return Ok(());
        }
        // This process receives its own address through "init".
        let _ = fs::remove_file(root.join(format!("open-{}.txt", std::process::id())));
    }
    // Read the session while this thread makes the window.
    let session = (!agent && !private).then(|| {
        let root = root.clone();
        std::thread::spawn(move || session_store::load(&root))
    });
    let window = WindowBuilder::new()
        .with_title(if private {
            "SearchIt · Private"
        } else {
            "SearchIt"
        })
        .with_inner_size(LogicalSize::new(1280., 820.))
        .with_min_inner_size(LogicalSize::new(640., 440.))
        .with_window_icon(Icon::from_resource(1, None).ok())
        .with_decorations(agent)
        // The interface shows the window once it can draw, avoiding a blank flash.
        .with_visible(false)
        .build(&events)?;
    let csv = |key: &str| {
        opt(key)
            .unwrap_or_default()
            .split(',')
            .filter(|s| !s.is_empty())
            .map(|s| s.trim().to_ascii_lowercase())
            .collect()
    };
    let policy = Rc::new(block::Policy {
        allow: csv("--allow"),
        disabled: {
            let mut types: HashSet<String> = csv("--disable");
            if flag("--fast") {
                types.extend(["images", "fonts", "media", "animations"].map(String::from));
            }
            types
        },
        readonly: flag("--read-only"),
    });
    if flag("--allow") && policy.allow.is_empty() {
        return Err("Empty host allowlist".into());
    }
    let proxy = events.create_proxy();
    let saved = match session.map(|s| s.join()) {
        Some(Err(_)) => return Err("Could not read the session".into()),
        saved => saved.and_then(Result::ok).flatten(),
    };
    // The built-in lists replaced the extension as the default. A profile from before that has no
    // "full" setting and moves over once. It keeps the folder that holds its sign-ins.
    let had = |k: &str| saved.as_ref().is_some_and(|s| s[k] == true);
    // Settings → Labs. The browser processes only read these when they start.
    let software = saved.as_ref().is_some_and(|s| s["interfaceGpu"] == false);
    let mut page_args = PAGE_ARGS.to_owned();
    if saved.as_ref().is_some_and(|s| s["sharedSites"] == true) {
        page_args.push_str(" --process-per-site");
    }
    let ubo = flag("--ubo")
        || test_port.is_some()
        || !agent
            && !private
            && !flag("--no-ubo")
            && had("extension")
            && saved.as_ref().is_some_and(|s| !s["full"].is_null());
    if !ubo && !agent {
        block::set_full(saved.as_ref().is_none_or(|s| s["full"] != false));
        block::prepare();
    }
    // Older uBlock profiles predate the site flag. Both directories now support extensions.
    let site = if !agent && !private && saved.as_ref().is_some_and(|s| s["site"].is_boolean()) {
        had("site")
    } else {
        ubo || !agent && !private && had("extension")
    };
    let warm = if agent || private || test_port.is_some() {
        None
    } else {
        // The page the interface will ask for first. A wrong guess only costs the head start.
        let saved = saved.as_ref().unwrap_or(&Value::Null);
        let container = saved["tabs"]
            .as_array()
            .and_then(|tabs| tabs.iter().find(|t| t["id"] == saved["active"]))
            .and_then(|t| t["container"].as_str())
            .filter(|s| safe_name(s))
            .unwrap_or("default");
        let dir = page_folder(&root, site, container);
        native::warm(window.hwnd(), &dir, &page_args, true)
            .ok()
            .map(|w| (dir, w))
    };
    let bar = if agent {
        None
    } else {
        let mut context = WebContext::new(Some(root.join("shell")));
        let p = proxy.clone();
        let b = WebViewBuilder::new_with_web_context(&mut context)
            // This environment only draws our own HTML. It needs no network process or downloaded
            // components.
            .with_additional_browser_args(format!(
                "--disable-features=msWebOOUI,msPdfOOUI --enable-features=NetworkServiceInProcess2 --disable-component-update --disable-background-networking{}",
                if software { " --disable-gpu" } else { "" }
            ))
            .with_background_color(if window.theme() == Theme::Dark {
                (32, 38, 40, 255)
            } else {
                (226, 234, 233, 255)
            })
            .with_html({
                let html = include_str!("bar.html").replace("/* desktop-tools */", include_str!("desktop-tools.js"));
                #[cfg(feature = "desktop-bench")]
                let html = if benchmark {
                    format!(
                        "{html}<script>const QUICK={};{}</script>",
                        flag("--quick"),
                        include_str!("../tests/desktop-youtube.js")
                    )
                } else {
                    html
                };
                #[cfg(debug_assertions)]
                if let Some(port) = test_port {
                    let extra = format!(
                        "<script>const TEST_PORT={port};{}</script>",
                        include_str!("../tests/desktop.js")
                    );
                    html + &extra
                } else {
                    html
                }
                #[cfg(not(debug_assertions))]
                {
                    html
                }
            })
            .with_navigation_handler(|s| s.starts_with("data:text/html;charset=utf-8;base64,"))
            .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
            .with_ipc_handler(move |r| {
                let _ = p.send_event(Cmd::Bar(r.into_body()));
            })
            .build_as_child(&window)?;
        native::keys(&b, proxy.clone())?;
        Some(b)
    };
    let download = opt("--downloads").map(std::path::absolute).transpose()?;
    if let Some(dir) = &download {
        fs::create_dir_all(dir)?;
    }
    let mut app = Browser {
        tabs: HashMap::new(),
        bar,
        minimized: false,
        startup: if private || agent { None } else { saved },
        session: if private || agent {
            None
        } else {
            let p = proxy.clone();
            Some(session_store::Writer::start(root.clone(), move |error| {
                let _ = p.send_event(Cmd::SaveFailed(error));
            })?)
        },
        window,
        proxy: proxy.clone(),
        root,
        policy,
        private,
        agent,
        download,
        popup: !agent || flag("--popups"),
        ubo,
        site,
        auto_reject: true,
        brief_reject: false,
        page_args,
        fingerprint: 1,
        store_checks: HashMap::new(),
        store_major: 145,
        store_generation: 0,
        store_review: None,
        dark: None,
        smartscreen: true,
        passwords: true,
        parked: vec![],
        recording: None,
        full: true,
        warm,
    };
    let mut desk = window::Desk::new(agent::Agent {
        active: 0,
        next: 0,
        shown: false,
        accept: false,
        uploads: None,
        max: 1,
    });
    let mut session = agent::Agent {
        active: 1,
        next: 1,
        shown: false,
        accept: false,
        uploads: opt("--uploads").map(fs::canonicalize).transpose()?,
        max: opt("--max-tabs").unwrap_or("8".into()).parse()?,
    };
    if agent {
        let idle = opt("--idle").unwrap_or("900".into()).parse()?;
        std::thread::spawn(move || mcp::serve(mcp::Link::Own(proxy), idle));
    } else if let Some(b) = &app.bar {
        let size = app
            .window
            .inner_size()
            .to_logical::<f64>(app.window.scale_factor());
        b.set_bounds(bounds(0., 0., size.width, size.height))?;
    }
    use std::time::{Duration, Instant};
    #[cfg(feature = "desktop-bench")]
    let mut sampled = HashSet::new();
    let mut trim_at = None;
    let trim = !flag("--no-idle-trim");
    let sleep = agent && trim && flag("--sleep-idle");
    let mut suspended = false;
    let mut close_requested = None;
    events.run(move |event, _, flow| {
        if matches!(event, Event::LoopDestroyed) {
            if let Some(writer) = app.session.take() {
                writer.finish();
            }
            return;
        }
        if trim
            && matches!(
                &event,
                Event::UserEvent(Cmd::Call(..) | Cmd::Loaded(..) | Cmd::Extension(..))
                    | Event::WindowEvent {
                        event: WindowEvent::Focused(false) | WindowEvent::Resized(_),
                        ..
                    }
            )
        {
            trim_at = Some(Instant::now() + Duration::from_secs(5));
        }
        if trim_at.is_some_and(|t| Instant::now() >= t) {
            trim_at = None;
            if ((agent && !session.shown) || app.window.is_minimized())
                && !app.tabs.values().any(|t| t.pending.is_some())
            {
                if sleep && !suspended && !session.shown && !app.tabs.is_empty() {
                    suspended = true;
                    for tab in app.tabs.values() {
                        native::suspend_hidden(&tab.view);
                    }
                    // Let the renderer finish suspension before releasing cold mappings.
                    trim_at = Some(Instant::now() + Duration::from_secs(2));
                } else {
                    native::release_idle_pages(
                        app.tabs
                            .values()
                            .map(|t| t.view.as_ref())
                            .chain(app.bar.iter()),
                    );
                }
            }
        }
        let mut wake = trim_at;
        for (&id, tab) in &mut app.tabs {
            if let Some(deadline) = tab.boot_deadline {
                if deadline <= Instant::now() {
                    tab.boot_deadline = None;
                    if let Some(ext) = tab.booting.clone() {
                        let _ = app.proxy.send_event(Cmd::Extension(id, ext));
                    }
                } else {
                    wake = Some(wake.map_or(deadline, |t| t.min(deadline)));
                }
            }
        }
        *flow = wake.map_or(ControlFlow::Wait, ControlFlow::WaitUntil);
        match event {
            // Windows close (including Alt+F4) must flush pending changes just
            // like the toolbar button, and ask before interrupting downloads.
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } if app.bar.is_some() && app.window.is_visible() => {
                // A second close can still exit if the shell stopped responding.
                let first = close_requested.get_or_insert_with(Instant::now);
                if first.elapsed() >= Duration::from_secs(3) && !native::downloading(None) {
                    *flow = ControlFlow::Exit;
                } else {
                    app.emit(json!(["close"]));
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            }
            | Event::UserEvent(Cmd::Exit) => *flow = ControlFlow::Exit,
            Event::WindowEvent {
                event: WindowEvent::Resized(size),
                ..
            } => {
                let hidden = app.window.is_minimized();
                if hidden != app.minimized && app.bar.is_some() {
                    app.minimized = hidden;
                    app.emit(json!(["minimized", hidden]));
                    if let Some(b) = &app.bar {
                        native::low_memory(b, hidden);
                    }
                    // Keep the logical layout while hidden. WebView2 otherwise
                    // keeps decoding muted autoplay and running animation frames.
                    // The desktop automation tab needs to stay interactive.
                    for (&id, tab) in &app.tabs {
                        if tab.geometry.is_some() && !desk.owns(id) {
                            let _ = tab.view.set_visible(!hidden);
                            native::low_memory(&tab.view, hidden);
                        }
                    }
                }
                // Minimizing reports a sliver. Keep the viewport and any agents intact.
                if hidden {
                    return;
                }
                let size = size.to_logical::<f64>(app.window.scale_factor());
                if let Some(b) = &app.bar {
                    let _ = b.set_bounds(bounds(0., 0., size.width, size.height));
                    app.emit(json!(["window", app.window.is_maximized()]));
                } else {
                    app.only(session.active);
                }
            }
            Event::UserEvent(cmd) => match cmd {
                Cmd::Call(a, tx) => {
                    if suspended {
                        for tab in app.tabs.values() {
                            native::resume(&tab.view);
                        }
                        app.only(session.active);
                        suspended = false;
                    }
                    if app.tabs.is_empty() {
                        if let Err(e) = app.create(1, "default", "") {
                            let _ = tx.send(Err(e));
                            return;
                        }
                        app.only(1);
                    }
                    if let Err(e) = session.handle(&mut app, a, tx.clone()) {
                        let _ = tx.send(Err(e));
                    }
                }
                Cmd::Bar(s) => {
                    close_requested = None;
                    #[cfg(feature = "desktop-bench")]
                    if benchmark {
                        let m: Value = serde_json::from_str(&s).unwrap_or_default();
                        if m["op"] == "sample" {
                            bench::sample(&app, &m);
                            return;
                        }
                        if m["op"] == "sampled" {
                            if !sampled.insert(m["data"]["visit"].to_string()) {
                                return;
                            }
                            println!("{}", m["data"]);
                            if let Some(b) = &app.bar {
                                let _ = b.evaluate_script(&format!(
                                    "window.measured={}",
                                    m["data"]["visit"]
                                ));
                            }
                            return;
                        }
                    }
                    if test_port.is_some() {
                        let msg: Value = serde_json::from_str(&s).unwrap_or_default();
                        if msg["op"] == "test" {
                            println!("{}", msg["result"].as_str().unwrap_or("failed"));
                            *flow = ControlFlow::Exit;
                            return;
                        }
                    }
                    if let Err(e) = app.ui(s, &mut desk) {
                        app.emit(json!(["error", e]));
                    }
                }
                Cmd::SaveFailed(error) => {
                    app.emit(json!(["resync-session"]));
                    app.emit(json!(["error", error]));
                }
                Cmd::Key(k) => app.emit(json!(["key", k])),
                Cmd::WarmExtension(i, ext) => {
                    if let Some(t) = app.tabs.get_mut(&i).filter(|t| t.extension.is_none()) {
                        let blank = format!("chrome-extension://{ext}/blank.html");
                        if t.view.load_url(&blank).is_ok() {
                            t.booting = Some(ext.clone());
                            let deadline = *t
                                .boot_deadline
                                .get_or_insert(Instant::now() + Duration::from_secs(10));
                            *flow =
                                ControlFlow::WaitUntil(wake.map_or(deadline, |t| t.min(deadline)));
                        } else {
                            let _ = app.proxy.send_event(Cmd::Extension(i, ext));
                        }
                    }
                }
                Cmd::Extension(i, ext) => {
                    if let Some(t) = app.tabs.get_mut(&i) {
                        if t.extension.is_some() {
                            return;
                        }
                        t.boot_deadline = None;
                        t.replace_blank = t.booting.take().is_some()
                            && t.view
                                .url()
                                .is_ok_and(|s| s == format!("chrome-extension://{ext}/blank.html"));
                        t.extension = Some(ext.clone());
                        // Without uBlock Origin the built-in lists take over.
                        if app.ubo && ext.is_empty() {
                            let _ = block::install(&t.view, app.policy.clone(), true, None, &t.queued);
                        }
                        let url = std::mem::take(&mut t.queued);
                        if !url.is_empty() {
                            let _ = t.navigate(&url);
                        }
                    }
                    app.emit(json!(["extension", i, !ext.is_empty()]));
                }
                Cmd::Starting(i, nav) => {
                    if let Some(t) = app.tabs.get_mut(&i) {
                        t.navigation = Some(nav);
                        t.loading = true;
                    }
                }
                Cmd::Dom(i, nav, url) => {
                    if let Some(t) = app.tabs.get_mut(&i)
                        && t.navigation == Some(nav)
                    {
                        t.loading = false;
                        if !t.wait_dom || !web_url(&url) {
                            return;
                        }
                        t.url = url.clone();
                        if let Some(tx) = t.pending.take() {
                            let _ = tx.send(Ok(url.chars().take(240).collect()));
                        }
                    }
                }
                Cmd::Loaded(i, nav, url) => {
                    if let Some(t) = app.tabs.get_mut(&i)
                        && t.navigation == nav
                    {
                        t.loading = false;
                        if let Some(ext) = t.booting.clone() {
                            if url == format!("chrome-extension://{ext}/blank.html") {
                                let p = app.proxy.clone();
                                let _ = native::wait_for_filters(&t.view, move |ready| {
                                    // Until the deadline, a page that lost uBO is opened again.
                                    let _ = p.send_event(if ready {
                                        Cmd::Extension(i, ext)
                                    } else {
                                        Cmd::WarmExtension(i, ext)
                                    });
                                });
                            }
                            return;
                        }
                        // The theme colour is only for startup. Unstyled documents
                        // rely on the browser's normal white canvas for black text.
                        let _ = t.view.set_background_color((255, 255, 255, 255));
                        if t.extension.as_deref().is_none_or(str::is_empty) {
                            block::cosmetics(&t.view, &url);
                        }
                        t.url = url.clone();
                        if let Some(tx) = t.pending.take() {
                            let _ = tx.send(Ok(url.chars().take(240).collect()));
                        }
                        app.emit(json!(["loaded", i, url]));
                    }
                }
                Cmd::Title(i, s) => {
                    if app.tabs.get(&i).is_some_and(|t| t.booting.is_none()) {
                        app.emit(json!(["title", i, s]))
                    }
                }
                Cmd::Download(i, s) => {
                    if let Some(t) = app.tabs.get(&i) {
                        native::record(&t.log, json!(["download", s]));
                    }
                    app.emit(json!(["download", i, s]));
                }
                Cmd::Popup(i, s, background) => {
                    if agent {
                        let short: String = s.chars().take(200).collect();
                        let open = app.popup
                            && app.tabs.len() < session.max
                            && app.policy.permits(&s)
                            && app.create(session.next + 1, "default", &s).is_ok();
                        session.next += u64::from(open);
                        if let Some(t) = app.tabs.get_mut(&i) {
                            t.notes.push(if open {
                                format!("opened tab {} {short}", session.next)
                            } else {
                                format!("new tab not opened, use open {short}")
                            });
                        }
                    } else if desk.owns(i) {
                        if let Some(t) = app.tabs.get_mut(&i) {
                            let short: String = s.chars().take(200).collect();
                            t.notes
                                .push(format!("new tab not opened, use open {short}"));
                        }
                    } else if app.recording.as_ref().is_some_and(|r| r.tab == i) {
                        // A task runs in one tab, so what it records stays in one tab.
                        if let Some(t) = app.tabs.get_mut(&i) {
                            let _ = t.navigate(&s);
                        }
                        app.recorded(i, json!({"action":"open","url":s}));
                    } else {
                        app.emit(json!(["popup", i, s, background]));
                    }
                }
                Cmd::Encrypt(i, from, to) => {
                    if let Some(t) = app.tabs.get(&i)
                        && t.secure.wants(&from)
                    {
                        let _ = t.view.load_url(&to);
                        app.emit(json!(["page", i, {"trying":from}]));
                    }
                }
                Cmd::Insecure(i, url, gone) => {
                    if let Some(t) = app.tabs.get(&i) {
                        let at = t.view.url().unwrap_or_default();
                        app.emit(json!(["page", i, {"insecure":{"url":url,"at":at,"gone":gone}}]));
                    }
                }
                Cmd::Step(i, v) => app.recorded(i, v),
                Cmd::Dialog(i, v) if agent => session.dialog(&mut app, i, &v),
                Cmd::Dialog(i, v) => {
                    if desk.owns(i) {
                        desk.session.dialog(&mut app, i, &v)
                    }
                }
                Cmd::Window(a, tx) => desk.call(&mut app, a, tx),
                Cmd::AgentGone => desk.gone(&mut app),
                Cmd::Task(v) => app.emit(json!(["task", v])),
                Cmd::Idle(i, result) => app.emit(json!(["idle", i, result])),
                Cmd::BrowserExited(id, browser) => {
                    // Each WebView in the failed process can report its exit. Remove
                    // that process's tabs once, leaving the other containers alone.
                    if app.tabs.get(&id).is_none_or(|t| t.browser_process != browser)
                        && !app.parked.iter().any(|t| t.id == id && t.browser_process == browser)
                    {
                        return;
                    }
                    for transfer in native::interrupt_downloads(browser) {
                        app.emit(json!(["transfer", {"id":transfer,"state":"failed"}]));
                    }
                    app.parked.retain(|t| t.browser_process != browser);
                    let mut lost = vec![];
                    app.tabs.retain(|&id, tab| {
                        if tab.browser_process != browser {
                            return true;
                        }
                        lost.push(id);
                        false
                    });
                    if !lost.is_empty() {
                        app.emit(json!(["web-exited", lost]));
                    }
                }
                Cmd::Page(i, v) => {
                    if !v["cleared"].is_null() {
                        app.emit(json!(["page", i, v]));
                    } else if app.tabs.get(&i).is_some_and(|t| !t.prepared && t.booting.is_none()) {
                        app.emit(json!(["page", i, v]));
                    }
                }
                Cmd::Update(v) => app.emit(json!(["update", v])),
                Cmd::Transfer(v) => {
                    if matches!(v["state"].as_str(), Some("done" | "failed")) {
                        app.parked.retain(|t| native::downloading(Some(t.id)));
                    }
                    app.emit(json!(["transfer", v]));
                }
                Cmd::StoreUpdate(dir, package) => {
                    if let Some(tab) = app.tabs.values().find(|t| app.folder(&t.container) == dir) {
                        let _ = native::store_updates(&tab.view, dir, app.store_major, Some(package), app.proxy.clone());
                    }
                }
                Cmd::Store(generation, ..) if generation != app.store_generation => {}
                Cmd::Store(_, id, key, result) => match result {
                    Ok(package) if app.tabs.contains_key(&id) => {
                        app.emit(json!(["store",id,key,package.review]));
                        app.store_review = Some((id,package));
                    }
                    Err(error) => app.emit(json!(["store",id,key,{"error":error}])),
                    _ => {}
                },
                Cmd::Extensions(id, v) => app.emit(json!(["extensions", id, v])),
                Cmd::Sites(v) => app.emit(json!(["sites", v])),
                Cmd::Picked(a, path) => {
                    if let Err(e) = app.picked(&a, &path) {
                        app.emit(json!(["error", e]));
                    }
                }
                Cmd::Unlocked(a, sure) => {
                    if let Err(e) = app.copy_password(&a, sure) {
                        app.emit(json!(["error", e]));
                    }
                }
                Cmd::Paused(id) => app.emit(json!(["paused", id])),
                Cmd::Lists => {
                    block::reload();
                    if !app.tabs.is_empty() {
                        block::prepare();
                        block::hand_over(false, || {});
                    }
                }
                Cmd::Launch => {
                    for entry in fs::read_dir(&app.root).into_iter().flatten().flatten() {
                        let name = entry.file_name();
                        let name = name.to_string_lossy();
                        if name.starts_with("open-") && name.ends_with(".txt") {
                            let url = fs::read_to_string(entry.path()).unwrap_or_default();
                            let _ = fs::remove_file(entry.path());
                            if page_url(&url) {
                                app.emit(json!(["launch", url]));
                            }
                        }
                    }
                    app.window.set_minimized(false);
                    app.window.set_focus();
                }
                Cmd::Exit => {}
            },
            _ => {}
        }
    })
}
