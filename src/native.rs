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
/// Runs a script of SearchIt's own. ExecuteScript would count as a click by the user, which lets
/// the page play sound and open windows.
pub fn quiet(core: &ICoreWebView2, script: &str) -> windows_core::Result<()> {
    let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
    unsafe {
        core.CallDevToolsProtocolMethod(
            &HSTRING::from("Runtime.evaluate"),
            &HSTRING::from(json!({"expression":script}).to_string()),
            &done,
        )
    }
}
/// The frames of a page in order of creation. Slot 0 stands for the page itself.
pub type Frames = Rc<RefCell<Vec<ICoreWebView2Frame2>>>;
fn add_frame(frames: &Frames, frame: ICoreWebView2Frame) -> windows_core::Result<()> {
    let mut token = 0;
    if let Ok(nested) = frame.cast::<ICoreWebView2Frame7>() {
        let all = frames.clone();
        unsafe {
            nested.add_FrameCreated(
                &FrameChildFrameCreatedEventHandler::create(Box::new(move |_, args| {
                    args.map_or(Ok(()), |a| add_frame(&all, a.Frame()?))
                })),
                &mut token,
            )?;
        }
    }
    let mut all = frames.borrow_mut();
    // A new page starts over, so the numbers stay small.
    if all.iter().all(gone) {
        all.clear();
    }
    all.push(frame.cast()?);
    Ok(())
}
fn gone(frame: &ICoreWebView2Frame2) -> bool {
    let mut gone = BOOL::default();
    unsafe { frame.IsDestroyed(&mut gone) }.is_err() || gone.as_bool()
}
pub fn watch_frames(view: &WebView) -> windows_core::Result<Frames> {
    let frames = Frames::default();
    let all = frames.clone();
    let mut token = 0;
    unsafe {
        view.webview().cast::<ICoreWebView2_4>()?.add_FrameCreated(
            &FrameCreatedEventHandler::create(Box::new(move |_, args| {
                args.map_or(Ok(()), |a| add_frame(&all, a.Frame()?))
            })),
            &mut token,
        )?;
    }
    Ok(frames)
}
/// Runs a script in one frame and hands over its result, or null if it could not run.
pub fn run(
    view: &WebView,
    frames: &Frames,
    slot: usize,
    script: &str,
    done: impl FnOnce(Value) + 'static,
) -> std::result::Result<(), String> {
    let handler = ExecuteScriptCompletedHandler::create(Box::new(move |_, s| {
        done(serde_json::from_str(&s).unwrap_or_default());
        Ok(())
    }));
    let script = HSTRING::from(script);
    let frame = match slot {
        0 => None,
        _ => Some(
            frames
                .borrow()
                .get(slot - 1)
                .filter(|f| !gone(f))
                .cloned()
                .ok_or("Run snapshot again")?,
        ),
    };
    unsafe {
        match frame {
            Some(frame) => frame.ExecuteScript(&script, &handler),
            None => view.webview().ExecuteScript(&script, &handler),
        }
    }
    .map_err(|e| e.to_string())
}
/// Runs a script in the page and all its frames. Results are in slot order.
pub fn run_all(
    view: &WebView,
    frames: &Frames,
    script: impl Fn(usize) -> String,
    done: impl FnOnce(Vec<(usize, Value)>) + 'static,
) -> std::result::Result<(), String> {
    let mut slots = vec![0];
    slots.extend(
        frames
            .borrow()
            .iter()
            .enumerate()
            .filter(|(_, f)| !gone(f))
            .map(|(i, _)| i + 1),
    );
    let left = Rc::new(std::cell::Cell::new(slots.len()));
    let results = Rc::new(RefCell::new(vec![]));
    let done = Rc::new(std::cell::Cell::new(Some(done)));
    for slot in slots {
        let (left, all, done) = (left.clone(), results.clone(), done.clone());
        let collect = move |v| {
            all.borrow_mut().push((slot, v));
            left.set(left.get() - 1);
            if left.get() == 0
                && let Some(done) = done.take()
            {
                let mut all = all.take();
                all.sort_by_key(|(slot, _)| *slot);
                done(all);
            }
        };
        if run(view, frames, slot, &script(slot), collect.clone()).is_err() {
            collect(Value::Null);
        }
    }
    Ok(())
}
/// Requests in progress that may still change the page.
pub type Busy = Rc<RefCell<std::collections::HashSet<String>>>;
pub fn observe(
    view: &WebView,
    log: Log,
    busy: Busy,
    dialog: impl Fn(Value) + Clone + 'static,
) -> windows_core::Result<()> {
    for name in [
        "Network.requestWillBeSent",
        "Network.responseReceived",
        "Network.loadingFinished",
        "Network.loadingFailed",
        "Runtime.consoleAPICalled",
        "Runtime.exceptionThrown",
        "Page.javascriptDialogOpening",
    ] {
        let entries = log.clone();
        let busy = busy.clone();
        let dialog = dialog.clone();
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
                            let request = v["requestId"].as_str().unwrap_or("").to_owned();
                            match name {
                                "Page.javascriptDialogOpening" => {
                                    dialog(v);
                                    return Ok(());
                                }
                                "Network.requestWillBeSent" => {
                                    let kind = v["type"].as_str().unwrap_or("");
                                    if matches!(kind, "Document" | "XHR" | "Fetch" | "Script") {
                                        busy.borrow_mut().insert(request);
                                    }
                                }
                                "Network.loadingFinished" => {
                                    busy.borrow_mut().remove(&request);
                                    return Ok(());
                                }
                                "Network.loadingFailed" => {
                                    busy.borrow_mut().remove(&request);
                                }
                                _ => {}
                            }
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
    for m in ["Runtime.enable", "Performance.enable", "Page.enable"] {
        cdp(view, m, json!({}), |_| {})?;
    }
    files_dialog(view, false)
}
/// Whether a page may open the Windows file picker.
pub fn files_dialog(view: &WebView, allow: bool) -> windows_core::Result<()> {
    cdp(
        view,
        "Page.setInterceptFileChooserDialog",
        json!({"enabled":!allow}),
        |_| {},
    )
}

pub fn extension_id(ext: &ICoreWebView2BrowserExtension) -> Option<(String, bool)> {
    unsafe {
        let mut enabled = BOOL::default();
        let mut raw = PWSTR::null();
        ext.IsEnabled(&mut enabled).ok()?;
        ext.Id(&mut raw).ok()?;
        Some((take_pwstr(raw), enabled.as_bool()))
    }
}
/// Only installed, enabled Web Store extensions participate. Check again after
/// the download so a user disabling or removing one wins over the update.
pub fn store_updates(
    view: &WebView,
    data: std::path::PathBuf,
    major: u64,
    package: Option<crate::store::Package>,
    proxy: EventLoopProxy<Event>,
) -> windows_core::Result<()> {
    unsafe {
        let profile = view
            .webview()
            .cast::<ICoreWebView2_13>()?
            .Profile()?
            .cast::<ICoreWebView2Profile7>()?;
        let installer = profile.clone();
        let store = data.join("store-extensions");
        profile.GetBrowserExtensions(&ProfileGetBrowserExtensionsCompletedHandler::create(
            Box::new(move |_, list| {
                let Some(list) = list else { return Ok(()) };
                let mut count = 0;
                list.Count(&mut count)?;
                let mut ids = Vec::new();
                for i in 0..count {
                    let Some((id, true)) = extension_id(&list.GetValueAtIndex(i)?) else {continue};
                    if crate::store::valid_id(&id) && store.join(&id).is_dir() {
                        ids.push(id);
                    }
                }
                if let Some(package) = package {
                    let id = package.id.clone();
                    if !ids.contains(&id) {
                        let _ = proxy.send_event(Event::Extensions(0,json!({"error":"Enable the extension before updating it."})));
                        return Ok(());
                    }
                    let Ok(swap) = package.replace(&store) else {
                        let _ = proxy.send_event(Event::Extensions(0,json!({"error":"Cannot replace extension files. Try again later."})));
                        return Ok(());
                    };
                    let path = HSTRING::from(swap.path.as_path());
                    let fallback = proxy.clone();
                    let result = installer.AddBrowserExtension(&path,
                        &ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |result, ext| {
                            let ok = result.is_ok() && ext.as_ref().and_then(extension_id).is_some_and(|(key,_)|key==id);
                            if ok {
                                swap.commit();
                                let _ = proxy.send_event(Event::Extensions(0,json!({"changed":"Extension updated. Reload open pages to apply changes."})));
                                let _ = std::fs::remove_file(store.join(format!(".review-{id}")));
                            } else {
                                drop(swap);
                                let _ = proxy.send_event(Event::Extensions(0,json!({"error":"Extension update failed. Kept the previous version."})));
                            }
                            Ok(())
                        })));
                    if result.is_err() {
                        let _ = fallback.send_event(Event::Extensions(0,json!({"error":"WebView2 could not apply the extension update."})));
                    }
                    return result;
                }
                // Extensions installed before the window shim get it and load again.
                for id in &ids {
                    let path = store.join(id);
                    if crate::store::patch(&path) {
                        installer.AddBrowserExtension(
                            &HSTRING::from(path.as_path()),
                            &ProfileAddBrowserExtensionCompletedHandler::create(Box::new(|_, _| Ok(()))),
                        )?;
                    }
                }
                if !ids.is_empty() {
                    std::thread::spawn(move || {
                        for id in ids {
                            let stamp=store.join(format!(".checked-{id}"));
                            if stamp.metadata().and_then(|m|m.modified()).ok().and_then(|t|t.elapsed().ok()).is_some_and(|age|age.as_secs()<86400){continue}
                            if crate::store::installed(&store,&id).is_none(){continue}
                            let _=std::fs::write(stamp,[]);
                            if let Ok(pkg)=crate::store::download(&data,&id,major) && pkg.updating() {
                                if pkg.review["added"].as_array().is_some_and(|a|!a.is_empty()) {
                                    let _=std::fs::write(store.join(format!(".review-{id}")),[]);
                                    let _=proxy.send_event(Event::Extensions(0,json!({"error":"An extension needs new permissions. Review it in Settings → Chrome extensions."})));
                                } else {
                                    let _=proxy.send_event(Event::StoreUpdate(data.clone(),pkg));
                                }
                            }
                        }
                    });
                }
                Ok(())
            }),
        ))
    }
}

