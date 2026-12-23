//! Tries the encrypted version of a site first and warns before an unencrypted one opens.
use crate::mcp::Event;
use serde_json::json;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::time::{Duration, Instant};
use tao::event_loop::EventLoopProxy;
use webview2_com::*;
use windows_core::{BOOL, HSTRING, PWSTR};
use wry::{WebView, WebViewExtWindows};

thread_local! {
    static ON: Cell<bool> = const { Cell::new(true) };
    /// Hosts the user opened without encryption since SearchIt started.
    static ALLOWED: RefCell<HashSet<String>> = RefCell::default();
}
pub fn set(on: bool) {
    ON.set(on);
}
pub fn allow(host: &str) {
    ALLOWED.with_borrow_mut(|a| a.insert(host.into()));
}
/// One tab's attempt to reach a site with encryption, and the address it replaced.
#[derive(Default)]
pub struct Attempt {
    trying: RefCell<Option<(Instant, String)>>,
    /// What the user asked for last, until the runtime reports it.
    goal: RefCell<Option<(Instant, String)>>,
    /// An agent's tab opens exactly what the agent asked for.
    pub off: Cell<bool>,
}
impl Attempt {
    /// The user opens another address, which ends an attempt.
    pub fn aim(&self, url: &str) {
        self.give_up();
        let url = url::Url::parse(url).map_or(String::new(), String::from);
        self.goal.replace(Some((Instant::now(), url)));
    }
    /// Whether the user already asked for something else when this page was reported.
    fn outdated(&self, url: &str) -> bool {
        let mut goal = self.goal.borrow_mut();
        goal.take_if(|(at, goal)| goal == url || at.elapsed() > Duration::from_secs(2));
        goal.is_some()
    }
    /// Whether the tab still waits for the encrypted version of this address.
    pub fn wants(&self, url: &str) -> bool {
        self.trying.borrow().as_ref().is_some_and(|(_, u)| u == url)
    }
    /// Ends an attempt that takes too long and returns the address it was for.
    pub fn give_up(&self) -> Option<String> {
        self.trying.take().map(|(_, url)| url)
    }
}
#[derive(Debug, PartialEq)]
enum Next {
    Open,
    Encrypt(String),
    Warn,
}
fn next(url: &str, trying: Option<&str>) -> Next {
    let Ok(mut to) = url::Url::parse(url) else {
        return Next::Open;
    };
    let host = to.host_str().unwrap_or("").to_owned();
    // Devices and servers at home or on this PC rarely have a certificate.
    let near = !matches!(to.host(), Some(url::Host::Domain(_)))
        || !host.contains('.')
        || [
            ".local",
            ".localhost",
            ".internal",
            ".lan",
            ".test",
            ".home.arpa",
        ]
        .iter()
        .any(|end| host.ends_with(end));
    if to.scheme() != "http" || near || ALLOWED.with_borrow(|a| a.contains(&host)) {
        return Next::Open;
    }
    let same = |old: &str| url::Url::parse(old).is_ok_and(|o| o.host_str() == Some(&host));
    // The encrypted site sent us back, or a special port has no encrypted twin.
    if trying.is_some_and(same) || to.port().is_some() || to.set_scheme("https").is_err() {
        return Next::Warn;
    }
    Next::Encrypt(to.into())
}
pub fn watch(
    view: &WebView,
    id: u64,
    attempt: Rc<Attempt>,
    proxy: EventLoopProxy<Event>,
) -> windows_core::Result<()> {
    let (core, state, tell) = (view.webview(), attempt.clone(), proxy.clone());
    let mut token = 0;
    unsafe {
        core.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args.filter(|_| ON.get() && !state.off.get()) else {
                    return Ok(());
                };
                let mut raw = PWSTR::null();
                args.Uri(&mut raw)?;
                let url = take_pwstr(raw);
                // A form that sends data cannot be repeated on another address.
                let mut form = BOOL::default();
                args.RequestHeaders()?
                    .Contains(&HSTRING::from("Content-Type"), &mut form)?;
                if form.as_bool() {
                    return Ok(());
                }
                let mut redirected = BOOL::default();
                args.IsRedirected(&mut redirected)?;
                let outdated = !redirected.as_bool() && state.outdated(&url);
                let mut trying = state.trying.borrow_mut();
                // An attempt that became a download never reports back.
                trying.take_if(|(at, _)| at.elapsed() > Duration::from_secs(30));
                let old = trying.as_ref().map(|(_, url)| url.as_str());
                match next(&url, old) {
                    Next::Encrypt(_) | Next::Warn if outdated => args.SetCancel(true)?,
                    // The user went elsewhere in the meantime.
                    Next::Open => {
                        let twin =
                            |old: &str| url.strip_prefix("https:") == old.strip_prefix("http:");
                        if !redirected.as_bool() && !old.is_some_and(twin) {
                            *trying = None;
                        }
                    }
                    Next::Encrypt(to) => {
                        args.SetCancel(true)?;
                        *trying = Some((Instant::now(), url.clone()));
                        let _ = tell.send_event(Event::Encrypt(id, url, to));
                    }
                    Next::Warn => {
                        args.SetCancel(true)?;
                        *trying = None;
                        let _ = tell.send_event(Event::Insecure(id, url, false));
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        core.add_ContentLoading(
            &ContentLoadingEventHandler::create(Box::new(move |_, args| {
                if let (Some((_, url)), Some(args)) = (attempt.trying.take(), args) {
                    let mut failed = BOOL::default();
                    args.IsErrorPage(&mut failed)?;
                    let _ = proxy.send_event(if failed.as_bool() {
                        Event::Insecure(id, url, true)
                    } else {
                        Event::Page(id, json!({"insecure":null}))
                    });
                }
                Ok(())
            })),
            &mut token,
        )
    }
}
#[test]
fn encrypts_only_public_sites() {
    let to = |s: &str| Next::Encrypt(s.into());
    assert_eq!(
        next("http://a.example/x?y=1", None),
        to("https://a.example/x?y=1")
    );
    for near in [
        "https://a.example/",
        "http://localhost:3000/",
        "http://192.168.1.1/",
        "http://[::1]/",
        "http://router/",
        "http://nas.local/",
        "file:///C:/a.html",
    ] {
        assert_eq!(next(near, None), Next::Open, "{near}");
    }
    assert_eq!(
        next("http://a.example/b", Some("http://a.example/")),
        Next::Warn
    );
    assert_eq!(
        next("http://b.example/", Some("http://a.example/")),
        to("https://b.example/")
    );
    assert_eq!(next("http://a.example:8080/", None), Next::Warn);
    allow("a.example");
    assert_eq!(next("http://a.example/", None), Next::Open);
}
