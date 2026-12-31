//! Shows web pages with Servo inside a SearchIt window. SearchIt starts one per container, sends
//! one JSON command per line and reads one JSON event per line. It ends with SearchIt's pipe.
mod cores;
mod dialogs;
#[path = "../../servo/ports/servoshell/desktop/keyutils.rs"]
#[allow(dead_code)]
mod keyutils;
#[path = "../../src/lists.rs"]
#[allow(dead_code)]
mod lists;
mod picture;
#[path = "../../src/removed.rs"]
mod removed;
#[path = "../../src/block_stats.rs"]
mod block_stats;
mod sessions;
mod tools;
mod vsync;
/// SearchIt refreshes the lists. This program only reads them.
mod update {
    pub fn curl(_: &std::path::Path, _: &str, _: &[&str]) -> Result<Vec<u8>, String> {
        Err("Not here".into())
    }
}
use dpi::PhysicalSize;
use euclid::Scale;
use keyboard_types::{Key, Modifiers};
use serde_json::{Value, json};
use servo::*;
use std::{
    cell::{Cell, LazyCell, OnceCell, RefCell},
    collections::{HashMap, HashSet},
    io::BufRead,
    num::NonZeroIsize,
    rc::{Rc, Weak},
    time::{Duration, Instant},
};
use url::Url;
use windows::{Win32::UI::WindowsAndMessaging::*, core::BOOL};
use winit::{
    application::ApplicationHandler,
    event::{ElementState, Ime, MouseButton as Button, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    keyboard::{KeyCode, ModifiersState, PhysicalKey},
    raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawWindowHandle, Win32WindowHandle},
    window::{CursorIcon, Window, WindowId},
};

/// Web features Servo has but leaves off. Many sites fail without them.
const FEATURES: [&str; 20] = [
    "dom_adoptedstylesheet_enabled",
    "dom_async_clipboard_enabled",
    "dom_entries_api_enabled",
    "dom_exec_command_enabled",
    "dom_fontface_enabled",
    "dom_indexeddb_enabled",
    "dom_intersection_observer_enabled",
    "dom_mediasource_enabled",
    "dom_offscreen_canvas_enabled",
    "dom_permissions_enabled",
    "dom_sanitizer_enabled",
    "dom_storage_manager_api_enabled",
    "dom_webgl2_enabled",
    "layout_css_aspect_ratio_enabled",
    "layout_css_backdrop_filter_enabled",
    "layout_css_columns_enabled",
    "layout_css_ellipse_corners_enabled",
    "layout_css_font_variations_enabled",
    "layout_css_has_selector_enabled",
    "layout_css_writing_mode_enabled",
];
/// Files WebView2 opens or downloads.
const FILES: [&str; 22] = [
    "pdf", "zip", "7z", "rar", "gz", "xz", "tar", "exe", "msi", "msix", "dmg", "iso", "apk", "deb",
    "rpm", "mp3", "mp4", "webm", "docx", "xlsx", "pptx", "epub",
];

const WARM: &str =
    "data:text/html,<body>Text <b>bold</b> <a href=x>link</a> <button>button</button>";

enum Event {
    Wake,
    Media(u64),
    Picture(u64),
    /// The screen shows a new frame, so the next one may be painted.
    Frame,
    Command(Value),
    Quit,
}
// A spin drains all queued messages. One pending wake per engine is enough.
use std::sync::atomic::{AtomicBool, Ordering};
static WAKE_PENDING: AtomicBool = AtomicBool::new(false);
#[derive(Clone)]
struct Waker(EventLoopProxy<Event>);
impl EventLoopWaker for Waker {
    fn clone_box(&self) -> Box<dyn EventLoopWaker> {
        Box::new(self.clone())
    }
    fn wake(&self) {
        if !WAKE_PENDING.swap(true, Ordering::AcqRel) {
            let _ = self.0.send_event(Event::Wake);
        }
    }
}
fn emit(id: u64, mut event: Value) {
    use std::io::Write;
    event["id"] = id.into();
    let _ = writeln!(std::io::stdout(), "{event}");
}
/// Why WebView2 has to open this address, if it has to.
fn elsewhere(url: &Url) -> Option<&'static str> {
    let name = url.host_str().unwrap_or("");
    let local = name == "localhost" || name == "127.0.0.1" || name == "[::1]";
    match url.scheme() {
        // WebView2 asks before it opens a site without encryption.
        "http" if !local => return Some("switch"),
        "http" | "https" => {}
        _ => return None,
    }
    let file = url.path().rsplit('/').next().unwrap_or("");
    let end = file.rsplit_once('.')?.1.to_ascii_lowercase();
    FILES.contains(&end.as_str()).then_some("file")
}

