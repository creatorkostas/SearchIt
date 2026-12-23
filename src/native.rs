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
                        && (GetKeyState(VK_CONTROL.0 as i32) < 0 || key == VK_F11.0 as u32)
                        && let Some(name) = match key as u16 {
                            9 => Some("Tab".to_string()),
                            48..=57 | 65..=90 => char::from_u32(key).map(String::from),
                            k if k == VK_F11.0 => Some("F11".to_string()),
                            _ => None,
                        }
                    {
                        let combo = format!(
                            "{}{}",
                            if GetKeyState(VK_SHIFT.0 as i32) < 0 {
                                "Shift+"
                            } else {
                                ""
                            },
                            name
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

fn hwnd(view: &WebView) -> windows_core::Result<windows::Win32::Foundation::HWND> {
    let mut hwnd = Default::default();
    unsafe { view.controller().ParentWindow(&mut hwnd)? };
    Ok(hwnd)
}
pub fn raise(view: &WebView) {
    use windows::Win32::UI::WindowsAndMessaging::*;
    if let Ok(hwnd) = hwnd(view) {
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOP),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}
// Pages are native windows and would cover every menu. The interface therefore
// sits on top, with rounded holes for pages and solid areas for its overlays.
pub fn shape(bar: &WebView, scale: f64, layout: &Value) {
    use windows::Win32::Graphics::Gdi::*;
    let Ok(hwnd) = hwnd(bar) else { return };
    let region = |r: &Value| unsafe {
        let n = |i: usize| (r[i].as_f64().unwrap_or_default() * scale).round() as i32;
        let (x, y, w, h, radius) = (n(0), n(1), n(2), n(3), n(4) * 2);
        CreateRoundRectRgn(x, y, x + w + 1, y + h + 1, radius, radius)
    };
    unsafe {
        // Generous fixed bounds: a stale edge would hide newly exposed space on resize.
        let shell = CreateRectRgn(0, 0, 32000, 32000);
        for (step, mode) in layout["regions"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|r| (r, if r[5] == true { RGN_OR } else { RGN_DIFF }))
        {
            let part = region(step);
            CombineRgn(Some(shell), Some(shell), Some(part), mode);
            let _ = DeleteObject(part.into());
        }
        // Windows owns the region after this call.
        SetWindowRgn(hwnd, Some(shell), true);
    }
}

// The first process per profile keeps the event. Later ones signal it and exit.
pub fn first_instance(
    name: &str,
    signal: impl Fn() + Send + 'static,
) -> windows_core::Result<bool> {
    use windows::Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError},
        System::Threading::*,
        UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow},
    };
    unsafe {
        let event = CreateEventW(None, false, false, &HSTRING::from(name))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            SetEvent(event)?;
            return Ok(false);
        }
        let raw = event.0 as usize;
        std::thread::spawn(move || {
            let event = windows::Win32::Foundation::HANDLE(raw as *mut _);
            while WaitForSingleObject(event, INFINITE).0 == 0 {
                signal();
            }
        });
    }
    Ok(true)
}

pub fn toggle_mute(view: &WebView) {
    unsafe {
        if let Ok(core) = view.webview().cast::<ICoreWebView2_8>() {
            let mut muted = BOOL::default();
            if core.IsMuted(&mut muted).is_ok() {
                let _ = core.SetIsMuted(!muted.as_bool());
            }
        }
    }
}
pub fn clear_data(view: &WebView, done: impl FnOnce(bool) + 'static) -> windows_core::Result<()> {
    unsafe {
        view.webview()
            .cast::<ICoreWebView2_13>()?
            .Profile()?
            .cast::<ICoreWebView2Profile2>()?
            .ClearBrowsingDataAll(&ClearBrowsingDataCompletedHandler::create(Box::new(
                move |r| {
                    done(r.is_ok());
                    Ok(())
                },
            )))
    }
}