fn bundled_id(data: &std::path::Path) -> Option<String> {
    let marker = std::fs::read_to_string(data.join("ubo-installed.txt")).ok()?;
    Some(marker.split_once('\n')?.0.to_owned())
}

pub fn manage_extensions(
    view: &WebView,
    data: &std::path::Path,
    install: Option<&std::path::Path>,
    request: &Value,
    proxy: EventLoopProxy<Event>,
) -> windows_core::Result<()> {
    let tab = request["id"].as_u64().unwrap_or_default();
    let reply = move |value| {
        let _ = proxy.send_event(Event::Extensions(tab, value));
        Ok(())
    };
    let bundled = bundled_id(data);
    let store = data.join("store-extensions");
    let target = request["extensionId"].as_str().map(str::to_owned);
    let enable = request["enable"].as_bool();
    let remove = request["remove"] == true;
    unsafe {
        let profile = view.webview().cast::<ICoreWebView2_13>()?.Profile()?
            .cast::<ICoreWebView2Profile7>()?;
        if let Some(path) = install {
            let managed = (request["op"] == "store-install").then(||path.to_owned());
            return profile.AddBrowserExtension(
                &HSTRING::from(path),
                &ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |result, ext| {
                    if result.is_err() || ext.is_none() {
                        if let Some(path) = managed { let _ = std::fs::remove_dir_all(path); }
                        return reply(json!({"error":"WebView2 could not load this extension. Check its manifest and compatibility."}));
                    }
                    reply(json!({"changed":"Extension added. Reload open pages to use it."}))
                })),
            );
        }
        profile.GetBrowserExtensions(&ProfileGetBrowserExtensionsCompletedHandler::create(
            Box::new(move |result, list| {
                let Some(list) = list.filter(|_| result.is_ok()) else {
                    return reply(json!({"error":"Could not read extensions."}));
                };
                let mut count = 0;
                list.Count(&mut count)?;
                let mut rows = vec![];
                for i in 0..count {
                    let ext = list.GetValueAtIndex(i)?;
                    let Some((id, enabled)) = extension_id(&ext) else { continue };
                    // WebView2 also enumerates its PDF viewer and clipboard component.
                    if matches!(id.as_str(), "mhjfbmdgcfjbbpaeojofohoefgiehjai" | "dgiklkfkllikcanfonkcabmbdfmgleag")
                        || bundled.as_ref() == Some(&id)
                        || id == crate::edge::ID
                    {
                        continue;
                    }
                    if target.as_ref() == Some(&id) {
                        let reply = reply.clone();
                        let folder = store.join(&id);
                        let markers = [store.join(format!(".review-{id}")),store.join(format!(".checked-{id}"))];
                        let cleanup = remove && crate::store::valid_id(&id);
                        let done = move |result: windows_core::Result<()>| {
                            if cleanup && result.is_ok() && folder.is_dir() {
                                let _ = std::fs::remove_dir_all(folder);
                                for marker in markers { let _ = std::fs::remove_file(marker); }
                            }
                            reply(if result.is_ok() {
                                json!({"changed":"Extensions updated. Reload open pages to apply changes."})
                            } else {
                                json!({"error":"WebView2 could not update this extension."})
                            })
                        };
                        if remove {
                            return ext.Remove(&BrowserExtensionRemoveCompletedHandler::create(Box::new(done)));
                        }
                        if let Some(on) = enable {
                            return ext.Enable(on, &BrowserExtensionEnableCompletedHandler::create(Box::new(done)));
                        }
                    }
                    let mut name = PWSTR::null();
                    ext.Name(&mut name)?;
                    let review = store.join(format!(".review-{id}")).is_file();
                    let manifest = crate::store::installed(&store, &id);
                    let popup = manifest.as_ref().and_then(|m| crate::store::popup(&id, m));
                    let version = manifest.map(|m| m["version"].clone());
                    rows.push(json!({"id":id,"name":take_pwstr(name),"enabled":enabled,"review":review,"version":version,"popup":popup}));
                }
                reply(json!({"rows":rows}))
            }),
        ))
    }
}