struct App {
    servo: OnceCell<Servo>,
    proxy: EventLoopProxy<Event>,
    /// Waits for the thread that loads them.
    lists: LazyCell<Option<lists::Engines>, Box<dyn FnOnce() -> Option<lists::Engines>>>,
    canvas: RefCell<Option<Rc<Canvas>>>,
    /// Keep a short head start for a new tab without pinning a GPU context
    /// and a complete WebRender instance in every empty container.
    retire_canvas: Cell<Option<Instant>>,
    minimized: Cell<bool>,
    /// Next page checks, earliest deadline last. The event loop sleeps until
    /// then, without holding a thread or a WebView alive per navigation.
    checks: RefCell<Vec<(Instant, u64, u32, bool)>>,
    auto_reject: Cell<bool>,
    debug: Cell<bool>,
    next_measure: Cell<Option<Instant>>,
    ticks: Cell<u32>,
    pages: RefCell<HashMap<u64, Rc<Page>>>,
    sessions: RefCell<sessions::Imported>,
    /// New windows a page asked for, until their address is known. SearchIt opens them as tabs.
    popups: RefCell<Vec<(u64, WebView)>>,
    /// Menus and questions of pages. They wait until Servo is done with its own work.
    controls: RefCell<Vec<(u64, EmbedderControl)>>,
    keys: RefCell<HashSet<String>>,
    paused: RefCell<HashSet<String>>,
    hidden: RefCell<Value>,
    picture: RefCell<Option<picture::Player>>,
    dark: Cell<bool>,
}
/// The window all pages of this program share. Each graphics context takes over 100 MB.
struct Canvas {
    window: Window,
    context: Rc<WindowRenderingContext>,
    vsync: Rc<vsync::Vsync>,
    /// Whether the screen still has to show the last paint, and whether another one waits for that.
    painted: Cell<bool>,
    waiting: Cell<bool>,
    /// The pages on screen and their places in the window.
    shown: RefCell<Vec<(Rc<Page>, DeviceRect)>>,
    /// The page that gets the keyboard, and the one under the mouse.
    active: Cell<u64>,
    under: Cell<u64>,
    mouse: Cell<DevicePoint>,
    pressed: Cell<u32>,
    held: Cell<ModifiersState>,
    ime: RefCell<Option<(u64, EmbedderControlId)>>,
    /// Keep the standby view through the first real page's startup.
    warm: RefCell<Option<WebView>>,
    speed: RefCell<Speed>,
}
/// How painting went since the last entry in the debug log.
#[derive(Default)]
struct Speed {
    last: Option<Instant>,
    /// Paints that came up to 20, 40, 100 and 250 ms after the one before. After more, nothing moved.
    gaps: [u32; 4],
    slowest_paint: Duration,
    /// The longest wait for a page to answer.
    slowest_answer: Duration,
}
struct Page {
    id: u64,
    app: Weak<App>,
    canvas: Rc<Canvas>,
    /// Taken when the page closes. The view holds this page too, so neither would ever be freed.
    view: RefCell<Option<WebView>>,
    load: Cell<u32>,
    middle_click: Cell<Option<Instant>>,
    tools: tools::Tools,
    prompt: RefCell<Option<PromptDialog>>,
    recorder: RefCell<Option<InteractionRecorder>>,
    media: OnceCell<std::sync::Arc<servo_media_mediafoundation::TabMedia>>,
    muted: Cell<bool>,
    audio: Cell<bool>,
    // The same exceptions apply to every batch of new elements at this URL.
    exceptions: RefCell<Option<(Url, HashSet<String>)>>,
    /// Whether this page already asked for WebView2 because of its media.
    gave_up: Cell<bool>,
    /// Whether this load looked blank before. Some pages only start their work once they have loaded.
    seen_blank: Cell<bool>,
    /// How many entries of the debug log this load made.
    said: Cell<u32>,
}
impl App {
    fn paused(&self, url: &Url) -> bool {
        let host = url.host_str().unwrap_or_default();
        self.paused
            .borrow()
            .contains(host.strip_prefix("www.").unwrap_or(host))
    }
    /// Lets a request through, or stops it and says so.
    fn filter(&self, page: Option<Url>, load: WebResourceLoad) {
        let asked = &load.request;
        let url = asked.url.as_str();
        let kind = match asked.destination.as_str() {
            "" => "xmlhttprequest",
            "style" => "stylesheet",
            "iframe" | "frame" => "subdocument",
            "video" | "audio" | "track" => "media",
            kind @ ("image" | "font" | "script" | "object") => kind,
            _ => "other",
        };
        if page.as_ref().is_some_and(|u| self.paused(u)) {
            return;
        }
        let from = asked
            .referrer_url
            .as_ref()
            .map_or_else(|| page.as_ref().map_or("", Url::as_str), |u| u.as_str());
        let Some(lists) = (*self.lists).as_ref() else {
            if lists::blocked_host(asked.url.as_url().host_str().unwrap_or_default()) {
                block_stats::record(page.as_ref().map_or(from, Url::as_str), url, kind);
                cancel(load);
            }
            return;
        };
        let Ok(request) = adblock::request::Request::new(url, from, kind, asked.method.as_str())
        else {
            return;
        };
        let found = lists.main.check_network_request(&request);
        if !found.should_block() {
            return;
        }
        block_stats::record(page.as_ref().map_or(from, Url::as_str), url, kind);
        // A blocked dependency may still need a successful load event.
        if let Some((mime, data)) = found
            .redirect
            .as_deref()
            .and_then(|r| r.strip_prefix("data:")?.split_once(";base64,"))
            && let Ok(content_type) = mime.parse()
        {
            let mut answer = WebResourceResponse::new(asked.url.clone().into_url());
            answer.headers.insert("content-type", content_type);
            let mut response = load.intercept(answer);
            response.send_body_data(lists::decode(data));
            response.finish();
        } else {
            cancel(load);
        }
    }
    fn after(&self, page: &Page, wait: Duration) {
        self.schedule_check(page, wait, false);
    }
    fn schedule_check(&self, page: &Page, wait: Duration, watchdog: bool) {
        let at = Instant::now() + wait;
        let mut checks = self.checks.borrow_mut();
        // Coalesce bursts of URL changes without delaying the first check.
        // Keep the separate watchdog for slow pages and late media errors.
        if checks.iter().any(|&(due, id, load, late)| {
            id == page.id && load == page.load.get() && late == watchdog && due <= at
        }) {
            return;
        }
        checks.retain(|&(_, id, load, late)| {
            id != page.id || (load == page.load.get() && late != watchdog)
        });
        let index = checks.partition_point(|check| check.0 > at);
        checks.insert(index, (at, page.id, page.load.get(), watchdog));
    }
    /// Asks the visible page for a sign of life, and reports every half minute.
    fn measure(&self) {
        let canvas = self.canvas.borrow().clone();
        let Some(canvas) = canvas.filter(|_| self.debug.get()) else {
            return;
        };
        let shown = canvas.shown.borrow().first().map(|(p, _)| p.clone());
        let Some(page) = shown else {
            return;
        };
        let (start, asked) = (Instant::now(), Rc::downgrade(&canvas));
        page.view().evaluate_javascript("0", move |_| {
            if let Some(canvas) = asked.upgrade() {
                let mut speed = canvas.speed.borrow_mut();
                speed.slowest_answer = speed.slowest_answer.max(start.elapsed());
            }
        });
        self.ticks.set(self.ticks.get() + 1);
        if self.ticks.get() % 6 == 0 {
            let last = canvas.speed.borrow().last;
            let speed = canvas.speed.replace(Speed {
                last,
                ..Speed::default()
            });
            let entry = json!({
                "paints_within_20_40_100_250ms":speed.gaps,
                "slowest_paint_ms":speed.slowest_paint.as_millis() as u64,
                "slowest_answer_ms":speed.slowest_answer.as_millis() as u64,
                "pages":self.pages.borrow().len(),
            });
            emit(page.id, json!({"log":{"speed":entry}}));
        }
    }
    fn command(self: &Rc<Self>, events: &ActiveEventLoop, a: &Value) -> Result<(), String> {
        let id = a["id"].as_u64().unwrap_or(0);
        let names = |k: &str| -> HashSet<String> {
            let list = a[k].as_array().into_iter().flatten();
            list.filter_map(|s| s.as_str().map(String::from)).collect()
        };
        match a["op"].as_str().unwrap_or("") {
            "handoff" => {
                let result = self.servo.get().and_then(|servo| {
                    let current = self.pages.borrow().get(&id).and_then(|p| p.view().url());
                    self.sessions
                        .borrow_mut()
                        .exchange(servo.site_data_manager(), a, current)
                });
                emit(id, json!({"handoff":a["token"],"result":result}));
            }
            "layout" => return self.layout(events, a),
            "minimized" => {
                // Windows keeps the child HWND visible when its parent is
                // minimized. Keep the split and focus, but stop animation ticks.
                let hidden = a["on"] == true;
                self.minimized.set(hidden);
                if let Some(canvas) = self.canvas.borrow().as_ref() {
                    for (page, _) in canvas.shown.borrow().iter() {
                        if hidden {
                            page.view().hide();
                        } else {
                            page.view().show();
                        }
                    }
                    if !hidden {
                        canvas.window.request_redraw();
                    }
                }
            }
            // A page is likely soon.
            "warm" => {
                let canvas = self.canvas(events, a, PhysicalSize::new(800, 600))?;
                return self.warm(&canvas);
            }
            "drop" => {
                self.close_picture(id);
                self.checks.borrow_mut().retain(|check| check.1 != id);
                let page = self.pages.borrow_mut().remove(&id);
                if let Some(page) = &page {
                    page.recorder.take();
                    page.prompt.take();
                }
                self.popups.borrow_mut().retain(|p| p.0 != id);
                if let Some(canvas) = &*self.canvas.borrow() {
                    canvas.shown.borrow_mut().retain(|(p, _)| p.id != id);
                    // Servo tears down the renderer when its last view dies.
                    // Create the replacement before releasing that last tab.
                    if page.is_some() && self.pages.borrow().is_empty() {
                        self.warm(canvas)?;
                    }
                }
                drop(page.and_then(|p| p.view.take()));
            }
            "block-stats" => emit(0, json!({"blockStats":block_stats::report(a["reset"] == true),"token":a["token"]})),
            "keys" => *self.keys.borrow_mut() = names("keys"),
            "hidden" => {
                self.hidden.replace(a["sites"].clone());
                for page in self.pages.borrow().values() {
                    page.hide_removed(&page.view(), true);
                }
            }
            "pause" => *self.paused.borrow_mut() = names("sites"),
            "autoReject" => self.auto_reject.set(a["on"] == true),
            "debug" => {
                let on = a["on"] == true;
                if self.debug.replace(on) != on {
                    self.next_measure.set(on.then(Instant::now));
                }
            }
            "dark" => {
                self.dark.set(a["dark"] == true);
                for page in self.pages.borrow().values() {
                    page.view().notify_theme_change(self.theme());
                }
            }
            "clear" => {
                let Some(servo) = self.servo.get() else {
                    return Ok(());
                };
                if a["cache"] == true {
                    servo.network_manager().clear_cache();
                }
                if a["cookies"] == true {
                    let data = servo.site_data_manager();
                    let kinds = StorageType::Local | StorageType::Session;
                    let sites = data.site_data(kinds);
                    let sites = sites.iter().map(|s| s.name()).collect::<Vec<_>>();
                    let sites = sites.iter().map(String::as_str).collect::<Vec<_>>();
                    data.clear_site_data(&sites, kinds);
                    data.clear_cookies(None);
                    self.sessions.borrow_mut().clear();
                }
            }
            op => {
                let page = self.pages.borrow().get(&id).cloned();
                let Some(page) = page else { return Ok(()) };
                let view = page.view();
                match op {
                    "open" => {
                        let url = a["url"].as_str().unwrap_or("");
                        view.load(Url::parse(url).map_err(|e| e.to_string())?);
                    }
                    "back" if view.can_go_back() => drop(view.go_back(1)),
                    "forward" if view.can_go_forward() => drop(view.go_forward(1)),
                    "reload" => view.reload(),
                    "stop" => view.evaluate_javascript("window.stop()", |_| {}),
                    "tab-search" => {
                        let token = a["token"].clone();
                        let script = format!("JSON.stringify({}({},{}))", include_str!("../../src/tab-search.js").trim(), a["query"], a["jump"] == true);
                        view.evaluate_javascript(script, move |r| {
                            let result = match r {
                                Ok(JSValue::String(s)) => serde_json::from_str::<Value>(&s).ok(),
                                _ => None,
                            };
                            emit(id, json!({"tabSearch":result,"token":token}));
                        });
                    }
                    "thumbnail" => {
                        let token = a["token"].clone();
                        view.take_screenshot(None, move |result| {
                            use base64::Engine;
                            use image::ImageEncoder;
                            let data = result.ok().and_then(|frame| {
                                if frame.width() == 0 || frame.height() == 0 { return None; }
                                let small = image::imageops::thumbnail(&frame, 320, (320 * frame.height() / frame.width()).clamp(1, 400));
                                let mut png = Vec::new();
                                image::codecs::png::PngEncoder::new(&mut png)
                                    .write_image(&small, small.width(), small.height(), image::ExtendedColorType::Rgba8).ok()?;
                                Some(base64::engine::general_purpose::STANDARD.encode(png))
                            });
                            emit(id, json!({"thumbnail":data,"token":token}));
                        });
                    }
                    "zoom" => view.set_page_zoom(a["factor"].as_f64().unwrap_or(1.) as f32),
                    "find" | "print" | "reader" | "zap" | "rate" | "tools" => page.tool(op, a),
                    "record" => {
                        page.recorder.take();
                        if a["on"] == true {
                            let recorder = InteractionRecorder::start(view.id(), move |step| {
                                emit(id, json!({"recordStep":step}));
                            });
                            page.recorder.replace(Some(recorder));
                        }
                    }
                    "prompt" => {
                        if let Some(mut dialog) = page.prompt.take() {
                            if let Some(answer) = a["answer"].as_str() {
                                dialog.set_current_value(answer);
                                dialog.confirm();
                            } else {
                                dialog.dismiss();
                            }
                        }
                    }
                    "mute" => {
                        let on = !page.muted.get();
                        page.muted.set(on);
                        page.media.get().unwrap().mute(on);
                        emit(id, json!({"muted":on}));
                    }
                    "pip" | "mini" => self.picture(events, &page, op == "mini", a["on"] == true),
                    "focus" => {
                        page.canvas.activate(&page);
                        dialogs::focus(&page.canvas.window);
                    }
                    // A page that holds typed text, perhaps in a frame, stays awake.
                    "sleep" => {
                        let token = a["token"].clone();
                        let script = format!(
                            "JSON.stringify({}({},true))",
                            include_str!("../../src/sleep.js").trim(),
                            a["url"]
                        );
                        view.evaluate_javascript(script, move |r| {
                            let position = match r {
                                Ok(JSValue::String(s)) => serde_json::from_str::<Value>(&s).ok(),
                                _ => None,
                            };
                            emit(id, json!({"idle":{"token":token,"position":position}}));
                        });
                    }
                    "resume" => view.evaluate_javascript(
                        format!("{}({a})", include_str!("../../src/resume.js").trim()),
                        |_| {},
                    ),
                    _ => {}
                }
            }
        }
        Ok(())
    }
    fn theme(&self) -> Theme {
        if self.dark.get() {
            Theme::Dark
        } else {
            Theme::Light
        }
    }
    /// Shows the pages SearchIt names at their places in its window, and hides the others.
    fn layout(self: &Rc<Self>, events: &ActiveEventLoop, a: &Value) -> Result<(), String> {
        let pages = a["pages"].as_array().ok_or("No pages")?;
        let place = |p: &Value| {
            // [id, x, y, width, height, optional initial URL]
            let [x, y, w, h] = [1usize, 2, 3, 4].map(|k| p[k].as_i64().unwrap_or(0) as i32);
            let size = DeviceIntSize::new(w.max(1), h.max(1));
            DeviceIntRect::from_origin_and_size(DeviceIntPoint::new(x, y), size)
        };
        let all = pages.iter().map(place).reduce(|a, b| a.union(&b));
        let Some(all) = all else {
            if let Some(canvas) = &*self.canvas.borrow() {
                canvas.window.set_visible(false);
                canvas.show(vec![], self.minimized.get());
                return self.warm(canvas);
            }
            return Ok(());
        };
        let size = PhysicalSize::new(all.width() as u32, all.height() as u32);
        let canvas = self.canvas(events, a, size)?;
        canvas.resize(size);
        let mut shown = vec![];
        for p in pages {
            let id = p[0].as_u64().ok_or("No id")?;
            let page = self.pages.borrow().get(&id).cloned();
            let page = match (page, p[5].as_str()) {
                (Some(page), _) => page,
                (None, Some(url)) => self.create(&canvas, id, url)?,
                // It was closed here because of an error SearchIt already knows.
                (None, None) => continue,
            };
            let inside = place(p).translate(-all.min.to_vector());
            shown.push((page, inside.to_f32()));
        }
        let places = shown.iter().map(|(_, r)| r.to_i32()).collect::<Vec<_>>();
        canvas.show(shown, self.minimized.get());
        dialogs::place(&canvas.window, a["above"].as_i64(), all, &places);
        Ok(())
    }
    fn canvas(
        &self,
        events: &ActiveEventLoop,
        a: &Value,
        size: PhysicalSize<u32>,
    ) -> Result<Rc<Canvas>, String> {
        if let Some(canvas) = &*self.canvas.borrow() {
            return Ok(canvas.clone());
        }
        let canvas = Rc::new(Canvas::new(events, a["parent"].as_i64(), size)?);
        *self.canvas.borrow_mut() = Some(canvas.clone());
        Ok(canvas)
    }
    /// Shows a little text nobody sees, which loads the renderer, the fonts and the style sheets.
    fn warm(&self, canvas: &Rc<Canvas>) -> Result<(), String> {
        if !self.pages.borrow().is_empty() {
            return Ok(());
        }
        self.retire_canvas
            .set(Some(Instant::now() + Duration::from_secs(8)));
        if canvas.warm.borrow().is_some() {
            return Ok(());
        }
        let servo = self.servo.get().ok_or("Servo is not ready")?;
        let url = Url::parse(WARM).map_err(|e| e.to_string())?;
        let view = WebViewBuilder::new(servo, canvas.context.clone())
            .url(url)
            .delegate(Rc::new(Warm(Rc::downgrade(canvas))))
            .build();
        view.show();
        *canvas.warm.borrow_mut() = Some(view);
        Ok(())
    }
    fn create(
        self: &Rc<Self>,
        canvas: &Rc<Canvas>,
        id: u64,
        url: &str,
    ) -> Result<Rc<Page>, String> {
        let url = Url::parse(url).map_err(|e| e.to_string())?;
        let servo = self.servo.get().ok_or("Servo is not ready")?;
        let page = Rc::new(Page {
            id,
            app: Rc::downgrade(self),
            canvas: canvas.clone(),
            view: RefCell::default(),
            load: Cell::new(0),
            middle_click: Cell::new(None),
            tools: Default::default(),
            prompt: Default::default(),
            recorder: Default::default(),
            media: Default::default(),
            muted: Cell::new(false),
            audio: Cell::new(false),
            exceptions: RefCell::default(),
            gave_up: Cell::new(false),
            seen_blank: Cell::new(false),
            said: Cell::new(0),
        });
        let scripts = UserContentManager::new(servo);
        for script in [
            include_str!("../../src/privacy.js"),
            include_str!("../../src/fingerprint.js"),
            include_str!("../../src/typed.js"),
            include_str!("play.js"),
        ] {
            scripts.add_script(Rc::new(UserScript::new(script.to_owned(), None)));
        }
        if self.auto_reject.get() {
            let script = include_str!("../../src/auto-reject.js");
            scripts.add_script(Rc::new(UserScript::new(script.to_owned(), None)));
        }
        if self.debug.get() {
            let script = include_str!("debug.js").replace(
                "/*VIDEO_SAMPLE_MS*/30000",
                if std::env::var_os("SEARCHIT_VIDEO_BENCH").is_some() { "2000" } else { "30000" },
            );
            scripts.add_script(Rc::new(UserScript::new(script, None)));
        }
        let view = WebViewBuilder::new(servo, canvas.context.clone())
            .url(url)
            .hidpi_scale_factor(Scale::new(canvas.window.scale_factor() as f32))
            .user_content_manager(Rc::new(scripts))
            .delegate(page.clone())
            .build();
        view.notify_theme_change(self.theme());
        let proxy = self.proxy.clone();
        page.media.get_or_init(|| {
            servo_media_mediafoundation::TabMedia::new(view.id(), move || {
                let _ = proxy.send_event(Event::Media(id));
            })
        });
        *page.view.borrow_mut() = Some(view);
        self.schedule_check(&page, Duration::from_secs(12), true);
        self.pages.borrow_mut().insert(id, page.clone());
        self.retire_canvas.set(None);
        Ok(page)
    }
}
impl Canvas {
    fn new(
        events: &ActiveEventLoop,
        parent: Option<i64>,
        size: PhysicalSize<u32>,
    ) -> Result<Self, String> {
        let parent = parent.and_then(|p| NonZeroIsize::new(p as isize));
        let parent = RawWindowHandle::Win32(Win32WindowHandle::new(parent.ok_or("No parent")?));
        let look = Window::default_attributes()
            .with_visible(false)
            .with_decorations(false)
            .with_inner_size(size);
        // SAFETY: SearchIt keeps its window until this program is told to end.
        let look = unsafe { look.with_parent_window(Some(parent)) };
        let window = events.create_window(look).map_err(|e| e.to_string())?;
        let display = events.display_handle().map_err(|e| e.to_string())?;
        let handle = window.window_handle().map_err(|e| e.to_string())?;
        let vsync = Rc::new(vsync::Vsync::new());
        let context =
            WindowRenderingContext::new_with_refresh_driver(display, handle, size, vsync.clone())
                .map_err(|e| format!("{e:?}"))?;
        let _ = context.make_current();
        Ok(Canvas {
            context: Rc::new(context),
            vsync,
            painted: Cell::default(),
            waiting: Cell::default(),
            shown: RefCell::default(),
            active: Cell::default(),
            under: Cell::default(),
            mouse: Cell::default(),
            pressed: Cell::default(),
            held: Cell::default(),
            ime: RefCell::default(),
            warm: RefCell::default(),
            speed: RefCell::default(),
            window,
        })
    }
    fn resize(&self, size: PhysicalSize<u32>) {
        if self.context.size() == size {
            return;
        }
        // Any view will do, they share the context.
        let page = self.shown.borrow().first().map(|(p, _)| p.view());
        match page.or_else(|| self.warm.borrow().clone()) {
            Some(view) => view.resize(size),
            None => self.context.resize(size),
        }
    }
    fn show(&self, pages: Vec<(Rc<Page>, DeviceRect)>, minimized: bool) {
        if !pages.is_empty() && let Some(warm) = self.warm.borrow().as_ref() {
            warm.hide();
        }
        let old = self.shown.replace(pages.clone());
        for (page, _) in old {
            if !pages.iter().any(|(p, _)| p.id == page.id) {
                page.view().hide();
            }
        }
        for (page, rect) in &pages {
            page.view().set_rect(*rect);
            if minimized {
                page.view().hide();
            } else {
                page.view().show();
            }
        }
        if !pages.iter().any(|(p, _)| p.id == self.active.get())
            && let Some((page, _)) = pages.first()
        {
            self.activate(page);
        }
    }
    fn page(&self, id: u64) -> Option<Rc<Page>> {
        let shown = self.shown.borrow();
        shown.iter().find(|(p, _)| p.id == id).map(|p| p.0.clone())
    }
    /// Gives a page the keyboard.
    fn activate(&self, page: &Rc<Page>) {
        let old = self.active.replace(page.id);
        if old != page.id
            && let Some(old) = self.page(old)
        {
            old.view().set_focused(false);
        }
        page.view().set_focused(self.window.has_focus());
    }
    /// The page under the mouse and the place in it. A pressed button keeps its page.
    fn target(&self) -> Option<(Rc<Page>, DevicePoint)> {
        let at = self.mouse.get();
        let shown = self.shown.borrow();
        let (page, rect) = shown.iter().find(|(p, r)| match self.pressed.get() {
            0 => r.contains(at),
            _ => p.id == self.under.get(),
        })?;
        Some((page.clone(), at - rect.min.to_vector()))
    }
}
fn cancel(load: WebResourceLoad) {
    let answer = WebResourceResponse::new(load.request.url.clone().into_url());
    load.intercept(answer).cancel();
}
impl Page {
    fn cosmetics(&self, view: &WebView, seen: Option<&str>) {
        let (Some(app), Some(url)) = (self.app.upgrade(), view.url()) else {
            return;
        };
        if !matches!(url.scheme(), "http" | "https") || app.paused(&url) {
            return;
        }
        let Some(lists) = (*app.lists).as_ref() else {
            return;
        };
        let rules = if let Some(names) = seen {
            let mut cached = self.exceptions.borrow_mut();
            if cached.as_ref().is_none_or(|(last, _)| last != &url) {
                let exceptions = lists.main.url_cosmetic_resources(url.as_str()).exceptions;
                *cached = Some((url.clone(), exceptions));
            }
            cached.as_ref().and_then(|(_, exceptions)| lists.selectors(names, exceptions))
        } else {
            let (rules, exceptions) = lists.page_rules(url.as_str());
            *self.exceptions.borrow_mut() = Some((url.clone(), exceptions));
            Some(rules)
        };
        let Some(rules) = rules else {
            return;
        };
        let address = json!(url.as_str());
        let script = if seen.is_some() {
            if rules.as_array().is_none_or(Vec::is_empty) {
                return;
            }
            format!("if(location.href==={address})window.__searchitFilters?.({rules})")
        } else {
            let apply = include_str!("../../src/cosmetic.js")
                .replace("/*HOST*/", "host,host.onSelectors,rules");
            let scriptlets = if rules["calls"].as_array().is_some_and(|c| !c.is_empty()) {
                static CODE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
                CODE.get_or_init(|| {
                    lists::beside_exe()
                        .and_then(|dir| std::fs::read_to_string(dir.join("ubo-scriptlets.js")).ok())
                        .unwrap_or_default()
                })
                .as_str()
            } else {
                ""
            };
            // Insert untrusted URL data last, so it cannot change the template.
            include_str!("cosmetic.js")
                .replace("/*APPLY*/", &apply.replace("/*SCRIPTLETS*/", scriptlets))
                .replacen("PAGE_RULES", &rules.to_string(), 1)
                .replacen("PAGE_URL", &address.to_string(), 1)
        };
        view.evaluate_javascript(&script, |_| {});
    }

