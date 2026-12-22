use crate::mcp::Event;
use serde_json::{Value, json};
use std::{cell::RefCell, collections::VecDeque, rc::Rc};
use tao::event_loop::EventLoopProxy;
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows_core::{BOOL, HSTRING, Interface, PWSTR};
use wry::{WebView, WebViewExtWindows};

pub type Log = Rc<RefCell<VecDeque<Value>>>;
pub fn record(log: &Log, v: Value) {
    let mut q = log.borrow_mut();
    if q.len() >= 160 {
        q.pop_front();
    }
    q.push_back(v);
}
pub fn cdp(
    view: &WebView,
    method: &str,
    params: Value,
    done: impl FnOnce(std::result::Result<Value, String>) + 'static,
) -> windows_core::Result<()> {
    unsafe {
        view.webview().CallDevToolsProtocolMethod(
            &HSTRING::from(method),
            &HSTRING::from(params.to_string()),
            &CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, data| {
                done(
                    result
                        .map_err(|e| e.to_string())
                        .and_then(|_| serde_json::from_str(&data).map_err(|e| e.to_string())),
                );
                Ok(())
            })),
        )
    }
}
pub fn observe(view: &WebView, log: Log) -> windows_core::Result<()> {
    for name in [
        "Network.requestWillBeSent",
        "Network.responseReceived",
        "Network.loadingFailed",
        "Runtime.consoleAPICalled",
        "Runtime.exceptionThrown",
    ] {
        let entries = log.clone();
        unsafe {
            let receiver = view
                .webview()
                .GetDevToolsProtocolEventReceiver(&HSTRING::from(name))?;
            let mut token = 0;
            receiver.add_DevToolsProtocolEventReceived(
                &DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        let mut raw = PWSTR::null();
                        args.ParameterObjectAsJson(&mut raw)?;
                        if let Ok(v) = serde_json::from_str::<Value>(&take_pwstr(raw)) {
                            let short = |x: &Value| {
                                x.as_str()
                                    .unwrap_or("")
                                    .chars()
                                    .take(350)
                                    .collect::<String>()
                            };
                            let row = match name {
                                "Network.requestWillBeSent" => json!([
                                    "request",
                                    v["request"]["method"],
                                    short(&v["request"]["url"])
                                ]),
                                "Network.responseReceived" => json!([
                                    "response",
                                    v["response"]["status"],
                                    short(&v["response"]["url"]),
                                    v["response"]["mimeType"]
                                ]),
                                "Network.loadingFailed" => json!(["failed", v["errorText"]]),
                                "Runtime.exceptionThrown" => json!([
                                    "error",
                                    short(&v["exceptionDetails"]["exception"]["description"])
                                ]),
                                _ => json!([
                                    "console",
                                    v["type"],
                                    v["args"]
                                        .as_array()
                                        .into_iter()
                                        .flatten()
                                        .take(4)
                                        .map(|a| short(&a["value"]))
                                        .collect::<Vec<_>>()
                                ]),
                            };
                            record(&entries, row);
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        }
    }
    // Diagnostics consume metadata only. Avoid retaining large response bodies.
    cdp(
        view,
        "Network.enable",
        json!({"maxTotalBufferSize":65536,"maxResourceBufferSize":16384,"maxPostDataSize":0}),
        |_| {},
    )?;
    for m in ["Runtime.enable", "Performance.enable"] {
        cdp(view, m, json!({}), |_| {})?;
    }
    Ok(())
}

fn enabled_id(ext: &ICoreWebView2BrowserExtension) -> Option<String> {
    unsafe {
        let mut enabled = BOOL::default();
        let mut raw = PWSTR::null();
        ext.IsEnabled(&mut enabled).ok()?;
        ext.Id(&mut raw).ok()?;
        let id = take_pwstr(raw);
        enabled.as_bool().then_some(id)
    }
}
// Adding an installed extension again restarts it, so reuse the copy in the
// profile while the marker shows the same folder and manifest.
pub fn extension(
    view: &WebView,
    data: &std::path::Path,
    callback: impl FnOnce(String) + 'static,
) -> windows_core::Result<()> {
    let path = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("uBlock0.chromium");
    let Ok(manifest) = std::fs::read_to_string(path.join("manifest.json")) else {
        callback(String::new());
        return Ok(());
    };
    let marker = data.join("ubo-installed.txt");
    let source = format!("{}\n{manifest}", path.display());
    let known = std::fs::read_to_string(&marker).ok().and_then(|s| {
        let (id, rest) = s.split_once('\n')?;
        (rest == source).then(|| id.to_owned())
    });
    unsafe {
        let profile = view
            .webview()
            .cast::<ICoreWebView2_13>()?
            .Profile()?
            .cast::<ICoreWebView2Profile7>()?;
        let installer = profile.clone();
        profile.GetBrowserExtensions(&ProfileGetBrowserExtensionsCompletedHandler::create(
            Box::new(move |_, list| {
                let mut count = 0;
                if let (Some(known), Some(list)) = (known, list) {
                    list.Count(&mut count)?;
                    for i in 0..count {
                        if enabled_id(&list.GetValueAtIndex(i)?).as_ref() == Some(&known) {
                            callback(known);
                            return Ok(());
                        }
                    }
                }
                installer.AddBrowserExtension(
                    &HSTRING::from(path.as_path()),
                    &ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |_, ext| {
                        let id = ext.as_ref().and_then(enabled_id).unwrap_or_default();
                        if !id.is_empty() {
                            // Without the marker, the next launch only reinstalls.
                            let _ = std::fs::write(marker, format!("{id}\n{source}"));
                        }
                        callback(id);
                        Ok(())
                    })),
                )
            }),
        ))
    }
}
pub fn keys(view: &WebView, proxy: EventLoopProxy<Event>) -> windows_core::Result<()> {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    unsafe {
        let mut token = 0;
        view.controller().add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                if let Some(a) = args {
                    let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
                    a.KeyEventKind(&mut kind)?;
                    let mut key = 0;
                    a.VirtualKey(&mut key)?;
                    if kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                        && GetKeyState(VK_CONTROL.0 as i32) < 0
                        && (65..=90).contains(&key)
                    {
                        let combo = format!(
                            "{}{}",
                            if GetKeyState(VK_SHIFT.0 as i32) < 0 {
                                "Shift+"
                            } else {
                                ""
                            },
                            char::from_u32(key).unwrap()
                        );
                        if crate::shortcuts().borrow().contains(&combo) {
                            a.SetHandled(true)?;
                            let _ = proxy.send_event(Event::Key(combo));
                        }
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}
pub fn downloads(view: &WebView) -> windows_core::Result<()> {
    unsafe {
        view.webview()
            .cast::<ICoreWebView2_9>()?
            .OpenDefaultDownloadDialog()
    }
}

pub fn low_memory(view: &WebView) {
    // Older runtimes can continue without this hint.
    unsafe {
        if let Ok(core) = view.webview().cast::<ICoreWebView2_19>() {
            let _ = core.SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW);
        }
    }
}

// A single trim per idle period. Keep the renderer alive and JavaScript running.
// Windows can page these mappings back in on use. This does not reduce commit.
pub fn release_idle_pages<'a>(views: impl Iterator<Item = &'a WebView>) {
    use windows::Win32::{
        Foundation::CloseHandle,
        System::{
            ProcessStatus::EmptyWorkingSet,
            Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA},
        },
    };
    let mut ids = std::collections::HashSet::from([std::process::id()]);
    unsafe {
        for view in views {
            let Ok(env) = view.environment().cast::<ICoreWebView2Environment8>() else {
                continue;
            };
            let Ok(list) = env.GetProcessInfos() else {
                continue;
            };
            let mut count = 0;
            if list.Count(&mut count).is_err() {
                continue;
            }
            for i in 0..count {
                let mut pid = 0;
                if list
                    .GetValueAtIndex(i)
                    .and_then(|p| p.ProcessId(&mut pid))
                    .is_ok()
                    && pid > 0
                {
                    ids.insert(pid as u32);
                }
            }
        }
        for pid in ids {
            if let Ok(handle) = OpenProcess(
                PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED_INFORMATION,
                false,
                pid,
            ) {
                let _ = EmptyWorkingSet(handle);
                let _ = CloseHandle(handle);
            }
        }
    }
}