/// Leave user-installed extensions running when the bundled blocker is off.
pub fn stop_extension(view: &WebView, data: &std::path::Path) -> windows_core::Result<()> {
    let Some(bundled) = bundled_id(data) else { return Ok(()) };
    unsafe {
        view.webview()
            .cast::<ICoreWebView2_13>()?
            .Profile()?
            .cast::<ICoreWebView2Profile7>()?
            .GetBrowserExtensions(&ProfileGetBrowserExtensionsCompletedHandler::create(
                Box::new(move |_, list| {
                    let Some(list) = list else { return Ok(()) };
                    let mut count = 0;
                    list.Count(&mut count)?;
                    for i in 0..count {
                        let ext = list.GetValueAtIndex(i)?;
                        if extension_id(&ext).is_some_and(|(id, on)| id == bundled && on) {
                            ext.Enable(
                                false,
                                &BrowserExtensionEnableCompletedHandler::create(Box::new(|_| {
                                    Ok(())
                                })),
                            )?;
                        }
                    }
                    Ok(())
                }),
            ))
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
                        let ext = list.GetValueAtIndex(i)?;
                        match extension_id(&ext) {
                            Some((id, true)) if id == known => {
                                callback(known);
                                return Ok(());
                            }
                            Some((id, false)) if id == known => {
                                return ext.Enable(
                                    true,
                                    &BrowserExtensionEnableCompletedHandler::create(Box::new(
                                        move |on| {
                                            callback(on.map(|_| known).unwrap_or_default());
                                            Ok(())
                                        },
                                    )),
                                );
                            }
                            _ => {}
                        }
                    }
                }
                installer.AddBrowserExtension(
                    &HSTRING::from(path.as_path()),
                    &ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |_, ext| {
                        let id = ext
                            .as_ref()
                            .and_then(extension_id)
                            .filter(|(_, on)| *on)
                            .map_or(String::new(), |(id, _)| id);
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
                            k if k == VK_OEM_PLUS.0 || k == VK_ADD.0 => Some("+".to_string()),
                            k if k == VK_OEM_MINUS.0 || k == VK_SUBTRACT.0 => Some("-".to_string()),
                            k if k == VK_NUMPAD0.0 => Some("0".to_string()),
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
/// Low lets the runtime drop caches and swap a page out, so keep it for pages nobody looks at.
pub fn low_memory(view: &WebView, low: bool) {
    // Older runtimes can continue without this hint.
    unsafe {
        if let Ok(core) = view.webview().cast::<ICoreWebView2_19>() {
            let _ = core.SetMemoryUsageTargetLevel(if low {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
            } else {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
            });
        }
    }
}

// A single trim per idle period. Keep the renderer alive and JavaScript running.
// Windows can page these mappings back in on use. This does not reduce commit.
pub fn release_idle_pages<'a>(views: impl Iterator<Item = &'a WebView>) {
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
        ids.into_iter().for_each(trim);
    }
}
fn trim(pid: u32) {
    use windows::Win32::{
        Foundation::CloseHandle,
        System::{
            ProcessStatus::EmptyWorkingSet,
            Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA},
        },
    };
    let access = PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED_INFORMATION;
    unsafe {
        if let Ok(handle) = OpenProcess(access, false, pid) {
            let _ = EmptyWorkingSet(handle);
            let _ = CloseHandle(handle);
        }
    }
}

