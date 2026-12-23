use crate::lists::Engines;
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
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

const HOSTS: &str = include_str!("hosts.txt");

fn blocked_host(host: &str) -> bool {
    static RULES: std::sync::LazyLock<HashSet<&str>> =
        std::sync::LazyLock::new(|| HOSTS.split_whitespace().collect());
    let mut suffix = host.trim_end_matches('.');
    loop {
        if RULES.contains(suffix) {
            return true;
        }
        let Some((_, rest)) = suffix.split_once('.') else {
            return false;
        };
        suffix = rest;
    }
}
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
    ENGINES.set(None);
    LOADING.set(None);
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
pub fn pause(sites: HashSet<String>) {
    PAUSED.set(sites);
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
pub fn decode(base64: &str) -> Vec<u8> {
    let (mut out, mut bits, mut held) = (vec![], 0u32, 0);
    for b in base64.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => break,
        };
        bits = bits << 6 | u32::from(v);
        held += 6;
        if held >= 8 {
            held -= 8;
            out.push((bits >> held) as u8);
        }
    }
    out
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
/// through this process, so leave them out where uBlock Origin already applies them.
pub fn install(view: &WebView, policy: Rc<Policy>, lists: bool) -> windows_core::Result<()> {
    let core = view.webview();
    let env = view.environment();
    // Only send candidate requests across the WebView2 COM boundary.
    unsafe {
        // The lists may be replaced later, so only note that there are any.
        let lists = lists && engines().is_some();
        let all =
            lists || !policy.allow.is_empty() || !policy.disabled.is_empty() || policy.readonly;
        for host in if all {
            vec![""]
        } else {
            HOSTS.split_whitespace().collect()
        } {
            let pattern = HSTRING::from(format!("*{host}*"));
            // Also covers requests from workers, where the runtime can.
            match core.cast::<ICoreWebView2_22>() {
                Ok(core) => core.AddWebResourceRequestedFilterWithRequestSourceKinds(
                    &pattern,
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                    COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
                )?,
                Err(_) => core.AddWebResourceRequestedFilter(
                    &pattern,
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                )?,
            }
        }
        let mut token = 0;
        // SourceChanged also covers redirects and same-document changes. Keep
        // only the origin since the filter engine uses the source hostname.
        let source = Rc::new(RefCell::new(String::new()));
        // The page being opened, to tell it from the frames inside a page.
        let opening = Rc::new(RefCell::new(String::new()));
        if lists {
            if FULL.get() {
                pages(&core, opening.clone())?;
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
                    let denied = policy.disabled.contains(resource)
                        || (policy.readonly
                            && !matches!(method.as_str(), "GET" | "HEAD" | "OPTIONS"))
                        || (http
                            && url::Url::parse(&url).map_or(!policy.allow.is_empty(), |u| {
                                let host = u.host_str().unwrap_or("");
                                (blocked_host(host) && !paused(&source.borrow()))
                                    || (!policy.allow.is_empty() && !policy.allow.contains(host))
                            }));
                    if denied {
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
                        return match found.rewritten_url.filter(|_| full) {
                            Some(clean) => request.SetUri(&HSTRING::from(clean)),
                            None => Ok(()),
                        };
                    }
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
    }
    Ok(())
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
    frame: bool,
}
impl Rules {
    fn answer(&self, id: i32, url: &str, seen: &str) -> Option<Value> {
        let mut top = url.to_owned();
        if self.frame {
            top = unsafe { text(|p| self.core.Source(p)) }.ok()?;
        }
        if !crate::web_url(url) || paused(&top) {
            return None;
        }
        let engine = &engines()?;
        let found = engine.main.url_cosmetic_resources(url);
        if id == HIDE {
            let seen: Value = serde_json::from_str(seen).ok()?;
            let names = |i: usize| {
                seen[i]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
            };
            return Some(json!(engine.main.hidden_class_id_selectors(
                names(0),
                names(1),
                &found.exceptions
            )));
        }
        let css = found
            .hide_selectors
            .iter()
            .filter(|s| !s.contains(['{', '}']))
            .map(|s| format!("{s}{{display:none!important}}"))
            .collect::<String>();
        let rules = found
            .procedural_actions
            .iter()
            .filter_map(|s| serde_json::from_str(s).ok())
            .collect::<Vec<Value>>();
        // The library writes one call per scriptlet, and the page has the functions.
        let calls = found
            .injected_script
            .split("try {\n")
            .skip(1)
            .filter_map(|s| {
                let (name, rest) = s.split_once("\n} catch")?.0.split_once('(')?;
                let args: Value =
                    serde_json::from_str(&format!("[{}]", rest.strip_suffix(')')?)).ok()?;
                Some(json!([name, args]))
            })
            .collect::<Vec<_>>();
        Some(json!({"css":css,"rules":rules,"calls":calls,"generic":!found.generichide}))
    }
}
const RULES: i32 = 1;
const HIDE: i32 = 2;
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
                Ok("rules") => RULES,
                Ok("hide") => HIDE,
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
        // The runtime first asks for a value of that name, without arguments. This says it is a method.
        if args.is_empty() || !matches!(id, RULES | HIDE) {
            return Err(DISP_E_MEMBERNOTFOUND.into());
        }
        let answer = self.answer(id, &arg(0), &arg(1)).unwrap_or_default();
        if !result.is_null() {
            unsafe { result.write(VARIANT::from(answer.to_string().as_str())) };
        }
        Ok(())
    }
}
const OBJECT: PCWSTR = windows_core::w!("searchit");
fn rules(core: &ICoreWebView2, frame: bool) -> VARIANT {
    let core = core.clone();
    VARIANT::from(IDispatch::from(Rules { core, frame }))
}
/// The script of every page and frame. It holds all scriptlets, because a page may forbid text
/// from becoming code later.
fn page_script() -> Option<String> {
    let scriptlets = std::fs::read_to_string(crate::lists::beside_exe()?.join("ubo-scriptlets.js"));
    Some(include_str!("cosmetic.js").replace("/*SCRIPTLETS*/", &scriptlets.unwrap_or_default()))
}
/// Hides page parts and runs scriptlets, in a page and in the frames inside it.
fn pages(core: &ICoreWebView2, opening: Rc<RefCell<String>>) -> windows_core::Result<()> {
    let mut token = 0;
    unsafe {
        core.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    opening.replace(text(|p| args.Uri(p))?);
                }
                Ok(())
            })),
            &mut token,
        )?;
        core.AddHostObjectToScript(OBJECT, &mut rules(core, false))?;
        let page = core.clone();
        core.cast::<ICoreWebView2_4>()?.add_FrameCreated(
            &FrameCreatedEventHandler::create(Box::new(move |_, args| {
                args.map_or(Ok(()), |a| watch_frame(&page, a.Frame()?))
            })),
            &mut token,
        )?;
        if let Some(script) = page_script() {
            core.AddScriptToExecuteOnDocumentCreated(
                &HSTRING::from(script),
                &AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(|_, _| {
                    Ok(())
                })),
            )?;
        }
    }
    Ok(())
}
fn watch_frame(core: &ICoreWebView2, frame: ICoreWebView2Frame) -> windows_core::Result<()> {
    unsafe {
        frame.AddHostObjectToScriptWithOrigins(
            OBJECT,
            &mut rules(core, true),
            1,
            &windows_core::w!("*"),
        )?;
        if let Ok(nested) = frame.cast::<ICoreWebView2Frame7>() {
            let page = core.clone();
            nested.add_FrameCreated(
                &FrameChildFrameCreatedEventHandler::create(Box::new(move |_, args| {
                    args.map_or(Ok(()), |a| watch_frame(&page, a.Frame()?))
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
