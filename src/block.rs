use webview2_com::{
    Microsoft::Web::WebView2::Win32::*, SourceChangedEventHandler,
    WebResourceRequestedEventHandler, take_pwstr,
};
use windows_core::{HSTRING, PWSTR};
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
pub fn install(view: &WebView, policy: std::rc::Rc<Policy>) -> windows_core::Result<()> {
    let core = view.webview();
    let env = view.environment();
    // Only send candidate requests across the WebView2 COM boundary.
    unsafe {
        let engine = filters();
        let all = engine.is_some()
            || !policy.allow.is_empty()
            || !policy.disabled.is_empty()
            || policy.readonly;
        for host in if all {
            vec![""]
        } else {
            HOSTS.split_whitespace().collect()
        } {
            core.AddWebResourceRequestedFilter(
                &HSTRING::from(format!("*{host}*")),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            )?;
        }
        let mut token = 0;
        // SourceChanged also covers redirects and same-document changes. Keep
        // only the origin since the filter engine uses the source hostname.
        let source = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
        if engine.is_some() {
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
                                blocked_host(host)
                                    || (!policy.allow.is_empty() && !policy.allow.contains(host))
                            }));
                    let filtered = || {
                        http && engine.as_ref().is_some_and(|e| {
                            let ty = match kind {
                                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => "image",
                                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT => "font",
                                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA => "media",
                                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => "script",
                                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET => "stylesheet",
                                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT => "document",
                                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST
                                | COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH => "xmlhttprequest",
                                _ => "other",
                            };
                            adblock::request::Request::new(&url, &source.borrow(), ty, &method)
                                .is_ok_and(|r| e.check_network_request(&r).should_block())
                        })
                    };
                    if denied || filtered() {
                        let response = env.CreateWebResourceResponse(
                            None,
                            403,
                            &HSTRING::from("Blocked"),
                            &HSTRING::new(),
                        )?;
                        args.SetResponse(&response)?;
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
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
use std::collections::HashSet;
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

fn filters() -> Option<std::rc::Rc<adblock::Engine>> {
    thread_local! {
    static ENGINE: Option<std::rc::Rc<adblock::Engine>>=load_filters().map(std::rc::Rc::new);
    }
    ENGINE.with(Clone::clone)
}
fn load_filters() -> Option<adblock::Engine> {
    let root = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let cache = root.join("filters-1.77.4.bin");
    if let Ok(bytes) = std::fs::read(&cache) {
        let mut engine = adblock::Engine::default();
        if engine.deserialize(&bytes).is_ok() {
            return Some(engine);
        }
    }
    let assets = root.join("uBlock0.chromium/assets/thirdparties/easylist");
    let mut rules = std::fs::read_to_string(assets.join("easylist.txt")).ok()?;
    rules.push('\n');
    rules.push_str(&std::fs::read_to_string(assets.join("easyprivacy.txt")).ok()?);
    let engine = adblock::Engine::new_with_list_text(rules);
    let _ = std::fs::write(cache, engine.serialize());
    Some(engine)
}

pub fn cosmetics(view: &WebView, url: &str) {
    if !crate::web_url(url) {
        return;
    }
    let Some(engine) = filters() else { return };
    let resources = engine.url_cosmetic_resources(url);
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
                serde_json::json!(url),
                serde_json::json!(css)
            ),
        );
    }
}