/// Trims the renderers of one paused page. Within a second after pausing they collect garbage, which
/// brings memory back that the low level had released. A renderer shared with a visible page soon maps its pages again.
fn release_page(core: &ICoreWebView2_3) -> windows_core::Result<()> {
    unsafe {
        let mut page = 0;
        core.cast::<ICoreWebView2_20>()?.FrameId(&mut page)?;
        let env = core.Environment()?.cast::<ICoreWebView2Environment13>()?;
        env.GetProcessExtendedInfos(&GetProcessExtendedInfosCompletedHandler::create(Box::new(
            move |_, list| {
                let Some(list) = list else { return Ok(()) };
                let (mut count, mut pids) = (0, vec![]);
                list.Count(&mut count)?;
                for i in 0..count {
                    let process = list.GetValueAtIndex(i)?;
                    let frames = process.AssociatedFrameInfos()?.GetIterator()?;
                    let mut more = BOOL::default();
                    frames.HasCurrent(&mut more)?;
                    while more.as_bool() {
                        let mut frame = frames.GetCurrent()?.cast::<ICoreWebView2FrameInfo2>()?;
                        while let Ok(parent) = frame.ParentFrameInfo() {
                            frame = parent.cast()?;
                        }
                        let mut id = 0;
                        frame.FrameId(&mut id)?;
                        if id == page {
                            let mut pid = 0;
                            process.ProcessInfo()?.ProcessId(&mut pid)?;
                            pids.push(pid as u32);
                            break;
                        }
                        frames.MoveNext(&mut more)?;
                    }
                }
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(2));
                    pids.into_iter().for_each(trim);
                });
                Ok(())
            },
        )))
    }
}