pub fn suspend_hidden(view: &WebView) {
    unsafe {
        if let Ok(core) = view.webview().cast::<ICoreWebView2_3>() {
            let _ = view.set_visible(false);
            let _ = core.TrySuspend(&TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(()))));
        }
    }
}

pub fn resume(view: &WebView) {
    unsafe {
        if let Ok(core) = view.webview().cast::<ICoreWebView2_3>() {
            let _ = core.Resume();
        }
    }
}

pub fn watch_navigation(
    view: &WebView,
    id: u64,
    proxy: EventLoopProxy<Event>,
) -> windows_core::Result<()> {
    unsafe {
        let core = view.webview();
        let mut token = 0;
        core.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new({
                let p = proxy.clone();
                move |_, args| {
                    if let Some(args) = args {
                        let mut nav = 0;
                        args.NavigationId(&mut nav)?;
                        let _ = p.send_event(Event::Starting(id, nav));
                    }
                    Ok(())
                }
            })),
            &mut token,
        )?;
        let done = proxy.clone();
        core.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |sender, args| {
                if let (Some(core), Some(args)) = (sender, args) {
                    let mut nav = 0;
                    args.NavigationId(&mut nav)?;
                    let mut raw = PWSTR::null();
                    core.Source(&mut raw)?;
                    let _ = done.send_event(Event::Loaded(id, Some(nav), take_pwstr(raw)));
                }
                Ok(())
            })),
            &mut token,
        )?;
        core.cast::<ICoreWebView2_2>()?.add_DOMContentLoaded(
            &DOMContentLoadedEventHandler::create(Box::new(move |sender, args| {
                if let (Some(core), Some(args)) = (sender, args) {
                    let mut nav = 0;
                    args.NavigationId(&mut nav)?;
                    let mut raw = PWSTR::null();
                    core.Source(&mut raw)?;
                    let _ = proxy.send_event(Event::Dom(id, nav, take_pwstr(raw)));
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}

// uBO can reload a tab that navigates during filter initialization.
// Observe the bundled extension from its own blank page before opening a site.
pub fn wait_for_filters(view: &WebView, done: impl FnOnce() + 'static) -> windows_core::Result<()> {
    let expression = r#"new Promise(resolve=>{
      const deadline=performance.now()+8000;
      const check=()=>{
        if(performance.now()>deadline){resolve(false);return}
        let bg;
        try { bg=chrome.extension?.getBackgroundPage?.() }
        catch {
          // WebView2 can invalidate the first extension context during install.
          const attempts=Number(sessionStorage.searchItRetries||0);
          if(attempts>=3){resolve(false);return}
          sessionStorage.searchItRetries=attempts+1;
          setTimeout(()=>location.reload(),150);
          return
        }
        const ready=bg?.µBlock?.supportStats?.allReadyAfter;
        if(!ready||ready==="?"){setTimeout(check,10);return}
        resolve(true)
      };
      check();
    })"#;
    cdp(
        view,
        "Runtime.evaluate",
        json!({"expression":expression,"awaitPromise":true}),
        move |r| {
            if r.is_ok_and(|v| v["result"]["value"] == true) {
                done()
            }
        },
    )
}