// Everything the address bar and tab strip show about a live page.
pub fn watch_page(
    view: &WebView,
    id: u64,
    proxy: EventLoopProxy<Event>,
) -> windows_core::Result<()> {
    let core = view.webview();
    let mut token = 0;
    let send = move |v: Value| {
        let _ = proxy.send_event(Event::Page(id, v));
    };
    unsafe {
        let tell = send.clone();
        let place = move |core: Option<ICoreWebView2>| {
            if let Some(core) = core {
                let (mut back, mut forward) = (BOOL::default(), BOOL::default());
                core.CanGoBack(&mut back)?;
                core.CanGoForward(&mut forward)?;
                let mut raw = PWSTR::null();
                core.Source(&mut raw)?;
                tell(
                    json!({"back":back.as_bool(),"forward":forward.as_bool(),"url":take_pwstr(raw)}),
                );
            }
            Ok(())
        };
        let moved = place.clone();
        core.add_HistoryChanged(
            &HistoryChangedEventHandler::create(Box::new(move |core, _| place(core))),
            &mut token,
        )?;
        core.add_SourceChanged(
            &SourceChangedEventHandler::create(Box::new(move |core, _| moved(core))),
            &mut token,
        )?;
        let tell = send.clone();
        core.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, _| {
                tell(json!({"loading":true}));
                Ok(())
            })),
            &mut token,
        )?;
        let tell = send.clone();
        core.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |_, _| {
                tell(json!({"loading":false}));
                Ok(())
            })),
            &mut token,
        )?;
        let tell = send.clone();
        core.add_ContainsFullScreenElementChanged(
            &ContainsFullScreenElementChangedEventHandler::create(Box::new(move |core, _| {
                if let Some(core) = core {
                    let mut on = BOOL::default();
                    core.ContainsFullScreenElement(&mut on)?;
                    tell(json!({"full":on.as_bool()}));
                }
                Ok(())
            })),
            &mut token,
        )?;
        let tell = send.clone();
        core.add_ProcessFailed(
            &ProcessFailedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                    args.ProcessFailedKind(&mut kind)?;
                    match kind {
                        COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED => {
                            tell(json!({"crashed":true,"exited":true}))
                        }
                        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED => {
                            tell(json!({"crashed":true}))
                        }
                        // Frame, GPU and utility processes restart without help.
                        _ => {}
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        if let Ok(core) = core.cast::<ICoreWebView2_8>() {
            let tell = send.clone();
            let sound = move |core: Option<ICoreWebView2>| {
                if let Some(core) = core {
                    let core = core.cast::<ICoreWebView2_8>()?;
                    let (mut playing, mut muted) = (BOOL::default(), BOOL::default());
                    core.IsDocumentPlayingAudio(&mut playing)?;
                    core.IsMuted(&mut muted)?;
                    tell(json!({"audio":playing.as_bool(),"muted":muted.as_bool()}));
                }
                Ok(())
            };
            let muted = sound.clone();
            core.add_IsDocumentPlayingAudioChanged(
                &IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |c, _| sound(c))),
                &mut token,
            )?;
            core.add_IsMutedChanged(
                &IsMutedChangedEventHandler::create(Box::new(move |c, _| muted(c))),
                &mut token,
            )?;
        }
        if let Ok(core) = core.cast::<ICoreWebView2_15>() {
            core.add_FaviconChanged(
                &FaviconChangedEventHandler::create(Box::new(move |core, _| {
                    let Some(core) = core else { return Ok(()) };
                    let core = core.cast::<ICoreWebView2_15>()?;
                    let tell = send.clone();
                    core.GetFavicon(
                        COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG,
                        &GetFaviconCompletedHandler::create(Box::new(move |_, stream| {
                            // Icons are stored with the session, so skip oversized ones.
                            let mut bytes = vec![0u8; 24 * 1024];
                            let mut size = 0;
                            if let Some(stream) = stream {
                                let _ = stream.Read(
                                    bytes.as_mut_ptr().cast(),
                                    bytes.len() as u32,
                                    Some(&mut size),
                                );
                            }
                            if size > 0 && (size as usize) < bytes.len() {
                                bytes.truncate(size as usize);
                                tell(json!({"icon":bytes}));
                            }
                            Ok(())
                        })),
                    )
                })),
                &mut token,
            )?;
        }
    }
    Ok(())
}