pub fn suspend_hidden(view: &WebView) {
    unsafe {
        if let Ok(core) = view.webview().cast::<ICoreWebView2_3>() {
            let _ = view.set_visible(false);
            let page = core.clone();
            let done = move |_, paused| {
                if paused {
                    let _ = release_page(&page);
                }
                Ok(())
            };
            let _ = core.TrySuspend(&TrySuspendCompletedHandler::create(Box::new(done)));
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

/// A hidden page that starts the browser process, and uBO, while the interface loads.
#[derive(Default)]
pub struct Warm {
    pub environment: Option<ICoreWebView2Environment>,
    controller: Option<ICoreWebView2Controller>,
    done: bool,
}
impl Warm {
    pub fn close(&mut self) {
        self.done = true;
        self.environment = None;
        if let Some(c) = self.controller.take() {
            let _ = unsafe { c.Close() };
        }
    }
}
/// The options must equal the ones wry uses for pages, or the runtime refuses the real page.
pub fn warm(
    window: isize,
    data: &std::path::Path,
    arguments: &str,
    extensions: bool,
) -> windows_core::Result<Rc<RefCell<Warm>>> {
    use windows::Win32::{Foundation::HWND, Globalization::*};
    let warm = Rc::new(RefCell::new(Warm::default()));
    let slot = warm.clone();
    let options = CoreWebView2EnvironmentOptions::default();
    unsafe {
        options.set_additional_browser_arguments(arguments.into());
        options.set_are_browser_extensions_enabled(extensions);
        let mut lang = [0; 85];
        LCIDToLocaleName(
            GetUserDefaultUILanguage() as u32,
            Some(&mut lang),
            LOCALE_ALLOW_NEUTRAL_NAMES,
        );
        options.set_language(String::from_utf16_lossy(&lang));
        CreateCoreWebView2EnvironmentWithOptions(
            windows_core::PCWSTR::null(),
            &HSTRING::from(data),
            &ICoreWebView2EnvironmentOptions::from(options),
            &CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |_, env| {
                let Some(env) = env.filter(|_| !slot.borrow().done) else {
                    return Ok(());
                };
                slot.borrow_mut().environment = Some(env.clone());
                env.CreateCoreWebView2Controller(
                    HWND(window as _),
                    &CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |_, c| {
                        if let Some(c) = c {
                            c.SetIsVisible(false)?;
                            let mut warm = slot.borrow_mut();
                            if warm.done {
                                c.Close()?;
                            } else {
                                warm.controller = Some(c);
                            }
                        }
                        Ok(())
                    })),
                )
            })),
        )?;
    }
    Ok(warm)
}

// uBO can reload a tab that navigates during filter initialization.
// Observe the bundled extension from its own blank page before opening a site.
pub fn wait_for_filters(
    view: &WebView,
    done: impl FnOnce(bool) + 'static,
) -> windows_core::Result<()> {
    let expression = r#"new Promise(resolve=>{
      const deadline=performance.now()+8000;
      const check=()=>{
        if(performance.now()>deadline){resolve(false);return}
        let bg;
        try { bg=chrome.extension.getBackgroundPage() }
        catch {
          // uBO restarts itself after its installation, which invalidates this page.
          setTimeout(()=>resolve(false),50);
          return
        }
        const ready=bg?.µBlock?.supportStats?.allReadyAfter;
        if(!ready||ready==="?"){setTimeout(check,10);return}
        // uBO keeps its ready-to-use filters only after 53 quiet seconds, so
        // shorter sessions would rebuild them at every launch.
        const u=bg.µBlock;
        u.hiddenSettings.selfieDelayInSeconds=5;
        if(u.selfieIsInvalid)u.selfieManager.destroy();
        resolve(true)
      };
      check();
    })"#;
    cdp(
        view,
        "Runtime.evaluate",
        json!({"expression":expression,"awaitPromise":true}),
        move |r| done(r.is_ok_and(|v| v["result"]["value"] == true)),
    )
}

