use crate::lists::Engines;
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    collections::{HashSet, VecDeque},
    rc::Rc,
    thread::JoinHandle,
};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::Win32::{
    Foundation::{DISP_E_MEMBERNOTFOUND, DISP_E_UNKNOWNNAME, E_NOTIMPL},
    System::{
        Com::{DISPATCH_FLAGS, DISPPARAMS, EXCEPINFO, IDispatch, IDispatch_Impl, ITypeInfo},
        Variant::VARIANT,
    },
};
use windows_core::{BSTR, GUID, HSTRING, Interface, PCWSTR, PWSTR};
use wry::{WebView, WebViewExtWindows};

pub use crate::lists::decode;
use crate::lists::{HOSTS, blocked_host};
pub fn blocked_url(s: &str) -> bool {
    url::Url::parse(s).is_ok_and(|u| blocked_host(u.host_str().unwrap_or("")))
}

thread_local! {
    static FULL: Cell<bool> = const { Cell::new(true) };
    static ENGINES: RefCell<Option<Option<Rc<Engines>>>> = const { RefCell::new(None) };
    /// Lists being read on another thread.
    static LOADING: RefCell<Option<JoinHandle<Option<Engines>>>> = const { RefCell::new(None) };
    /// Sites where the user switched blocking off.
    static PAUSED: RefCell<HashSet<String>> = RefCell::default();
    /// Whether this window may leave requests to Edge, and whether it counts them instead.
    static EDGE: Cell<bool> = const { Cell::new(false) };
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    /// What the lists say about the last pages and frames, by their whole address, because an
    /// exception may name only a part of a site.
    static PAGES: RefCell<VecDeque<(String, Rc<Page>)>> = RefCell::default();
}
struct Page {
    /// What cosmetic.js gets, as JSON.
    rules: String,
    calls: Value,
    exceptions: HashSet<String>,
}
/// A page is looked up as it is requested, as it starts and for the names it uses, so remember it.
fn page(url: &str) -> Option<Rc<Page>> {
    let known = PAGES.with_borrow(|p| p.iter().find(|p| p.0 == url).map(|p| p.1.clone()));
    if known.is_some() {
        return known;
    }
    let (mut rules, exceptions) = engines()?.page_rules(url);
    let calls = rules.as_object_mut()?.remove("calls")?;
    let page = Rc::new(Page {
        rules: rules.to_string(),
        calls,
        exceptions,
    });
    PAGES.with_borrow_mut(|p| {
        p.truncate(63);
        p.push_front((url.to_owned(), page.clone()));
    });
    Some(page)
}
fn engines() -> Option<Rc<Engines>> {
    ENGINES.with_borrow_mut(|e| {
        e.get_or_insert_with(|| {
            let loading = LOADING.take().and_then(|l| l.join().ok());
            loading
                .unwrap_or_else(|| crate::lists::load(FULL.get()))
                .map(Rc::new)
        })
        .clone()
    })
}
/// Starts reading the lists, so they are there when the first page is.
pub fn prepare() {
    if ENGINES.with_borrow(Option::is_none) && LOADING.with_borrow(Option::is_none) {
        let full = FULL.get();
        LOADING.set(Some(std::thread::spawn(move || crate::lists::load(full))));
    }
}
/// Forgets the loaded lists, so the next request uses the newest ones.
pub fn reload() {
    clear_scriptlets();
    ENGINES.set(None);
    LOADING.set(None);
}
/// The rules Edge should apply by itself, unless every request has to come here.
pub fn edge_rules() -> crate::edge::Wanted {
    if !EDGE.get() || COUNTING.get() {
        return None;
    }
    let rules = engines()?.edge.clone()?;
    Some((rules, PAUSED.with_borrow(|p| p.iter().cloned().collect())))
}
/// Gives Edge the current rules in every open profile. With `now` this may interrupt pages that
/// are opening. `done` runs once, after the last one.
pub fn hand_over(now: bool, done: impl FnOnce() + 'static) {
    let profiles = crate::edge::profiles();
    let (left, done) = (Rc::new(Cell::new(profiles.len())), Rc::new(Cell::new(Some(done))));
    if profiles.is_empty() && let Some(done) = done.take() {
        done();
    }
    for data in profiles {
        let (left, done) = (left.clone(), done.clone());
        let ready = move || {
            left.set(left.get() - 1);
            if left.get() == 0 && let Some(done) = done.take() {
                done();
            }
        };
        crate::edge::sync(&data, now, Some(Box::new(ready)));
    }
}
/// The blocking dashboard only knows requests that come to this process.
pub fn set_counting(on: bool) {
    if COUNTING.replace(on) != on {
        hand_over(true, || {});
    }
}
/// Chooses between everything uBlock Origin's lists offer and plain EasyList with EasyPrivacy.
/// Returns whether that changed.
pub fn set_full(on: bool) -> bool {
    let changed = FULL.replace(on) != on;
    if changed {
        reload();
    }
    changed
}
/// `done` runs once the new choice holds for the next page.
pub fn pause(sites: HashSet<String>, done: impl FnOnce() + 'static) {
    PAUSED.set(sites);
    clear_scriptlets();
    hand_over(true, done);
}
fn paused(url: &str) -> bool {
    PAUSED.with_borrow(|sites| {
        !sites.is_empty()
            && url::Url::parse(url).is_ok_and(|u| {
                sites.contains(u.host_str().unwrap_or("").trim_start_matches("www."))
            })
    })
}
/// Whether a page may not open this address in a new window.
pub fn popup(url: &str, opener: &str) -> bool {
    if paused(opener) {
        return false;
    }
    blocked_url(url)
        || engines().filter(|_| FULL.get()).is_some_and(|e| {
            e.popups.as_ref().is_some_and(|p| {
                adblock::request::Request::new(url, opener, "document", "get")
                    .is_ok_and(|r| p.check_network_request(&r).should_block())
            })
        })
}
fn text(read: impl FnOnce(*mut PWSTR) -> windows_core::Result<()>) -> windows_core::Result<String> {
    let mut raw = PWSTR::null();
    read(&mut raw)?;
    Ok(take_pwstr(raw))
}
const BLOCKED_PAGE: &str = "<!doctype html><meta charset=utf-8><title>Blocked</title><style>:root{color-scheme:light dark}body{font:16px system-ui;max-width:32em;margin:15vh auto;padding:0 1em}</style><h1>SearchIt blocked this page</h1><p>A filter list names it as dangerous or as an advertising address.<p>To open it anyway, choose the site name in the address bar, switch <b>Ad blocking</b> off for this site and reload.";
fn respond(
    env: &ICoreWebView2Environment,
    args: &ICoreWebView2WebResourceRequestedEventArgs,
    status: (i32, &str),
    kind: &str,
    body: &[u8],
) -> windows_core::Result<()> {
    unsafe {
        let stream = windows::Win32::UI::Shell::SHCreateMemStream(Some(body));
        let headers = if kind.is_empty() {
            HSTRING::new()
        } else {
            HSTRING::from(format!(
                "Content-Type: {kind}\r\nAccess-Control-Allow-Origin: *"
            ))
        };
        let response = env.CreateWebResourceResponse(
            stream.as_ref(),
            status.0,
            &HSTRING::from(status.1),
            &headers,
        )?;
        args.SetResponse(&response)
    }
}
/// Filters the requests of a page. `lists` adds EasyList and EasyPrivacy, which send every request
/// through this process, so leave them out where uBlock Origin already applies them. Edge takes
/// most requests over in the profile folder `edge`, for as long as the returned page lives. The flag
/// says whether the page opens an address at once.
pub fn install(
    view: &WebView,
    policy: Rc<Policy>,
    lists: bool,
    edge: Option<(&std::path::Path, bool)>,
    first: &str,
) -> windows_core::Result<Option<Rc<crate::edge::Page>>> {
    let core = view.webview();
    let env = view.environment();
    // Only send candidate requests across the WebView2 COM boundary.
    unsafe {
        // The lists may be replaced later, so only note that there are any.
        let lists = lists && engines().is_some();
        let all =
            lists || !policy.allow.is_empty() || !policy.disabled.is_empty() || policy.readonly;
        // data: and blob: requests only matter to read-only and disabled types, so leave them out
        // otherwise and spare each the round trip to this process.
        let patterns: Vec<String> = if !policy.readonly && policy.disabled.is_empty() && all {
            vec![crate::edge::WEB.into()]
        } else if all {
            vec!["*".into()]
        } else {
            HOSTS.split_whitespace().map(|h| format!("*{h}*")).collect()
        };
        for pattern in patterns {
            crate::edge::filter(&core, &pattern, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
        }
        let plain = lists && !policy.readonly && policy.disabled.is_empty() && policy.allow.is_empty();
        let mut token = 0;
        // SourceChanged also covers redirects and same-document changes. Keep
        // only the origin since the filter engine uses the source hostname.
        let source = Rc::new(RefCell::new(String::new()));
        // The page being opened, to tell it from the frames inside a page.
        let opening = Rc::new(RefCell::new(String::new()));
        let scriptlets = Scriptlets::new(core.clone());
        if lists {
            if FULL.get() {
                pages(&core, opening.clone(), scriptlets.clone())?;
                // The first page of a new tab opens too early for a script added once it starts.
                if !paused(first) {
                    scriptlets.prepare(first);
                }
            }
            let current = source.clone();
            core.add_SourceChanged(
                &SourceChangedEventHandler::create(Box::new(move |sender, _| {
                    if let Some(core) = sender {
                        let mut raw = PWSTR::null();
                        core.Source(&mut raw)?;
                        let url = take_pwstr(raw);
                        *current.borrow_mut() = url::Url::parse(&url)
                            .ok()
                            .filter(|u| matches!(u.scheme(), "http" | "https"))
                            .map(|u| u.origin().ascii_serialization())
                            .unwrap_or(url);
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        }
        core.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut uri = PWSTR::null();
                    let request = args.Request()?;
                    request.Uri(&mut uri)?;
                    let url = take_pwstr(uri);
                    let http = url.starts_with("https://") || url.starts_with("http://");
                    if !http && !policy.readonly && policy.disabled.is_empty() {
                        return Ok(());
                    }
                    let mut kind = COREWEBVIEW2_WEB_RESOURCE_CONTEXT::default();
                    args.ResourceContext(&mut kind)?;
                    let mut method = PWSTR::null();
                    request.Method(&mut method)?;
                    let method = take_pwstr(method);
                    let resource = match kind {
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => "images",
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT => "fonts",
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA => "media",
                        _ => "",
                    };
                    let mut blocked = false;
                    let denied = policy.disabled.contains(resource)
                        || (policy.readonly
                            && !matches!(method.as_str(), "GET" | "HEAD" | "OPTIONS"))
                        || (http
                            && url::Url::parse(&url).map_or(!policy.allow.is_empty(), |u| {
                                let host = u.host_str().unwrap_or("");
                                blocked = blocked_host(host) && !paused(&source.borrow());
                                blocked || (!policy.allow.is_empty() && !policy.allow.contains(host))
                            }));
                    if denied {
                        if blocked {
                            crate::block_stats::record(&source.borrow(), &url, "host rule");
                        }
                        return respond(&env, &args, (403, "Blocked"), "", b"");
                    }
                    let Some(engines) = engines().filter(|_| http && lists) else {
                        return Ok(());
                    };
                    let full = engines.popups.is_some();
                    let document = kind == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT;
                    let top = document && (!full || same_page(&url, &opening.borrow()));
                    let page = if top {
                        url.clone()
                    } else {
                        source.borrow().clone()
                    };
                    if paused(&page) {
                        return Ok(());
                    }
                    let ty = match kind {
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => "image",
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT => "font",
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA => "media",
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => "script",
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET => "stylesheet",
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING => "ping",
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET => "websocket",
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT if top => "document",
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT => "subdocument",
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST
                        | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH => "xmlhttprequest",
                        _ => "other",
                    };
                    // Requests of a frame count as its own, not as those of the page around it.
                    let from = if full && !document {
                        let headers = request.Headers()?;
                        text(|p| headers.GetHeader(&HSTRING::from("Referer"), p)).ok()
                    } else {
                        None
                    };
                    let from = from.filter(|s| !s.is_empty()).unwrap_or(page);
                    let Ok(asked) = adblock::request::Request::new(&url, &from, ty, &method) else {
                        return Ok(());
                    };
                    let found = engines.main.check_network_request_subset(
                        &asked,
                        top && engines.threat(&url),
                        false,
                    );
                    if !found.should_block() {
                        if let Some(clean) = found.rewritten_url.filter(|_| full) {
                            request.SetUri(&HSTRING::from(clean))?;
                        }
                        if document && full {
                            scriptlets.prepare(&url);
                        }
                        return Ok(());
                    }
                    let site = source.borrow();
                    crate::block_stats::record(if top { &url } else { &site }, &url, ty);
                    drop(site);
                    if top && full {
                        let html = BLOCKED_PAGE.as_bytes();
                        return respond(&env, &args, (403, "Blocked"), "text/html", html);
                    }
                    // A harmless stand-in keeps pages working that wait for the blocked file.
                    let stand_in = found
                        .redirect
                        .as_deref()
                        .and_then(|r| r.strip_prefix("data:")?.split_once(";base64,"));
                    match stand_in {
                        Some((kind, data)) => {
                            respond(&env, &args, (200, "OK"), kind, &decode(data))
                        }
                        None => respond(&env, &args, (403, "Blocked"), "", b""),
                    }
                } else {
                    Ok(())
                }
            })),
            &mut token,
        )?;
        let Some((data, opens)) = edge else {
            return Ok(None);
        };
        EDGE.set(plain);
        crate::edge::Page::new(core, data, opens).map(Some)
    }
}

fn same_page(a: &str, b: &str) -> bool {
    let bare = |s: &str| {
        s.split('#')
            .next()
            .unwrap_or("")
            .trim_end_matches('/')
            .to_owned()
    };
    bare(a) == bare(b)
}
/// Answers the script in each page, which asks for the rules of its site before the page starts.
/// Only a direct call is early enough: a script added while a page opens often comes too late.
#[windows_core::implement(IDispatch)]
struct Rules {
    core: ICoreWebView2,
    scriptlets: Rc<Scriptlets>,
    frame: bool,
    /// The address asked about last, and its number.
    asked: RefCell<(i32, String)>,
}
impl Rules {
    fn page(&self, url: &str) -> Option<Rc<Page>> {
        let paused = if !self.frame {
            paused(url)
        } else if PAUSED.with_borrow(HashSet::is_empty) {
            false
        } else {
            paused(&unsafe { text(|p| self.core.Source(p)) }.ok()?)
        };
        (crate::web_url(url) && !paused).then(|| page(url))?
    }
    fn rules(&self, url: &str) -> Option<String> {
        let page = self.page(url)?;
        let late = match &*self.scriptlets.late.borrow() {
            Some(late) => host(url).is_some_and(|h| late.contains(&h)),
            None => false,
        };
        if !self.frame {
            self.scriptlets.late.take();
        }
        if (late || !host(url).is_some_and(|h| self.scriptlets.has(&h)))
            && let Some(code) = scriptlets(&page.calls)
        {
            return Some(format!("{{\"code\":{},{}", json!(code), &page.rules[1..]));
        }
        Some(page.rules.clone())
    }
    fn hide(&self, url: &str, seen: &str) -> Option<String> {
        let page = self.page(url)?;
        Some(engines()?.selectors(seen, &page.exceptions)?.to_string())
    }
}
const HIDE: i32 = 1;
impl IDispatch_Impl for Rules_Impl {
    fn GetTypeInfoCount(&self) -> windows_core::Result<u32> {
        Ok(0)
    }
    fn GetTypeInfo(&self, _: u32, _: u32) -> windows_core::Result<ITypeInfo> {
        Err(E_NOTIMPL.into())
    }
    fn GetIDsOfNames(
        &self,
        _: *const GUID,
        names: *const PCWSTR,
        count: u32,
        _: u32,
        ids: *mut i32,
    ) -> windows_core::Result<()> {
        if count == 0 || names.is_null() || ids.is_null() {
            return Err(DISP_E_UNKNOWNNAME.into());
        }
        unsafe {
            *ids = match (*names).to_string().as_deref() {
                Ok("hide") => HIDE,
                // Reading a value named like the page takes one trip less than calling a method.
                // A new number each time, as the runtime may remember the number of a name.
                Ok(url) if url.starts_with("http") => {
                    let mut asked = self.asked.borrow_mut();
                    if asked.1 != url {
                        *asked = (asked.0.wrapping_add(1).max(HIDE + 1), url.to_owned());
                    }
                    asked.0
                }
                _ => return Err(DISP_E_UNKNOWNNAME.into()),
            };
        }
        Ok(())
    }
    fn Invoke(
        &self,
        id: i32,
        _: *const GUID,
        _: u32,
        _: DISPATCH_FLAGS,
        params: *const DISPPARAMS,
        result: *mut VARIANT,
        _: *mut EXCEPINFO,
        _: *mut u32,
    ) -> windows_core::Result<()> {
        // Pages can call this too, so take nothing for granted. Arguments come last to first.
        let args = unsafe {
            params
                .as_ref()
                .filter(|p| !p.rgvarg.is_null())
                .map_or(&[][..], |p| {
                    std::slice::from_raw_parts(p.rgvarg, p.cArgs as usize)
                })
        };
        let arg = |i: usize| {
            args.iter()
                .rev()
                .nth(i)
                .and_then(|v| BSTR::try_from(v).ok())
                .map(|s| s.to_string())
                .unwrap_or_default()
        };
        let asked = self.asked.borrow().clone();
        let answer = if id == HIDE && !args.is_empty() {
            self.hide(&arg(0), &arg(1))
        } else if id > HIDE && id == asked.0 && args.is_empty() {
            self.rules(&asked.1)
        } else {
            // The runtime first asks for a value named "hide". This says it is a method.
            return Err(DISP_E_MEMBERNOTFOUND.into());
        };
        if !result.is_null() {
            unsafe { result.write(VARIANT::from(answer.as_deref().unwrap_or("null"))) };
        }
        Ok(())
    }
}
const OBJECT: PCWSTR = windows_core::w!("searchit");
fn rules(core: &ICoreWebView2, scriptlets: &Rc<Scriptlets>, frame: bool) -> VARIANT {
    let (core, scriptlets) = (core.clone(), scriptlets.clone());
    VARIANT::from(IDispatch::from(Rules {
        core,
        scriptlets,
        frame,
        asked: RefCell::default(),
    }))
}
/// The code for these calls and everything it depends on, or nothing without calls.
fn scriptlets(calls: &Value) -> Option<String> {
    type Scriptlet = (String, String, Vec<String>);
    static ALL: std::sync::LazyLock<Vec<Scriptlet>> = std::sync::LazyLock::new(|| {
        crate::lists::beside_exe()
            .and_then(|dir| std::fs::read(dir.join("ubo-scriptlets.json")).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    });
    let mut open: Vec<&str> = calls
        .as_array()?
        .iter()
        .filter_map(|c| c[0].as_str())
        .collect();
    let mut needed = HashSet::new();
    while let Some(name) = open.pop() {
        if needed.insert(name)
            && let Some((_, _, more)) = ALL.iter().find(|s| s.0 == name)
        {
            open.extend(more.iter().map(String::as_str));
        }
    }
    let mut code = String::new();
    for (_, text, _) in ALL.iter().filter(|s| needed.contains(s.0.as_str())) {
        code.push_str(text);
        code.push('\n');
    }
    for call in calls.as_array()? {
        let (name, args) = (call[0].as_str()?, &call[1]);
        if ALL.iter().any(|s| s.0 == name) {
            code.push_str(&format!("try{{{name}(...{args})}}catch{{}}\n"));
        }
    }
    (!code.is_empty()).then(|| format!("(()=>{{const scriptletGlobals={{}}\n{code}}})()"))
}
/// The sites whose scriptlets a tab runs before their pages start. Giving every frame all of them
/// costs each new process about five milliseconds.
struct Scriptlets {
    core: ICoreWebView2,
    /// The hosts, and the script of each once the runtime has named it.
    sites: RefCell<Vec<(String, Option<String>)>>,
    /// The first page of a new tab only gets scripts added before it was asked for, so these hosts,
    /// found out later, get theirs from cosmetic.js. None once that page is open.
    /// shortcut: a page that forbids eval refuses it, load the page again if that ever matters.
    late: RefCell<Option<Vec<String>>>,
}
thread_local! {
    static TABS: RefCell<Vec<std::rc::Weak<Scriptlets>>> = RefCell::default();
}
fn host(url: &str) -> Option<String> {
    url::Url::parse(url).ok()?.host_str().map(str::to_owned)
}
impl Scriptlets {
    fn new(core: ICoreWebView2) -> Rc<Self> {
        let tab = Rc::new(Self {
            core,
            sites: RefCell::default(),
            late: RefCell::new(Some(Vec::new())),
        });
        TABS.with_borrow_mut(|tabs| {
            tabs.retain(|t| t.strong_count() > 0);
            tabs.push(Rc::downgrade(&tab));
        });
        tab
    }
    fn has(&self, host: &str) -> bool {
        self.sites.borrow().iter().any(|s| s.0 == host)
    }
    /// Forgets every site, when the lists or the paused sites change.
    fn clear(&self) {
        for (_, id) in self.sites.take() {
            self.remove(id);
        }
    }
    fn remove(&self, id: Option<String>) {
        if let Some(id) = id {
            unsafe {
                let _ = self
                    .core
                    .RemoveScriptToExecuteOnDocumentCreated(&HSTRING::from(id));
            }
        }
    }
    /// Gets a site ready as its page is asked for. Nothing may wait for the runtime to confirm the
    /// script: it does so only once the page has opened, and the page has the script by then.
    fn prepare(self: &Rc<Self>, url: &str) {
        let Some(host) = host(url).filter(|h| !self.has(h)) else {
            return;
        };
        let Some(code) = page(url).and_then(|p| scriptlets(&p.calls)) else {
            return;
        };
        let script = format!(
            "if(location.hostname==={}&&/^https?:$/.test(location.protocol)){code}",
            json!(host)
        );
        let old = {
            let mut sites = self.sites.borrow_mut();
            sites.push((host.clone(), None));
            // A tab that visits many sites should not keep all of their scripts.
            (sites.len() > 24).then(|| sites.remove(0))
        };
        if let Some((_, id)) = old {
            self.remove(id);
        }
        let (tab, name) = (self.clone(), host.clone());
        let named = AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
            move |result, id| {
                let mut sites = tab.sites.borrow_mut();
                let at = sites.iter().position(|s| s.0 == name && s.1.is_none());
                match at {
                    Some(at) if result.is_ok() => sites[at].1 = Some(id),
                    Some(at) => drop(sites.remove(at)),
                    // Cleared in the meantime.
                    None => tab.remove(Some(id)),
                }
                Ok(())
            },
        ));
        unsafe {
            let script = HSTRING::from(script);
            if self
                .core
                .AddScriptToExecuteOnDocumentCreated(&script, &named)
                .is_err()
            {
                self.sites.borrow_mut().retain(|s| s.0 != host);
            }
        }
    }
}
fn clear_scriptlets() {
    PAGES.take();
    TABS.with_borrow(|tabs| {
        for tab in tabs.iter().filter_map(std::rc::Weak::upgrade) {
            tab.clear();
        }
    });
}
/// Hides page parts and runs scriptlets, in a page and in the frames inside it.
fn pages(
    core: &ICoreWebView2,
    opening: Rc<RefCell<String>>,
    scriptlets: Rc<Scriptlets>,
) -> windows_core::Result<()> {
    let mut token = 0;
    let (next, frames) = (scriptlets.clone(), scriptlets.clone());
    unsafe {
        core.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let url = text(|p| args.Uri(p))?;
                    if paused(&url) {
                        // Frames in this page must not run theirs either.
                        next.clear();
                    } else {
                        if let Some(late) = &mut *next.late.borrow_mut() {
                            late.extend(host(&url).filter(|h| !next.has(h)));
                        }
                        next.prepare(&url);
                    }
                    opening.replace(url);
                }
                Ok(())
            })),
            &mut token,
        )?;
        core.AddHostObjectToScript(OBJECT, &mut rules(core, &scriptlets, false))?;
        let page = core.clone();
        core.cast::<ICoreWebView2_4>()?.add_FrameCreated(
            &FrameCreatedEventHandler::create(Box::new(move |_, args| {
                args.map_or(Ok(()), |a| watch_frame(&page, &frames, a.Frame()?))
            })),
            &mut token,
        )?;
        core.AddScriptToExecuteOnDocumentCreated(
            &HSTRING::from(include_str!("cosmetic.js")),
            &AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(|_, _| Ok(()))),
        )?;
    }
    Ok(())
}
fn watch_frame(
    core: &ICoreWebView2,
    scriptlets: &Rc<Scriptlets>,
    frame: ICoreWebView2Frame,
) -> windows_core::Result<()> {
    unsafe {
        frame.AddHostObjectToScriptWithOrigins(
            OBJECT,
            &mut rules(core, scriptlets, true),
            1,
            &windows_core::w!("*"),
        )?;
        if let Ok(nested) = frame.cast::<ICoreWebView2Frame7>() {
            let (page, scriptlets) = (core.clone(), scriptlets.clone());
            nested.add_FrameCreated(
                &FrameChildFrameCreatedEventHandler::create(Box::new(move |_, args| {
                    args.map_or(Ok(()), |a| watch_frame(&page, &scriptlets, a.Frame()?))
                })),
                &mut 0,
            )?;
        }
    }
    Ok(())
}