    /// The head callback normally installs the rules. Check the document before
    /// assembling and compiling the fallback. A same-URL reload can replace the
    /// document without notifying us of another LoadStatus::Started.
    fn ensure_cosmetics(&self, view: &WebView) {
        let Some(url) = view.url() else { return };
        if !matches!(url.scheme(), "http" | "https") {
            return;
        }
        let app = self.app.clone();
        let id = self.id;
        view.evaluate_javascript("typeof window.__searchitFilters === 'function'", move |result| {
            if matches!(result, Ok(JSValue::Boolean(true))) {
                return;
            }
            if let Some(app) = app.upgrade()
                && let Some(page) = app.pages.borrow().get(&id).cloned()
                && let Some(current) = page.view.borrow().clone()
                && current.url().as_ref() == Some(&url)
            {
                page.cosmetics(&current, None);
            }
        });
    }
    fn view(&self) -> WebView {
        let view = self.view.borrow();
        view.clone().expect("Only an open page is used")
    }
    fn input(&self, event: InputEvent) {
        self.view().notify_input_event(event);
    }
}
impl Canvas {
    fn input(&self, event: InputEvent) {
        if let Some(page) = self.page(self.active.get()) {
            page.input(event);
        }
    }
    fn compose(&self, state: CompositionState, data: &str) {
        self.input(InputEvent::Ime(ImeEvent::Composition(CompositionEvent {
            state,
            data: data.to_owned(),
        })));
    }
    /// SearchIt's name for a shortcut. The place of a key counts, so it works in every language.
    fn shortcut(&self, code: KeyCode) -> Option<String> {
        let name = format!("{code:?}");
        let name = match code {
            KeyCode::F11 => return Some("F11".into()),
            KeyCode::Equal | KeyCode::NumpadAdd => "+",
            KeyCode::Minus | KeyCode::NumpadSubtract => "-",
            KeyCode::Numpad0 => "0",
            KeyCode::Tab => "Tab",
            _ => name.strip_prefix("Key").or(name.strip_prefix("Digit"))?,
        };
        let held = self.held.get();
        let shift = if held.shift_key() { "Shift+" } else { "" };
        (held.control_key() && !held.alt_key()).then(|| format!("{shift}{name}"))
    }
    fn event(&self, app: &App, event: WindowEvent) {
        let active = self.page(self.active.get());
        let id = self.active.get();
        match event {
            WindowEvent::RedrawRequested => {
                if app.minimized.get() {
                    return;
                }
                if self.painted.get() {
                    self.waiting.set(true);
                    return;
                }
                // This paints every page on screen.
                if let Some((page, _)) = self.shown.borrow().first() {
                    let start = Instant::now();
                    // Servo's Painter::render binds this context before drawing.
                    page.view().paint();
                    self.context.present();
                    self.speed.borrow_mut().painted(start);
                    self.painted.set(true);
                    let proxy = app.proxy.clone();
                    self.vsync.observe_next_frame(Box::new(move || {
                        let _ = proxy.send_event(Event::Frame);
                    }));
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                for page in app.pages.borrow().values() {
                    let scale = Scale::new(scale_factor as f32);
                    page.view().set_hidpi_scale_factor(scale);
                }
            }
            WindowEvent::Focused(on) => {
                if let Some(page) = active {
                    page.view().set_focused(on);
                    if on {
                        emit(id, json!({"focus":true}));
                    }
                }
            }
            WindowEvent::ModifiersChanged(held) => self.held.set(held.state()),
            WindowEvent::KeyboardInput { event, .. } => {
                let down = event.state == ElementState::Pressed;
                let held = self.held.get();
                let mut key = keyutils::keyboard_event_from_winit(&event, held);
                if let PhysicalKey::Code(code) = event.physical_key {
                    if let Some(name) = self.shortcut(code) {
                        if matches!(name.as_str(), "F" | "P") || app.keys.borrow().contains(&name) {
                            if down {
                                emit(id, json!({"key":name}));
                            }
                            return;
                        }
                        // Copy and paste also work while the keyboard is set to another script.
                        if let Some(letter) = format!("{code:?}").strip_prefix("Key") {
                            key.event.key = Key::Character(letter.to_lowercase());
                        }
                    }
                    let back = code == KeyCode::ArrowLeft;
                    if held.alt_key() && (back || code == KeyCode::ArrowRight) {
                        if down && let Some(page) = active {
                            page.travel(back);
                        }
                        return;
                    }
                }
                self.input(InputEvent::Keyboard(key));
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let down = state == ElementState::Pressed;
                let Some((page, at)) = self.target() else {
                    return;
                };
                if down {
                    self.under.set(page.id);
                    self.pressed.set(self.pressed.get() + 1);
                    if page.id != id {
                        self.activate(&page);
                        emit(page.id, json!({"focus":true}));
                    }
                    dialogs::focus(&self.window);
                } else {
                    self.pressed.set(self.pressed.get().saturating_sub(1));
                }
                let button = match button {
                    Button::Left => MouseButton::Primary,
                    Button::Right => MouseButton::Secondary,
                    Button::Middle => MouseButton::Auxiliary,
                    Button::Back | Button::Forward => {
                        if down {
                            page.travel(button == Button::Back);
                        }
                        return;
                    }
                    Button::Other(n) => MouseButton::Other(n),
                };
                let action = match down {
                    true => MouseButtonAction::Down,
                    false => MouseButtonAction::Up,
                };
                page.middle_click.set(
                    (!down && button == MouseButton::Auxiliary).then(Instant::now),
                );
                let click = MouseButtonEvent::new(action, button, at.into());
                page.input(InputEvent::MouseButton(click));
            }
            WindowEvent::CursorMoved { position, .. } => {
                let at = DevicePoint::new(position.x as f32, position.y as f32);
                self.mouse.set(at);
                let target = self.target();
                self.under(target.as_ref().map_or(0, |(p, _)| p.id));
                if let Some((page, at)) = target {
                    page.input(InputEvent::MouseMove(MouseMoveEvent::new(at.into())));
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.under(0);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (x, y) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x as f64 * 76., y as f64 * 76.),
                    MouseScrollDelta::PixelDelta(d) => (d.x, d.y),
                };
                let held = self.held.get();
                let Some((page, at)) = self.target() else {
                    return;
                };
                if held.control_key() {
                    let view = page.view();
                    let zoom = (view.page_zoom() + if y > 0. { 0.1 } else { -0.1 }).clamp(0.25, 5.);
                    view.set_page_zoom(zoom);
                    emit(page.id, json!({"zoom":zoom}));
                    return;
                }
                let mut keys = Modifiers::empty();
                keys.set(Modifiers::SHIFT, held.shift_key());
                let delta = WheelDelta {
                    x,
                    y,
                    z: 0.,
                    mode: WheelMode::DeltaPixel,
                };
                page.input(InputEvent::Wheel(WheelEvent::new(delta, at.into(), keys)));
            }
            WindowEvent::Ime(ime) => match ime {
                Ime::Enabled => self.compose(CompositionState::Start, ""),
                Ime::Preedit(text, _) => self.compose(CompositionState::Update, &text),
                Ime::Commit(text) => {
                    self.compose(CompositionState::Update, &text);
                    self.compose(CompositionState::End, &text);
                }
                Ime::Disabled => {}
            },
            _ => {}
        }
    }
    /// Remembers the page under the mouse, and tells the last one that the mouse left.
    fn under(&self, id: u64) {
        let old = self.under.replace(id);
        if old != id
            && let Some(page) = self.page(old)
        {
            let left = MouseLeftViewportEvent::default();
            page.input(InputEvent::MouseLeftViewport(left));
        }
    }
}
impl Speed {
    fn painted(&mut self, start: Instant) {
        self.slowest_paint = self.slowest_paint.max(start.elapsed());
        if let Some(gap) = self.last.replace(start).map(|t| (start - t).as_millis())
            && let Some(i) = [20, 40, 100, 250].iter().position(|most| gap <= *most)
        {
            self.gaps[i] += 1;
        }
    }
}
impl Page {
    fn travel(&self, back: bool) {
        let view = self.view();
        if back && view.can_go_back() {
            view.go_back(1);
        } else if !back && view.can_go_forward() {
            view.go_forward(1);
        }
    }
    /// Where this page starts in the window.
    fn corner(&self) -> euclid::Vector2D<i32, DevicePixel> {
        let shown = self.canvas.shown.borrow();
        let place = shown.iter().find(|(p, _)| p.id == self.id);
        place.map_or(Default::default(), |(_, r)| r.min.to_i32().to_vector())
    }
    /// Reports a page that Servo cannot show properly, so SearchIt opens it in WebView2.
    fn check(self: &Rc<Self>) {
        let id = self.id;
        let current = Rc::downgrade(self);
        let load = self.load.get();
        let done = self.view().load_status() == LoadStatus::Complete;
        // Removing the standby pipeline while building the first display list
        // can stall input. Release it here, after the visible page has loaded.
        if done && self.canvas.page(id).is_some() {
            self.canvas.warm.take();
        }
        let app = self.app.clone();
        self.view()
            .evaluate_javascript(include_str!("check.js"), move |r| {
                if let Ok(JSValue::String(why)) = r
                    && !why.is_empty()
                {
                    // A slow script can answer after this tab has navigated or changed engines.
                    let (Some(app), Some(page)) = (app.upgrade(), current.upgrade()) else {
                        return;
                    };
                    if page.load.get() != load || page.view.borrow().is_none() {
                        return;
                    }
                    if why == "blank" && !page.seen_blank.replace(true) {
                        app.after(&page, Duration::from_secs(4));
                        return;
                    }
                    emit(id, json!({"broken":why,"done":done}));
                }
            });
    }
}
impl WebViewDelegate for Page {
    fn notify_new_frame_ready(&self, _: WebView) {
        // All split panes share one swap chain. While a frame is in flight,
        // remember the next one without sending redundant redraws to Windows.
        if self.canvas.painted.get() {
            self.canvas.waiting.set(true);
        } else {
            self.canvas.window.request_redraw();
        }
    }
    fn notify_url_changed(&self, _: WebView, url: Url) {
        emit(self.id, json!({"url":url.as_str()}));
        // Some sites change their address without loading anything. A page that loads is checked later.
        if self.view().load_status() == LoadStatus::Complete
            && let Some(app) = self.app.upgrade()
        {
            app.after(self, Duration::from_millis(2500));
        }
    }
    fn notify_page_title_changed(&self, _: WebView, title: Option<String>) {
        emit(self.id, json!({"title":title.unwrap_or_default()}));
    }
    fn notify_traversal_complete(&self, view: WebView, _: TraversalId) {
        // A restored document can still have a sheet the user undid while away.
        self.hide_removed(&view, true);
    }
    fn notify_load_status_changed(&self, view: WebView, status: LoadStatus) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        match status {
            LoadStatus::Started => {
                self.tools.reset();
                self.media.get().unwrap().speed(None);
                self.prompt.take();
                app.close_picture(self.id);
                self.load.set(self.load.get() + 1);
                self.said.set(0);
                self.gave_up.set(false);
                self.seen_blank.set(false);
                emit(self.id, json!({"loading":true}));
                app.schedule_check(self, Duration::from_secs(12), true);
            }
            LoadStatus::HeadParsed => {
                self.hide_removed(&view, false);
                self.cosmetics(&view, None);
            }
            LoadStatus::Complete | LoadStatus::Stopped => {
                self.hide_removed(&view, false);
                self.ensure_cosmetics(&view);
                let url = view.url().map(String::from).unwrap_or_default();
                emit(self.id, json!({"loaded":url}));
                app.after(self, Duration::from_millis(800));
            }
        }
    }
    fn notify_history_changed(&self, _: WebView, list: Vec<Url>, now: usize) {
        emit(
            self.id,
            json!({"back":now > 0,"forward":now + 1 < list.len()}),
        );
    }
    fn notify_cursor_changed(&self, _: WebView, cursor: Cursor) {
        if self.canvas.under.get() != self.id {
            return;
        }
        let window = &self.canvas.window;
        // Both sides use the names CSS gives them: EwResize is "ew-resize".
        let mut name = String::new();
        for c in format!("{cursor:?}").chars() {
            if c.is_uppercase() && !name.is_empty() {
                name.push('-');
            }
            name.push(c.to_ascii_lowercase());
        }
        window.set_cursor_visible(name != "none");
        window.set_cursor(name.parse::<CursorIcon>().unwrap_or_default());
    }
    fn notify_favicon_changed(&self, view: WebView) {
        if let Some(png) = view.favicon().and_then(|i| dialogs::png(&i)) {
            emit(self.id, json!({"icon":png}));
        }
    }
    fn notify_fullscreen_state_changed(&self, _: WebView, full: bool) {
        emit(self.id, json!({"full":full}));
    }
    fn show_console_message(&self, view: WebView, _: ConsoleLogLevel, text: String) {
        if self.tool_message(&view, &text) {
            return;
        }
        if let Some(names) = text.strip_prefix("searchit:hide ") {
            if names.len() <= 128 * 1024 {
                self.cosmetics(&view, Some(names));
            }
            return;
        }
        // From debug.js.
        if let Some(entry) = text.strip_prefix("searchit:log ") {
            self.said.set(self.said.get() + 1);
            if self.said.get() <= 200
                && self.app.upgrade().is_some_and(|a| a.debug.get())
                && let Ok(entry) = serde_json::from_str::<Value>(entry)
            {
                emit(self.id, json!({"log":entry}));
            }
            return;
        }
        // From play.js.
        if let Some(what) = text.strip_prefix("searchit:cannot-play ")
            && let Some((at, lasting)) = what.split_once(' ')
            && let Ok(at) = at.parse::<f64>()
            && !self.gave_up.replace(true)
        {
            emit(
                self.id,
                json!({"broken":"video","done":lasting == "true","at":at}),
            );
        }
    }
    fn notify_crashed(&self, _: WebView, why: String, _: Option<String>) {
        eprintln!("Page crashed: {why}");
        emit(self.id, json!({"broken":"crash","done":true}));
    }
    fn request_create_new(&self, _: WebView, request: CreateNewWebViewRequest) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let context = Rc::new(
            self.canvas
                .context
                .offscreen_context(PhysicalSize::new(1, 1)),
        );
        // Capture the gesture before the popup starts its asynchronous load.
        let background = self.middle_click.take().is_some_and(|at| at.elapsed() < Duration::from_secs(1));
        let popup = Rc::new(Popup(self.id, self.app.clone(), background));
        let view = request.builder(context).delegate(popup).build();
        app.popups.borrow_mut().push((self.id, view));
    }
    fn show_embedder_control(&self, _: WebView, control: EmbedderControl) {
        if let EmbedderControl::InputMethod(field) = &control {
            let canvas = &self.canvas;
            *canvas.ime.borrow_mut() = Some((self.id, field.id()));
            let at = field.position().translate(self.corner());
            let size = PhysicalSize::new(at.width().max(1) as u32, at.height().max(1) as u32);
            let corner = dpi::PhysicalPosition::new(at.min.x, at.min.y);
            canvas.window.set_ime_allowed(true);
            canvas.window.set_ime_cursor_area(corner, size);
        } else if let Some(app) = self.app.upgrade() {
            app.controls.borrow_mut().push((self.id, control));
        }
    }
    fn hide_embedder_control(&self, _: WebView, id: EmbedderControlId) {
        let canvas = &self.canvas;
        let mine = canvas.ime.borrow_mut().take_if(|i| *i == (self.id, id));
        if mine.is_some() {
            canvas.window.set_ime_allowed(false);
        }
    }
    fn load_web_resource(&self, view: WebView, load: WebResourceLoad) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        if load.request.is_for_main_frame {
            let url = load.request.url.as_url().clone();
            let danger = (*app.lists)
                .as_ref()
                .is_some_and(|l| l.threat(url.as_str()));
            // WebView2 shows the warning page.
            if let Some(why) = elsewhere(&url).or(danger.then_some("switch")) {
                cancel(load);
                let mut event = json!({});
                event[why] = url.as_str().into();
                emit(self.id, event);
            }
            return;
        }
        app.filter(view.url(), load);
    }
}
/// The hidden view that gets things ready. Windows sends no paint requests for a hidden window.
struct Warm(Weak<Canvas>);
impl WebViewDelegate for Warm {
    fn notify_new_frame_ready(&self, view: WebView) {
        if let Some(canvas) = self.0.upgrade()
            && canvas.shown.borrow().is_empty()
        {
            view.paint();
        }
    }
}
/// A new window, which lives until its first request tells the address.
struct Popup(u64, Weak<App>, bool);
impl WebViewDelegate for Popup {
    fn load_web_resource(&self, _: WebView, load: WebResourceLoad) {
        if load.request.is_for_main_frame && matches!(load.request.url.scheme(), "http" | "https") {
            let opener = self
                .1
                .upgrade()
                .and_then(|app| app.pages.borrow().get(&self.0)?.view().url());
            emit(
                self.0,
                json!({"popup":load.request.url.as_str(),"opener":opener.as_ref().map(Url::as_str),"background":self.2}),
            );
            cancel(load);
            if let Some(app) = self.1.upgrade() {
                let done = json!({"op":"popped","id":self.0});
                let _ = app.proxy.send_event(Event::Command(done));
            }
        }
    }
}