pub fn hwnd(view: &WebView) -> windows_core::Result<windows::Win32::Foundation::HWND> {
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
/// Clears what a container keeps, from a time in seconds since 1970 until now.
pub fn clear_data(
    view: &WebView,
    a: &Value,
    done: impl FnOnce(bool) + 'static,
) -> windows_core::Result<()> {
    let mut kinds = COREWEBVIEW2_BROWSING_DATA_KINDS(0);
    for (name, kind) in [
        ("history", COREWEBVIEW2_BROWSING_DATA_KINDS_BROWSING_HISTORY),
        ("history", COREWEBVIEW2_BROWSING_DATA_KINDS_DOWNLOAD_HISTORY),
        ("cache", COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE),
        ("cookies", COREWEBVIEW2_BROWSING_DATA_KINDS_ALL_SITE),
    ] {
        if a[name] == true {
            kinds.0 |= kind.0;
        }
    }
    let since = a["since"].as_f64().unwrap_or(0.);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
        + 1.;
    unsafe {
        view.webview()
            .cast::<ICoreWebView2_13>()?
            .Profile()?
            .cast::<ICoreWebView2Profile2>()?
            .ClearBrowsingDataInTimeRange(
                kinds,
                since,
                now,
                &ClearBrowsingDataCompletedHandler::create(Box::new(move |r| {
                    done(r.is_ok());
                    Ok(())
                })),
            )
    }
}
/// Opens the runtime's own search bar on a page.
pub fn find(view: &WebView) -> windows_core::Result<()> {
    unsafe {
        let core = view.webview();
        let options = core
            .cast::<ICoreWebView2_2>()?
            .Environment()?
            .cast::<ICoreWebView2Environment15>()?
            .CreateFindOptions()?;
        let done = FindStartCompletedHandler::create(Box::new(|_| Ok(())));
        core.cast::<ICoreWebView2_28>()?
            .Find()?
            .Start(&options, &done)
    }
}
pub fn print(view: &WebView) -> windows_core::Result<()> {
    unsafe {
        view.webview()
            .cast::<ICoreWebView2_16>()?
            .ShowPrintUI(COREWEBVIEW2_PRINT_DIALOG_KIND_BROWSER)
    }
}

thread_local! {
    /// Selectors the user hid, by site.
    static HIDDEN: RefCell<Value> = RefCell::default();
}
pub fn set_hidden(sites: Value) {
    HIDDEN.set(sites);
}
/// Hides what the user removed from this site. A style sheet object also works where a page
/// forbids inline styles.
pub fn hide_removed(view: &ICoreWebView2) -> windows_core::Result<()> {
    let mut raw = PWSTR::null();
    unsafe { view.Source(&mut raw)? };
    let url = url::Url::parse(&take_pwstr(raw)).ok();
    let host = url.as_ref().and_then(|u| u.host_str()).unwrap_or("");
    let script = HIDDEN.with_borrow(|all| crate::removed::script(host, all));
    quiet(view, &script)
}

/// Reports an extension popup that closed itself, as most do once they are done.
pub fn watch_close(
    view: &WebView,
    id: u64,
    proxy: EventLoopProxy<Event>,
) -> windows_core::Result<()> {
    unsafe {
        view.webview().add_WindowCloseRequested(
            &WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
                let _ = proxy.send_event(Event::Page(id, json!({"closed":true})));
                Ok(())
            })),
            &mut 0,
        )
    }
}
// Everything the address bar and tab strip show about a live page.
pub fn watch_page(
    view: &WebView,
    id: u64,
    proxy: EventLoopProxy<Event>,
) -> windows_core::Result<u32> {
    let core = view.webview();
    // The controller can no longer answer this query after ProcessFailed.
    let mut browser = 0;
    unsafe { core.BrowserProcessId(&mut browser)? };
    let on_exit = proxy.clone();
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
        core.add_ContentLoading(
            &ContentLoadingEventHandler::create(Box::new(move |core, _| {
                core.map_or(Ok(()), |core| hide_removed(&core))
            })),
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
        view.controller().add_GotFocus(
            &FocusChangedEventHandler::create(Box::new(move |_, _| {
                tell(json!({"focus":true}));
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
                            let _ = on_exit.send_event(Event::BrowserExited(id, browser));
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
        // Ctrl with the mouse wheel zooms inside the runtime.
        let tell = send.clone();
        view.controller().add_ZoomFactorChanged(
            &ZoomFactorChangedEventHandler::create(Box::new(move |controller, _| {
                if let Some(controller) = controller {
                    let mut zoom = 0.;
                    controller.ZoomFactor(&mut zoom)?;
                    tell(json!({"zoom":zoom}));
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
                                use base64::{Engine, engine::general_purpose::STANDARD};
                                tell(json!({"icon":STANDARD.encode(bytes)}));
                            }
                            Ok(())
                        })),
                    )
                })),
                &mut token,
            )?;
        }
    }
    Ok(browser)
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

fn set_value(key: &str, name: &str, value: &str) -> windows_core::Result<()> {
    use windows::Win32::System::Registry::*;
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
        .ok()
    }
}

const CLIENT: &str = r"Software\Clients\StartMenuInternet\SearchIt";
const APPS: &str = r"Software\RegisteredApplications";

/// Lists SearchIt as a browser for this Windows user.
pub fn register() -> windows_core::Result<()> {
    use windows::Win32::UI::Shell::*;
    let exe = std::env::current_exe().map_err(windows_core::Error::from)?;
    let exe = exe.display();
    let class = format!(r"Software\Classes\{PROG_ID}");
    let caps = format!(r"{CLIENT}\Capabilities");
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
        (CLIENT.into(), "", "SearchIt"),
        (format!(r"{CLIENT}\DefaultIcon"), "", &icon),
        (
            format!(r"{CLIENT}\shell\open\command"),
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
        (APPS.into(), "SearchIt", &caps),
    ] {
        set_value(&key, name, value)?;
    }
    for scheme in ["http", "https"] {
        set_value(&format!(r"{caps}\URLAssociations"), scheme, PROG_ID)?;
    }
    for ext in [".htm", ".html", ".xhtml", ".svg", ".pdf"] {
        set_value(&format!(r"{caps}\FileAssociations"), ext, PROG_ID)?;
    }
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    Ok(())
}
/// Removes what `register` added. Missing entries are fine.
pub fn unregister() {
    use windows::Win32::{System::Registry::*, UI::Shell::*};
    unsafe {
        let class = format!(r"Software\Classes\{PROG_ID}");
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(class));
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(CLIENT));
        let name = HSTRING::from("SearchIt");
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(APPS), &name);
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
}
/// Shows the new version in the Windows list of installed apps, if the installer was used.
pub fn installed_version(version: &str) {
    use windows::Win32::System::Registry::*;
    let key = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\SearchIt_is1";
    let name = HSTRING::from("DisplayVersion");
    unsafe {
        if RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(key),
            &name,
            RRF_RT_REG_SZ,
            None,
            None,
            None,
        )
        .is_ok()
        {
            let _ = set_value(key, "DisplayVersion", version);
        }
    }
}