#[test]
fn matches_only_host_boundaries() {
    let blocked = |url: &str| blocked_host(url::Url::parse(url).unwrap().host_str().unwrap());
    assert!(blocked("https://ads.doubleclick.net/a"));
    assert!(!blocked("https://notdoubleclick.net/a"));
    assert!(!blocked("https://example.org/doubleclick.net"));
}
#[derive(Default)]
pub struct Policy {
    pub allow: HashSet<String>,
    pub disabled: HashSet<String>,
    pub readonly: bool,
}
impl Policy {
    pub fn permits(&self, s: &str) -> bool {
        crate::web_url(s)
            && (self.allow.is_empty()
                || url::Url::parse(s)
                    .ok()
                    .is_some_and(|url| self.allow.contains(url.host_str().unwrap_or(""))))
    }
}

pub fn cosmetics(view: &WebView, url: &str) {
    if !crate::web_url(url) {
        return;
    }
    // Full blocking hides its parts before the page draws.
    let Some(engines) = engines().filter(|e| e.popups.is_none() && !paused(url)) else {
        return;
    };
    let resources = engines.main.url_cosmetic_resources(url);
    let css = resources
        .hide_selectors
        .into_iter()
        .filter(|s| !s.contains(['{', '}']))
        .map(|s| format!("{s}{{display:none!important}}"))
        .collect::<String>();
    if !css.is_empty() {
        let _ = crate::native::quiet(
            &wry::WebViewExtWindows::webview(view),
            &format!(
                "(()=>{{if(location.href!=={})return;const s=document.createElement('style');s.textContent={};document.head?.append(s)}})()",
                json!(url),
                json!(css)
            ),
        );
    }
}