pub fn color_scheme(view: &WebView, dark: Option<bool>) {
    unsafe {
        if let Ok(core) = view.webview().cast::<ICoreWebView2_13>()
            && let Ok(profile) = core.Profile()
        {
            let _ = profile.SetPreferredColorScheme(match dark {
                None => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_AUTO,
                Some(false) => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT,
                Some(true) => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK,
            });
        }
    }
}

pub fn alert(text: &str) {
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            &HSTRING::from("SearchIt"),
            MB_OK | MB_ICONERROR,
        );
    }
}

/// Waits for the process that started this one to exit after an update.
pub fn wait_for_exit(pid: u32) {
    use windows::Win32::{Foundation::CloseHandle, System::Threading::*};
    unsafe {
        if let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(process, 15_000);
            let _ = CloseHandle(process);
        }
    }
}

const PROG_ID: &str = "SearchItURL";

pub fn is_default_browser() -> bool {
    use windows::Win32::UI::Shell::*;
    let mut id = [0u16; 128];
    let mut len = id.len() as u32;
    unsafe {
        AssocQueryStringW(
            ASSOCF_NONE,
            ASSOCSTR_PROGID,
            &HSTRING::from("https"),
            None,
            Some(PWSTR(id.as_mut_ptr())),
            &mut len,
        )
        .is_ok()
            && String::from_utf16_lossy(&id).trim_end_matches('\0') == PROG_ID
    }
}

/// Lists SearchIt as a browser for this Windows user, then opens the Windows page
/// where the user picks it. Windows does not let programs make that choice.
pub fn choose_default_browser() -> windows_core::Result<()> {
    use windows::Win32::{
        System::Registry::*,
        UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL},
    };
    let exe = std::env::current_exe().map_err(windows_core::Error::from)?;
    let exe = exe.display();
    let class = format!(r"Software\Classes\{PROG_ID}");
    let app = r"Software\Clients\StartMenuInternet\SearchIt";
    let caps = format!(r"{app}\Capabilities");
    let icon = format!("{exe},0");
    for (key, name, value) in [
        (class.clone(), "", "SearchIt web page"),
        (class.clone(), "URL Protocol", ""),
        (format!(r"{class}\DefaultIcon"), "", &icon),
        (
            format!(r"{class}\shell\open\command"),
            "",
            &format!(r#""{exe}" --open "%1""#),
        ),
        (app.into(), "", "SearchIt"),
        (format!(r"{app}\DefaultIcon"), "", &icon),
        (
            format!(r"{app}\shell\open\command"),
            "",
            &format!(r#""{exe}""#),
        ),
        (caps.clone(), "ApplicationName", "SearchIt"),
        (
            caps.clone(),
            "ApplicationDescription",
            "A small, fast browser with built-in ad blocking.",
        ),
        (caps.clone(), "ApplicationIcon", &icon),
        (
            format!(r"{caps}\StartMenu"),
            "StartMenuInternet",
            "SearchIt",
        ),
        (format!(r"{caps}\URLAssociations"), "http", PROG_ID),
        (format!(r"{caps}\URLAssociations"), "https", PROG_ID),
        (r"Software\RegisteredApplications".into(), "SearchIt", &caps),
    ] {
        let value: Vec<u16> = value.encode_utf16().chain([0]).collect();
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(key),
                &HSTRING::from(name),
                REG_SZ.0,
                Some(value.as_ptr().cast()),
                (value.len() * 2) as u32,
            )
            .ok()?;
        }
    }
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
        ShellExecuteW(
            None,
            &HSTRING::from("open"),
            &HSTRING::from("ms-settings:defaultapps?registeredAppUser=SearchIt"),
            None,
            None,
            SW_SHOWNORMAL,
        );
    }
    Ok(())
}