/// Opens a file, folder or Windows address with the program Windows picks for it.
pub fn launch(target: &str) -> std::result::Result<(), String> {
    use windows::Win32::UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL};
    let (verb, target) = (HSTRING::from("open"), HSTRING::from(target));
    let code = unsafe { ShellExecuteW(None, &verb, &target, None, None, SW_SHOWNORMAL) };
    // ShellExecute reports success as any value above 32.
    if code.0 as usize > 32 {
        Ok(())
    } else {
        Err("Windows could not open this".into())
    }
}
/// Selects a file in File Explorer.
pub fn reveal(path: &str) -> std::result::Result<(), String> {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{}\"", path.replace('"', "")))
        .spawn()
        .map(drop)
        .map_err(|e| e.to_string())
}
/// Keeps a name alive while SearchIt runs, so the installer can ask to close it first.
pub fn announce() {
    use windows::Win32::System::Threading::CreateMutexW;
    let _ = unsafe { CreateMutexW(None, false, &HSTRING::from("SearchItRunning")) };
}

/// Asks for a file. `save` is the suggested name when writing one.
pub fn pick(
    owner: isize,
    filter: &str,
    save: Option<&str>,
    done: impl FnOnce(std::path::PathBuf) + Send + 'static,
) {
    use windows::Win32::{Foundation::HWND, UI::Controls::Dialogs::*};
    let filter: Vec<u16> = filter
        .replace('|', "\0")
        .encode_utf16()
        .chain([0, 0])
        .collect();
    let mut file = vec![0u16; 32768];
    for (to, from) in file.iter_mut().zip(save.unwrap_or("").encode_utf16()) {
        *to = from;
    }
    let saving = save.is_some();
    // The dialog runs its own message loop, which must not block the browser.
    std::thread::spawn(move || unsafe {
        let mut ask = OPENFILENAMEW {
            lStructSize: size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: HWND(owner as *mut _),
            lpstrFilter: windows_core::PCWSTR(filter.as_ptr()),
            lpstrFile: PWSTR(file.as_mut_ptr()),
            nMaxFile: file.len() as u32,
            Flags: OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_FILEMUSTEXIST | OFN_OVERWRITEPROMPT,
            ..Default::default()
        };
        let ok = if saving {
            GetSaveFileNameW(&mut ask)
        } else {
            GetOpenFileNameW(&mut ask)
        };
        if ok.as_bool() {
            let end = file.iter().position(|c| *c == 0).unwrap_or(0);
            done(String::from_utf16_lossy(&file[..end]).into());
        }
    });
}

/// Settings of a page view that the user can switch.
pub fn protect(view: &WebView, smartscreen: bool, passwords: bool) -> windows_core::Result<()> {
    unsafe {
        let settings = view.webview().Settings()?;
        settings
            .cast::<ICoreWebView2Settings8>()?
            .SetIsReputationCheckingRequired(smartscreen)?;
        settings
            .cast::<ICoreWebView2Settings4>()?
            .SetIsPasswordAutosaveEnabled(passwords)
    }
}
pub fn dev_tools(view: &WebView) -> windows_core::Result<()> {
    unsafe { view.webview().OpenDevToolsWindow() }
}

fn permissions(view: &WebView) -> windows_core::Result<ICoreWebView2Profile4> {
    unsafe { view.webview().cast::<ICoreWebView2_13>()?.Profile()?.cast() }
}
/// Sends every site permission that differs from the default as [kind, origin, state].
pub fn sites(view: &WebView, proxy: EventLoopProxy<Event>) -> windows_core::Result<()> {
    unsafe {
        permissions(view)?.GetNonDefaultPermissionSettings(
            &GetNonDefaultPermissionSettingsCompletedHandler::create(Box::new(move |_, list| {
                let mut out = vec![];
                if let Some(list) = list {
                    let mut count = 0;
                    list.Count(&mut count)?;
                    for i in 0..count {
                        let item = list.GetValueAtIndex(i)?;
                        let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
                        let mut state = COREWEBVIEW2_PERMISSION_STATE::default();
                        let mut origin = PWSTR::null();
                        item.PermissionKind(&mut kind)?;
                        item.PermissionState(&mut state)?;
                        item.PermissionOrigin(&mut origin)?;
                        out.push(json!([kind.0, take_pwstr(origin), state.0]));
                    }
                }
                let _ = proxy.send_event(Event::Sites(out.into()));
                Ok(())
            })),
        )
    }
}
pub fn permit(
    view: &WebView,
    kind: i32,
    origin: &str,
    state: i32,
    done: impl FnOnce() + 'static,
) -> windows_core::Result<()> {
    unsafe {
        permissions(view)?.SetPermissionState(
            COREWEBVIEW2_PERMISSION_KIND(kind),
            &HSTRING::from(origin),
            COREWEBVIEW2_PERMISSION_STATE(state),
            &SetPermissionStateCompletedHandler::create(Box::new(move |_| {
                done();
                Ok(())
            })),
        )
    }
}

struct Transfer {
    tab: u64,
    browser: u32,
    op: ICoreWebView2DownloadOperation,
}
thread_local! {
    static TRANSFERS: RefCell<std::collections::HashMap<u64, Transfer>> = RefCell::default();
    static LAST_TRANSFER: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}