struct Shell {
    app: Rc<App>,
    options: Option<(Opts, Preferences)>,
}
impl ApplicationHandler<Event> for Shell {
    fn resumed(&mut self, _: &ActiveEventLoop) {
        if let Some((opts, prefs)) = self.options.take() {
            let servo = ServoBuilder::default()
                .opts(opts)
                .preferences(prefs)
                .event_loop_waker(Box::new(Waker(self.app.proxy.clone())))
                .build();
            let _ = self.app.servo.set(servo);
            emit(0, json!({"ready":true}));
        }
    }
    fn user_event(&mut self, events: &ActiveEventLoop, event: Event) {
        match event {
            Event::Picture(id) => {
                if let Some(p) = self.app.picture.borrow().as_ref().filter(|p| p.id == id) {
                    p.redraw();
                }
            }
            Event::Media(id) => {
                if let Some(page) = self.app.pages.borrow().get(&id) {
                    let audio = page.media.get().unwrap().audible();
                    if page.audio.replace(audio) != audio {
                        emit(id, json!({"audio":audio}));
                    }
                    self.app.picture.borrow_mut().take_if(|p| p.id == id && !p.source.active());
                }
            }
            Event::Wake => {
                // Messages arriving during the spin must schedule another pass.
                WAKE_PENDING.swap(false, Ordering::AcqRel);
                if let Some(servo) = self.app.servo.get() {
                    servo.spin_event_loop();
                }
                let controls = self.app.controls.take();
                for (id, control) in controls {
                    let page = self.app.pages.borrow().get(&id).cloned();
                    if let Some(page) = page {
                        if let EmbedderControl::SimpleDialog(SimpleDialog::Prompt(dialog)) = control {
                            emit(id, json!({"prompt":dialog.message(),"default":dialog.current_value()}));
                            page.prompt.replace(Some(dialog));
                        } else {
                            dialogs::show(&page.canvas.window, page.corner(), control);
                        }
                    }
                }
            }
            Event::Frame => {
                if let Some(canvas) = &*self.app.canvas.borrow() {
                    canvas.painted.set(false);
                    if canvas.waiting.take() {
                        canvas.window.request_redraw();
                    }
                }
            }
            Event::Command(a) if a["op"] == "popped" => {
                let id = a["id"].as_u64().unwrap_or(0);
                let gone = self.app.popups.borrow().iter().position(|p| p.0 == id);
                let gone = gone.map(|i| self.app.popups.borrow_mut().remove(i));
                drop(gone);
            }
            Event::Command(a) => {
                if let Err(e) = self.app.command(events, &a) {
                    eprintln!("{e}");
                    let id = a["id"].as_u64().unwrap_or(0);
                    emit(id, json!({"broken":"crash","done":true}));
                }
            }
            Event::Quit => events.exit(),
        }
    }
    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        let app = &self.app;
        let now = Instant::now();
        loop {
            let due = app.checks.borrow_mut().pop_if(|check| check.0 <= now);
            let Some((_, id, load, _)) = due else { break };
            let page = app.pages.borrow().get(&id).cloned();
            if let Some(page) = page.filter(|p| p.load.get() == load) {
                page.check();
            }
        }
        if app.next_measure.get().is_some_and(|at| at <= now) {
            app.next_measure.set(Some(now + Duration::from_secs(5)));
            app.measure();
        }
        if app.retire_canvas.get().is_some_and(|at| at <= now) {
            app.retire_canvas.set(None);
            if app.pages.borrow().is_empty() && app.popups.borrow().is_empty() {
                // Drop the last view before its native window. Servo itself
                // stays alive, including the container's cookies and storage.
                if let Some(canvas) = app.canvas.take() {
                    canvas.warm.take();
                }
            }
        }
        let check = app.checks.borrow().last().map(|check| check.0);
        let next = check
            .into_iter()
            .chain(app.next_measure.get())
            .chain(app.retire_canvas.get())
            .min();
        events.set_control_flow(next.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
    fn window_event(&mut self, _: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if self.picture_event(id, &event) {
            return;
        }
        let canvas = self.app.canvas.borrow().clone();
        if let Some(canvas) = canvas.filter(|canvas| canvas.window.id() == id) {
            canvas.event(&self.app, event);
        }
    }
}
/// Servo's own errors, which SearchIt puts in its debug log.
struct Errors;
impl log::Log for Errors {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }
    fn log(&self, record: &log::Record) {
        eprintln!("{}: {}", record.target(), record.args());
    }
    fn flush(&self) {}
}
/// Called once on the main thread of `searchit.exe --servo-renderer <folder>`.
/// Only an exit code crosses the DLL boundary.
#[unsafe(no_mangle)]
pub extern "system" fn searchit_renderer_v1() -> i32 {
    match run_renderer() {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("Servo: {error}");
            1
        }
    }
}

