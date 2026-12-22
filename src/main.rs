mod agent;
#[cfg(feature = "desktop-bench")]
mod bench;
mod block;
mod import;
mod mcp;
mod native;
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
    window::{Window, WindowBuilder},
};
use wry::{
    NewWindowResponse, PageLoadEvent, Rect, WebContext, WebView, WebViewBuilder,
    WebViewBuilderExtWindows,
};

fn web_url(s: &str) -> bool {
    url::Url::parse(s).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.has_host())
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
    view: Rc<WebView>,
    log: native::Log,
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
    window: Window,
    proxy: EventLoopProxy<Cmd>,
    root: PathBuf,
    policy: Rc<block::Policy>,
    private: bool,
    agent: bool,
    download: Option<PathBuf>,
    popup: bool,
    ubo: bool,
}
impl Browser {
    fn emit(&self, v: Value) {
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
            let _ = t.view.set_visible(*i == id);
            if *i == id {
                let _ = t.view.set_bounds(bounds(0., 0., size.width, size.height));
            }
        }
    }
    fn create(&mut self, id: u64, container: &str, url: &str) -> Result<(), String> {
        if !safe_name(container) || self.tabs.contains_key(&id) {
            return Err("Invalid tab or container".into());
        }
        let dir = self.root.join(format!(
            "{}-{container}",
            if self.ubo { "site" } else { "native" }
        ));
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let mut context = WebContext::new(Some(dir.clone()));
        let p = self.proxy.clone();
        let pt = p.clone();
        let pd = p.clone();
        let pp = p.clone();
        let policy = self.policy.clone();
        let popup = self.popup;
        let downloads = self.download.clone();
        let agent = self.agent;
        let mut init = include_str!("privacy.js").to_owned();
        if policy.disabled.contains("animations") {
            init.push_str(";addEventListener('DOMContentLoaded',()=>{let s=document.createElement('style');s.textContent='*{animation:none!important;transition:none!important}';document.head.append(s)})");
        }
        // Agents and private or restricted sessions only make requests they asked for.
        if !agent && !self.private && !policy.readonly && policy.allow.is_empty() {
            init.push_str(";\n");
            init.push_str(include_str!("preload.js"));
        }
        let builder = WebViewBuilder::new_with_web_context(&mut context)
            .with_browser_extensions_enabled(self.ubo)
            .with_incognito(self.private)
            .with_visible(false)
            .with_initialization_script_for_main_only(init, false)
            .with_navigation_handler(move |s| {
                policy.permits(&s)
                    || s == "about:blank"
                    || (!agent && s.starts_with("chrome-extension://"))
            })
            .with_document_title_changed_handler(move |s| {
                let _ = pt.send_event(Cmd::Title(id, s));
            })
            .with_new_window_req_handler(move |s, _| {
                if popup && web_url(&s) {
                    let _ = pp.send_event(Cmd::Popup(id, s));
                }
                NewWindowResponse::Deny
            })
            .with_download_started_handler(move |_, path| {
                if !agent {
                    return true;
                }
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
            .with_on_page_load_handler(move |state, s| {
                if !agent && matches!(state, PageLoadEvent::Finished) && s != "about:blank" {
                    let _ = p.send_event(Cmd::Loaded(id, None, s));
                }
            });
        let builder = if self.private {
            builder.with_profile_name(format!("Private{}", std::process::id()))
        } else {
            builder
        };
        let view = Rc::new(
            builder
                .build_as_child(&self.window)
                .map_err(|e| e.to_string())?,
        );
        native::low_memory(&view);
        if std::env::args().any(|a| a == "--light-pages") {
            native::cdp(
                &view,
                "Emulation.setEmulatedMedia",
                json!({"features":[{"name":"prefers-color-scheme","value":"light"}]}),
                |_| {},
            )
            .map_err(|e| e.to_string())?;
        }
        block::install(&view, self.policy.clone()).map_err(|e| e.to_string())?;
        let log = native::Log::default();
        if agent {
            native::watch_navigation(&view, id, self.proxy.clone()).map_err(|e| e.to_string())?;
            native::observe(&view, log.clone()).map_err(|e| e.to_string())?;
        } else {
            native::keys(&view, self.proxy.clone()).map_err(|e| e.to_string())?;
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
        } else if !self.ubo
            || native::extension(&view, &dir, move |s| {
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
                view,
                log,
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
            },
        );
        Ok(())
    }
    fn ui(&mut self, s: &str) -> Result<(), String> {
        let a: Value = serde_json::from_str(s).map_err(|e| e.to_string())?;
        let id = a["id"].as_u64().unwrap_or(0);
        let op = a["op"].as_str().unwrap_or("");
        let path = self.root.join("session.json");
        match op {
            "ready" => {
                let saved = if self.private
                    || cfg!(debug_assertions) && std::env::args().any(|a| a == "--test-ui")
                {
                    None
                } else {
                    fs::read(path)
                        .ok()
                        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
                };
                self.emit(json!(["init", saved, self.private, self.ubo]));
            }
            "save" if !self.private => {
                let temp = path.with_extension("tmp");
                fs::write(&temp, a["state"].to_string())
                    .and_then(|_| fs::rename(temp, path))
                    .map_err(|e| e.to_string())?;
            }
            "consent" => {
                let enabled = a["enabled"] == true;
                if self.ubo != enabled {
                    self.tabs.clear();
                    self.ubo = enabled;
                }
            }
            "keys" => {
                *shortcuts().borrow_mut() = a["keys"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|s| s.as_str().map(String::from))
                    .collect()
            }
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
            "frame" => self
                .window
                .set_decorations(!a["hide"].as_bool().unwrap_or(false)),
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
            "layout" => {
                let visible = a["visible"].as_array().ok_or("Missing layout")?;
                for (i, t) in &mut self.tabs {
                    if t.geometry.is_some() && !visible.iter().any(|r| r["id"] == *i) {
                        t.geometry = None;
                        let _ = t.view.set_visible(false);
                    }
                }
                for r in visible {
                    let i = r["id"].as_u64().ok_or("Missing id")?;
                    if !self.tabs.contains_key(&i) {
                        let url = r["url"].as_str().unwrap_or("");
                        self.create(
                            i,
                            r["container"].as_str().unwrap_or("default"),
                            if web_url(url) { url } else { "" },
                        )?;
                    }
                    let t = self.tabs.get_mut(&i).ok_or("Missing tab")?;
                    if t.prepared {
                        let url = r["url"]
                            .as_str()
                            .filter(|s| web_url(s))
                            .ok_or("Invalid URL")?;
                        t.navigate(url)?;
                        t.prepared = false;
                    }
                    let n = |k: &str| r[k].as_f64().unwrap_or_default();
                    let rect = [n("x"), n("y"), n("w"), n("h")];
                    if t.geometry != Some(rect) {
                        t.view
                            .set_bounds(bounds(rect[0], rect[1], rect[2], rect[3]))
                            .map_err(|e| e.to_string())?;
                        if t.geometry.is_none() {
                            t.view.set_visible(true).map_err(|e| e.to_string())?;
                        }
                        t.geometry = Some(rect);
                    }
                }
            }
            "drop" => {
                self.tabs.remove(&id);
            }
            "focus" => {
                if let Some(b) = &self.bar {
                    let _ = b.focus();
                }
            }
            _ => {
                if let Some(t) = self.tabs.get_mut(&id) {
                    match op {
                        "open" => {
                            let url = a["url"].as_str().unwrap_or("");
                            if web_url(url) {
                                t.navigate(url)?;
                            }
                        }
                        "back" | "forward" | "reload" => {
                            let _ = nav(&t.view, op);
                        }
                        "downloads" => native::downloads(&t.view).map_err(|e| e.to_string())?,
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
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let flag = |k: &str| args.iter().any(|a| a == k);
    for key in [
        "--allow",
        "--profile",
        "--uploads",
        "--downloads",
        "--max-tabs",
        "--idle",
        "--disable",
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
    let agent = flag("--mcp");
    let test_port = if cfg!(debug_assertions) {
        opt("--test-ui").and_then(|s| s.parse::<u16>().ok())
    } else {
        None
    };
    let benchmark = cfg!(feature = "desktop-bench") && flag("--desktop-youtube") && !agent;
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
    let window = WindowBuilder::new()
        .with_title(if private {
            "SearchIt · Private"
        } else {
            "SearchIt"
        })
        .with_inner_size(LogicalSize::new(1150., 780.))
        .with_visible(!agent && test_port.is_none())
        .build(&events)?;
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
    let bar = if agent {
        None
    } else {
        let mut context = WebContext::new(Some(root.join("shell")));
        let p = proxy.clone();
        let b = WebViewBuilder::new_with_web_context(&mut context)
            .with_html({
                let html = include_str!("bar.html").to_string();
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
        native::low_memory(&b);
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
        window,
        proxy: proxy.clone(),
        root,
        policy,
        private,
        agent,
        download,
        popup: !agent || flag("--popups"),
        ubo: flag("--ubo") || test_port.is_some(),
    };
    let mut session = agent::Agent {
        active: 1,
        next: 1,
        shown: false,
        uploads: opt("--uploads").map(fs::canonicalize).transpose()?,
        max: opt("--max-tabs").unwrap_or("8".into()).parse()?,
    };
    if agent {
        let idle = opt("--idle").unwrap_or("900".into()).parse()?;
        std::thread::spawn(move || mcp::serve(proxy, idle));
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
    events.run(move |event, _, flow| {
        if trim
            && matches!(
                &event,
                Event::UserEvent(Cmd::Call(..) | Cmd::Loaded(..) | Cmd::Extension(..))
                    | Event::WindowEvent {
                        event: WindowEvent::Focused(false),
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
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            }
            | Event::UserEvent(Cmd::Exit) => *flow = ControlFlow::Exit,
            Event::WindowEvent {
                event: WindowEvent::Resized(size),
                ..
            } => {
                let size = size.to_logical::<f64>(app.window.scale_factor());
                if let Some(b) = &app.bar {
                    let _ = b.set_bounds(bounds(0., 0., size.width, size.height));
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
                    if let Err(e) = app.ui(&s) {
                        app.emit(json!(["error", e]));
                    }
                }
                Cmd::Key(k) => app.emit(json!(["key", k])),
                Cmd::WarmExtension(i, ext) => {
                    if let Some(t) = app.tabs.get_mut(&i) {
                        let blank = format!("chrome-extension://{ext}/blank.html");
                        if t.view.load_url(&blank).is_ok() {
                            t.booting = Some(ext.clone());
                            let deadline = Instant::now() + Duration::from_secs(10);
                            t.boot_deadline = Some(deadline);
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
                    }
                }
                Cmd::Dom(i, nav, url) => {
                    if let Some(t) = app.tabs.get_mut(&i)
                        && t.wait_dom
                        && t.navigation == Some(nav)
                        && web_url(&url)
                    {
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
                        if let Some(ext) = t.booting.clone() {
                            if url == format!("chrome-extension://{ext}/blank.html") {
                                let p = app.proxy.clone();
                                let _ = native::wait_for_filters(&t.view, move || {
                                    let _ = p.send_event(Cmd::Extension(i, ext));
                                });
                            }
                            return;
                        }
                        block::cosmetics(&t.view, &url);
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
                Cmd::Popup(i, s) => {
                    if agent {
                        if app.tabs.len() < session.max && app.policy.permits(&s) {
                            session.next += 1;
                            let _ = app.create(session.next, "default", &s);
                        }
                    } else {
                        app.emit(json!(["popup", i, s]));
                    }
                }
                Cmd::Exit => {}
            },
            _ => {}
        }
    })
}