/// Whether `tab`, or any tab, is still downloading. Closing its view would stop that.
pub fn downloading(tab: Option<u64>) -> bool {
    TRANSFERS.with_borrow(|all| tab.map_or(!all.is_empty(), |tab| all.values().any(|t| t.tab == tab)))
}
/// Browser failure can prevent the final StateChanged callback, even on a paused transfer.
pub fn interrupt_downloads(browser: u32) -> Vec<u64> {
    TRANSFERS.with_borrow_mut(|all| {
        let mut interrupted = vec![];
        all.retain(|&id, t| {
            if t.browser == browser {
                interrupted.push(id);
                return false;
            }
            true
        });
        interrupted
    })
}
pub fn steer_download(id: u64, action: &str) -> windows_core::Result<()> {
    // Copied out first, because these calls report back before they return.
    let found = TRANSFERS.with_borrow(|all| all.get(&id).map(|t| t.op.clone()));
    let Some(op) = found else { return Ok(()) };
    unsafe {
        match action {
            "pause" => op.Pause(),
            "resume" => op.Resume(),
            "cancel" => op.Cancel(),
            _ => Ok(()),
        }
    }
}
/// Replaces the runtime's download window with events for SearchIt's own list.
pub fn watch_downloads(
    view: &WebView,
    tab: u64,
    browser: u32,
    proxy: EventLoopProxy<Event>,
) -> windows_core::Result<()> {
    let mut token = 0;
    unsafe {
        view.webview()
            .cast::<ICoreWebView2_4>()?
            .add_DownloadStarting(
                &DownloadStartingEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let op = args.DownloadOperation()?;
                    // A quick download may already have left TRANSFERS in the same millisecond.
                    let now = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_millis() as u64;
                    let id = LAST_TRANSFER.with(|last| {
                        let id = now.max(last.get() + 1);
                        last.set(id);
                        id
                    });
                    let proxy = proxy.clone();
                    let report = Rc::new(move |op: &ICoreWebView2DownloadOperation, progress: bool| {
                        if !TRANSFERS.with_borrow(|all| all.contains_key(&id)) {
                            return Ok(());
                        }
                        let (mut got, mut total) = (0, 0);
                        op.BytesReceived(&mut got)?;
                        op.TotalBytesToReceive(&mut total)?;
                        if progress {
                            let _ = proxy.send_event(Event::Transfer(json!({"id":id,"got":got,"total":total})));
                            return Ok(());
                        }
                        let mut state = COREWEBVIEW2_DOWNLOAD_STATE::default();
                        op.State(&mut state)?;
                        // A paused download counts as interrupted but can go on.
                        let state = match state {
                            COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED => "done",
                            COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED => {
                                let mut paused = BOOL::default();
                                op.CanResume(&mut paused)?;
                                if paused.as_bool() { "paused" } else { "failed" }
                            }
                            _ => "active",
                        };
                        let mut raw = PWSTR::null();
                        op.Uri(&mut raw)?;
                        let url = take_pwstr(raw);
                        let mut path = PWSTR::null();
                        op.ResultFilePath(&mut path)?;
                        let path = take_pwstr(path);
                        if matches!(state, "done" | "failed") {
                            TRANSFERS.with_borrow_mut(|all| all.remove(&id));
                        }
                        let _ = proxy.send_event(Event::Transfer(json!({"id":id,"url":url,"path":path,"got":got,"total":total,"state":state})));
                        Ok(())
                    });
                    let mut token = 0;
                    let tell = report.clone();
                    let last = std::cell::Cell::new(std::time::Instant::now());
                    op.add_BytesReceivedChanged(
                        &BytesReceivedChangedEventHandler::create(Box::new(move |op, _| {
                            if last.get().elapsed().as_millis() < 250 {
                                return Ok(());
                            }
                            last.set(std::time::Instant::now());
                            op.as_ref().map_or(Ok(()), |op| tell(op, true))
                        })),
                        &mut token,
                    )?;
                    let changed = report.clone();
                    op.add_StateChanged(
                        &StateChangedEventHandler::create(Box::new(move |op, _| {
                            op.as_ref().map_or(Ok(()), |op| changed(op, false))
                        })),
                        &mut token,
                    )?;
                    TRANSFERS.with_borrow_mut(|all| {
                        all.insert(id, Transfer { tab, browser, op: op.clone() });
                    });
                    let result = report(&op, false).and_then(|_| args.SetHandled(true));
                    if result.is_err() {
                        TRANSFERS.with_borrow_mut(|all| all.remove(&id));
                    }
                    result
                })),
                &mut token,
            )
    }
}
pub fn copy_text(owner: isize, text: &str) -> windows_core::Result<()> {
    use windows::Win32::{
        Foundation::{GlobalFree, HANDLE, HWND},
        System::{DataExchange::*, Memory::*},
    };
    const UNICODE_TEXT: u32 = 13;
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        OpenClipboard(Some(HWND(owner as _)))?;
        let put = || {
            EmptyClipboard()?;
            let memory = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2)?;
            let to = GlobalLock(memory) as *mut u16;
            if to.is_null() {
                return Err(windows_core::Error::from_thread());
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), to, wide.len());
            let _ = GlobalUnlock(memory);
            // Windows owns the memory once this succeeds.
            SetClipboardData(UNICODE_TEXT, Some(HANDLE(memory.0)))
                .map(drop)
                .inspect_err(|_| drop(GlobalFree(Some(memory))))
        };
        let result = put();
        let _ = CloseClipboard();
        result
    }
}