fn run_renderer() -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args().skip(2).collect::<Vec<_>>();
    let folder = args.first().ok_or("SearchIt starts this program")?;
    let flag = |k: &str| args.iter().any(|a| a == k);
    if log::set_logger(&Errors).is_ok() {
        log::set_max_level(log::LevelFilter::Error);
    }
    let full = !flag("--basic");
    let lists = std::thread::spawn(move || lists::load(full));
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let mut prefs = Preferences::default();
    for name in FEATURES {
        prefs.set_value(name, PrefValue::Bool(true));
    }
    // Windows has a setting for people who do not want things to glide.
    let mut animations = BOOL(1);
    // SAFETY: Windows writes one BOOL for this question.
    let _ = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut animations).cast()),
            Default::default(),
        )
    };
    prefs.gfx_smooth_wheel_scrolling_enabled = animations.as_bool();
    prefs.layout_threads = cores::layout_threads();
    // Going back this far is instant. Older pages load again: each kept page takes about 70 MB.
    prefs.session_history_max_length = 2;
    prefs.network_http_cache_size = 192;
    // Keep room for small scripts to start quickly. Taper growth between
    // 32 and 80 MiB so video pages collect transient objects sooner.
    prefs.js_mem_gc_high_frequency_heap_growth_max = 175;
    prefs.js_mem_gc_high_frequency_low_limit_mb = 32;
    prefs.js_mem_gc_high_frequency_high_limit_mb = 80;
    prefs.js_mem_gc_high_frequency_heap_growth_min = 125;
    prefs.js_mem_gc_low_frequency_heap_growth = 125;
    prefs.js_mem_gc_malloc_threshold_base_mb = 24;
    // Let idle runtimes return their last completely empty GC chunk.
    prefs.js_mem_gc_empty_chunk_count_min = 0;
    // Servo ignores this in private windows.
    let cache = std::path::Path::new(folder).join("http-cache.sqlite3");
    prefs.network_http_disk_cache = cache.to_string_lossy().into_owned();
    let opts = Opts {
        config_dir: Some(folder.into()),
        temporary_storage: flag("--private"),
        ..Opts::default()
    };
    let events = EventLoop::<Event>::with_user_event().build()?;
    let proxy = events.create_proxy();
    let input = proxy.clone();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if let Ok(a) = serde_json::from_str(&line) {
                let _ = input.send_event(Event::Command(a));
            }
        }
        let _ = input.send_event(Event::Quit);
    });
    let app = Rc::new(App {
        servo: OnceCell::new(),
        proxy,
        lists: LazyCell::new(Box::new(|| lists.join().ok().flatten())),
        canvas: RefCell::default(),
        retire_canvas: Cell::default(),
        minimized: Cell::default(),
        auto_reject: Cell::new(true),
        debug: Cell::default(),
        checks: RefCell::default(),
        next_measure: Cell::default(),
        ticks: Cell::default(),
        pages: RefCell::default(),
        sessions: RefCell::default(),
        popups: RefCell::default(),
        controls: RefCell::default(),
        keys: RefCell::default(),
        paused: RefCell::default(),
        hidden: Default::default(),
        picture: Default::default(),
        dark: Cell::new(false),
    });
    let mut shell = Shell {
        app: app.clone(),
        options: Some((opts, prefs)),
    };
    events.run_app(&mut shell)?;
    app.canvas.take().inspect(|c| c.shown.borrow_mut().clear());
    for page in app.pages.take().into_values() {
        page.view.take();
    }
    app.popups.take();
    if let Some(servo) = app.servo.get() {
        app.sessions.borrow_mut().forget(servo.site_data_manager());
    }
    Ok(())
}
