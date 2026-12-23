use super::*;
use native::cdp;
use std::path::PathBuf;

pub struct Agent {
    pub active: u64,
    pub next: u64,
    pub shown: bool,
    /// Whether the last action may confirm a dialog.
    pub accept: bool,
    pub uploads: Option<PathBuf>,
    pub max: usize,
}
/// Numbers of controls in a frame start at its slot times this.
const FRAME: u64 = 100_000;
fn source(a: &Value, slot: usize) -> String {
    let mut a = a.clone();
    a["base"] = json!(slot as u64 * FRAME);
    format!("{}({a})", include_str!("page.js"))
}
fn answer(v: &Value) -> Result<String, String> {
    v["ok"]
        .as_str()
        .map(|s| s.chars().take(8000).collect())
        .ok_or_else(|| {
            v["error"]
                .as_str()
                .unwrap_or("Page changed")
                .chars()
                .take(300)
                .collect()
        })
}
/// Text from all frames. Small frames, such as a payment form, come before the page's own controls.
fn combine(all: Vec<(usize, Value)>, notes: Vec<String>, snapshot: bool) -> Result<String, String> {
    let page = answer(&all[0].1)?;
    let head = if page.starts_with("new page\n") {
        3
    } else if snapshot {
        2
    } else {
        0
    };
    let mut lines = page.lines();
    let mut out: Vec<String> = notes;
    out.extend(lines.by_ref().take(head).map(String::from));
    let (mut first, mut last) = (vec![], vec![]);
    let mut room = 400;
    for (_, v) in &all[1..] {
        let text = answer(v).unwrap_or_default();
        if text.is_empty() {
            continue;
        }
        if text.len() <= room {
            room -= text.len();
            first.push(text);
        } else {
            last.push(text);
        }
    }
    out.extend(first);
    out.extend(lines.map(String::from));
    out.extend(last);
    Ok(if out.is_empty() {
        "unchanged".into()
    } else {
        out.join("\n")
    })
}
/// The one control that an agent's words mean.
fn choose(all: &[(usize, Value)], name: &str, nth: Option<u64>) -> Result<u64, String> {
    // A saved task remembers which of several equal names it used.
    if let Some(nth) = nth {
        for (_, v) in all {
            let rows: Vec<Value> =
                serde_json::from_str(&answer(v).unwrap_or_default()).unwrap_or_default();
            let hit = rows.iter().filter(|h| h[3] == true).nth(nth as usize);
            if let Some(id) = hit.and_then(|h| h[0].as_u64()) {
                return Ok(id);
            }
        }
        return Err(format!("No control named \"{name}\""));
    }
    let mut hits: Vec<Value> = vec![];
    for (_, v) in all {
        if let Ok(Value::Array(rows)) = serde_json::from_str(&answer(v).unwrap_or_default()) {
            hits.extend(rows);
        }
    }
    if hits.iter().any(|h| h[3] == true) {
        hits.retain(|h| h[3] == true);
    }
    let first = hits
        .first()
        .ok_or_else(|| format!("No control named \"{name}\""))?;
    // Several links to the same place are one choice.
    if hits.len() > 1 && (first[2] == "" || hits.iter().any(|h| h[2] != first[2])) {
        let rows: Vec<_> = hits.iter().take(6).filter_map(|h| h[1].as_str()).collect();
        return Err(format!(
            "{} controls match, use ref:\n{}",
            hits.len(),
            rows.join("\n")
        ));
    }
    first[0].as_u64().ok_or("Run snapshot again".into())
}
/// Key name, code, Windows key code, typed text and modifiers for text such as Control+a.
fn key(text: &str) -> Option<Value> {
    let mut modifiers = 0;
    let mut name = text;
    while let Some((m, rest)) = name
        .split_once('+')
        .filter(|(m, r)| !m.is_empty() && !r.is_empty())
    {
        modifiers |= match m.to_ascii_lowercase().as_str() {
            "alt" => 1,
            "control" | "ctrl" => 2,
            "meta" => 4,
            "shift" => 8,
            _ => return None,
        };
        name = rest;
    }
    let mut chars = name.chars();
    let (key, code, vk, text) = match (chars.next()?, chars.next()) {
        (c, None) => {
            let c = if modifiers & 8 != 0 {
                c.to_ascii_uppercase()
            } else {
                c
            };
            let upper = c.to_ascii_uppercase();
            let code = match upper {
                'A'..='Z' => format!("Key{upper}"),
                '0'..='9' => format!("Digit{upper}"),
                ' ' => "Space".into(),
                _ => String::new(),
            };
            let vk = if code.is_empty() { 0 } else { upper as u32 };
            (c.to_string(), code, vk, c.to_string())
        }
        _ => {
            let (key, vk, text) = *[
                ("Enter", 13, "\r"),
                ("Tab", 9, ""),
                ("Escape", 27, ""),
                ("Backspace", 8, ""),
                ("Delete", 46, ""),
                ("Space", 32, " "),
                ("ArrowLeft", 37, ""),
                ("ArrowUp", 38, ""),
                ("ArrowRight", 39, ""),
                ("ArrowDown", 40, ""),
                ("PageUp", 33, ""),
                ("PageDown", 34, ""),
                ("End", 35, ""),
                ("Home", 36, ""),
            ]
            .iter()
            .find(|k| k.0.eq_ignore_ascii_case(name))?;
            let shown = if key == "Space" { " " } else { key };
            (shown.to_string(), key.to_string(), vk, text.to_string())
        }
    };
    let text = if modifiers & 7 == 0 {
        text
    } else {
        String::new()
    };
    let kind = if text.is_empty() {
        "rawKeyDown"
    } else {
        "keyDown"
    };
    Some(
        json!({"type":kind,"key":key,"code":code,"windowsVirtualKeyCode":vk,"text":text,"modifiers":modifiers}),
    )
}
fn press(view: &Rc<WebView>, mut event: Value, tx: Reply) -> Result<(), String> {
    cdp(view, "Input.dispatchKeyEvent", event.clone(), |_| {}).map_err(|e| e.to_string())?;
    event["type"] = json!("keyUp");
    event["text"] = json!("");
    command(view, "Input.dispatchKeyEvent", event, tx, |_| {
        Ok("ok".into())
    })
}
fn point(view: &Rc<WebView>, at: &Value, click: bool, tx: Reply) -> Result<(), String> {
    let event = |kind: &str, buttons: u8| {
        let button = if buttons == 0 && kind == "mouseMoved" {
            "none"
        } else {
            "left"
        };
        json!({"type":kind,"x":at[0],"y":at[1],"button":button,"buttons":buttons,"clickCount":u8::from(button == "left")})
    };
    let send = "Input.dispatchMouseEvent";
    if click {
        for (kind, buttons) in [("mouseMoved", 0), ("mousePressed", 1)] {
            cdp(view, send, event(kind, buttons), |_| {}).map_err(|e| e.to_string())?;
        }
    }
    let last = if click { "mouseReleased" } else { "mouseMoved" };
    command(view, send, event(last, 0), tx, |_| Ok("ok".into()))
}
/// Finds the control in the page or a frame, then acts on it.
fn act(
    view: Rc<WebView>,
    frames: native::Frames,
    a: Value,
    keys: Option<Value>,
    did: Rc<RefCell<Value>>,
    tx: Reply,
) -> Result<(), String> {
    let mut look = a.clone();
    look["act"] = look["action"].take();
    look["action"] = json!("pick");
    look["limit"] = json!(8000);
    let (v, f) = (view.clone(), frames.clone());
    native::run_all(
        &v,
        &f,
        move |slot| source(&look, slot),
        move |all| {
            let fail = tx.clone();
            let result = (|| {
                let mut a = a;
                let action = a["action"].as_str().unwrap_or_default().to_owned();
                if !a["ref"].is_u64() {
                    let name = match action.as_str() {
                        "click" | "hover" | "submit" => a["name"].as_str().or(a["text"].as_str()),
                        _ => a["name"].as_str(),
                    };
                    if let Some(name) = name {
                        a["ref"] = json!(choose(&all, name, a["nth"].as_u64())?);
                    }
                }
                let slot = (a["ref"].as_u64().unwrap_or(0) / FRAME) as usize;
                if action == "press" && !a["ref"].is_u64() {
                    return press(&view, keys.ok_or("Unknown key")?, tx);
                }
                let next = view.clone();
                let all_frames = frames.clone();
                native::run(&view, &frames, slot, &source(&a, slot), move |v| {
                    did.replace(v["who"].clone());
                    let fail = tx.clone();
                    let result = answer(&v).and_then(|s| {
                        if let Some(keys) = keys {
                            return press(&next, keys, tx);
                        }
                        if s == "type" {
                            let text = a["text"].as_str().unwrap_or("");
                            if text.is_empty() {
                                return press(&next, key("Delete").ok_or("Unknown key")?, tx);
                            }
                            return command(
                                &next,
                                "Input.insertText",
                                json!({"text":text}),
                                tx,
                                |_| Ok("ok".into()),
                            );
                        }
                        let at: Value = serde_json::from_str(&s).unwrap_or_default();
                        if !at.is_array() {
                            let _ = tx.send(Ok(s));
                            return Ok(());
                        }
                        let click = action == "click";
                        if at[2].is_null() {
                            return point(&next, &at, click, tx);
                        }
                        let ask =
                            json!({"action":"frame","index":at[2],"x":at[0],"y":at[1],"limit":200});
                        let view = next.clone();
                        native::run(&next, &all_frames, 0, &source(&ask, 0), move |v| {
                            let fail = tx.clone();
                            let at = answer(&v).and_then(|s| {
                                serde_json::from_str::<Value>(&s).map_err(|e| e.to_string())
                            });
                            if let Err(e) = at.and_then(|at| point(&view, &at, click, tx)) {
                                let _ = fail.send(Err(e));
                            }
                        })
                    });
                    if let Err(e) = result {
                        let _ = fail.send(Err(e));
                    }
                })
            })();
            if let Err(e) = result {
                let _ = fail.send(Err(e));
            }
        },
    )
}
fn command(
    view: &Rc<WebView>,
    method: &str,
    params: Value,
    tx: Reply,
    done: impl FnOnce(Value) -> Result<String, String> + 'static,
) -> Result<(), String> {
    cdp(view, method, params, move |r| {
        let _ = tx.send(r.and_then(done));
    })
    .map_err(|e| e.to_string())
}
fn screenshot(view: &Rc<WebView>, clip: Value, tx: Reply) -> Result<(), String> {
    command(
        view,
        "Page.captureScreenshot",
        json!({"format":"png","clip":clip,"captureBeyondViewport":true}),
        tx,
        |v| {
            v["data"]
                .as_str()
                .map(String::from)
                .ok_or("Capture failed".into())
        },
    )
}
fn evaluate(
    view: &Rc<WebView>,
    mut a: Value,
    action: &str,
    tx: Reply,
    done: impl FnOnce(String, Reply) -> Result<(), String> + 'static,
) -> Result<(), String> {
    a["action"] = json!(action);
    a["limit"] = json!(8000);
    let expression = format!("{}({a})", include_str!("page.js"));
    cdp(
        view,
        "Runtime.evaluate",
        json!({"expression":expression,"returnByValue":true}),
        move |v| {
            let r = v.and_then(|v| {
                let o = &v["result"]["value"];
                let s = o["ok"]
                    .as_str()
                    .ok_or_else(|| o["error"].as_str().unwrap_or("Invalid element").to_string())?;
                done(s.into(), tx.clone())
            });
            if let Err(e) = r {
                let _ = tx.send(Err(e));
            }
        },
    )
    .map_err(|e| e.to_string())
}
fn upload(view: Rc<WebView>, id: u64, path: PathBuf, tx: Reply) -> Result<(), String> {
    let next = view.clone();
    let expression = format!("window.__searchit?.refs.get({id})");
    cdp(
        &view,
        "Runtime.evaluate",
        json!({"expression":expression}),
        move |r| {
            let result = r.and_then(|r| {
                let object = r["result"]["objectId"]
                    .as_str()
                    .ok_or("Run snapshot again")?;
                let args = json!({"objectId":object,"files":[path]});
                command(&next, "DOM.setFileInputFiles", args, tx.clone(), |_| {
                    Ok("ok".into())
                })
            });
            if let Err(e) = result {
                let _ = tx.send(Err(e));
            }
        },
    )
    .map_err(|e| e.to_string())
}
impl Agent {
    /// Answers a page dialog that nobody can see, and notes it for the agent.
    pub fn dialog(&mut self, app: &mut Browser, id: u64, v: &Value) {
        let Some(tab) = app.tabs.get_mut(&id).filter(|_| !self.shown) else {
            return;
        };
        let kind = v["type"].as_str().unwrap_or("");
        let asks = matches!(kind, "confirm" | "prompt");
        let accept = !asks || self.accept;
        if kind != "beforeunload" {
            let text: String = v["message"]
                .as_str()
                .unwrap_or("")
                .chars()
                .take(200)
                .collect();
            tab.notes.push(format!(
                "dialog {kind}: {text}{}",
                match (asks, accept) {
                    (true, true) => " (accepted)",
                    (true, false) => " (dismissed, repeat with accept true to confirm)",
                    _ => "",
                }
            ));
        }
        let _ = cdp(
            &tab.view,
            "Page.handleJavaScriptDialog",
            json!({"accept":accept,"promptText":v["defaultPrompt"]}),
            |_| {},
        );
    }
    pub fn handle(&mut self, app: &mut Browser, mut a: Value, tx: Reply) -> Result<(), String> {
        let action = a["action"].as_str().unwrap().to_owned();
        let action = action.as_str();
        let ok = |s: String| {
            let _ = tx.send(Ok(s));
            Ok(())
        };
        if self.shown && !matches!(action, "hide" | "tabs" | "show") {
            return Err("Human takeover active. Use hide to resume".into());
        }
        if app.policy.readonly
            && matches!(
                action,
                "fill" | "click" | "submit" | "press" | "upload" | "show"
            )
        {
            return Err("Read-only agent".into());
        }
        match action {
            "tabs" => {
                return ok(json!(
                    app.tabs
                        .iter()
                        .map(|(i, t)| json!([i, t.url, *i == self.active]))
                        .collect::<Vec<_>>()
                )
                .to_string());
            }
            "new" => {
                if a["url"].as_str().is_some_and(|s| !app.policy.permits(s)) {
                    return Err("Host not allowed".into());
                }
                if app.tabs.len() >= self.max {
                    return Err("Tab limit reached".into());
                }
                self.next += 1;
                app.create(self.next, "default", "")?;
                self.active = self.next;
                app.only(self.active);
                if a["url"].is_null() {
                    return ok(self.active.to_string());
                }
            }
            "switch" | "close" => {
                let id = a["tab"].as_u64().unwrap();
                if !app.tabs.contains_key(&id) {
                    return Err("Unknown tab".into());
                }
                if action == "close" {
                    if app.tabs.len() == 1 {
                        return Err("Keep one tab open".into());
                    }
                    app.tabs.remove(&id);
                    if self.active == id {
                        self.active = *app.tabs.keys().next().unwrap();
                    }
                } else {
                    self.active = id
                }
                app.only(self.active);
                return ok(self.active.to_string());
            }
            "show" | "hide" => {
                self.shown = action == "show";
                app.window.set_visible(self.shown);
                for tab in app.tabs.values() {
                    let _ = native::files_dialog(&tab.view, self.shown);
                }
                return ok("ok".into());
            }
            _ => {}
        }
        let tab = app.tabs.get_mut(&self.active).ok_or("Missing tab")?;
        if matches!(action, "upload" | "screenshot") && a["ref"].as_u64() >= Some(FRAME) {
            return Err("Only controls outside frames can be used here".into());
        }
        if mcp::acts(action) {
            self.accept = a["accept"] == true;
            tab.notes.clear();
            tab.busy.borrow_mut().clear();
            tab.did.take();
        }
        let v = &tab.view;
        match action {
            "did" => ok(tab.did.borrow().to_string()),
            "settle" => {
                if tab.loading {
                    return ok("loading".into());
                }
                if !tab.busy.borrow().is_empty() {
                    return ok("busy".into());
                }
                let slot = (a["ref"].as_u64().unwrap_or(0) / FRAME) as usize;
                let reply = tx.clone();
                native::run(v, &tab.frames, slot, &source(&a, slot), move |v| {
                    let _ = reply.send(answer(&v));
                })
                // The frame went away, which is as settled as it gets.
                .or_else(|_| ok("quiet".into()))
            }
            "snapshot" | "diff" => {
                let notes = std::mem::take(&mut tab.notes);
                let snapshot = action == "snapshot";
                let filter = a["text"].as_str().or(a["name"].as_str()).map(String::from);
                a["limit"] = json!(8000);
                native::run_all(
                    v,
                    &tab.frames,
                    move |slot| source(&a, slot),
                    move |all| {
                        let _ = tx.send(combine(all, notes, snapshot).map(|s| match filter {
                            Some(text) if snapshot && s == "unchanged" => {
                                format!("No control matches \"{text}\"")
                            }
                            _ => s,
                        }));
                    },
                )
            }
            "probe" => native::run_all(
                v,
                &tab.frames,
                move |slot| source(&a, slot),
                move |all| {
                    let found = all.iter().any(|(_, v)| v["ok"] == "yes");
                    let _ = tx.send(Ok(if found { "yes" } else { "no" }.into()));
                },
            ),
            "click" | "fill" | "submit" | "press" | "hover" | "scroll" => {
                let keys = match action {
                    "press" => Some(key(a["text"].as_str().unwrap_or("")).ok_or(
                        "Unknown key. Use one character, Enter, Tab, Escape, Backspace, Delete, Space, Home, End, PageUp, PageDown or ArrowUp/Down/Left/Right, with Control+, Shift+ or Alt+",
                    )?),
                    _ => None,
                };
                act(v.clone(), tab.frames.clone(), a, keys, tab.did.clone(), tx)
            }
            "new" | "open" => {
                let url = a["url"].as_str().unwrap();
                if !app.policy.permits(url) {
                    return Err("Host not allowed".into());
                }
                tab.navigate(url)?;
                tab.wait_dom = a["waitUntil"] == "dom"
                    || (a["waitUntil"].is_null() && std::env::args().any(|arg| arg == "--fast"));
                tab.navigation = None;
                tab.pending = Some(tx);
                Ok(())
            }
            "network" | "console" | "downloads" => {
                let entries = tab.log.borrow();
                let rows = entries
                    .iter()
                    .rev()
                    .filter(|v| match v[0].as_str().unwrap_or("") {
                        "download" => action == "downloads",
                        "error" | "console" => action == "console",
                        _ => action == "network",
                    })
                    .take(40)
                    .map(Value::to_string)
                    .collect::<Vec<_>>();
                ok(rows.join("\n"))
            }
            "timing" => {
                let enabled = tab.extension.as_ref().map(|id| !id.is_empty());
                let expression = r#"(()=>{const n=performance.getEntriesByType("navigation")[0];return {host:location.hostname,title:document.title.slice(0,100),ready:document.readyState,status:n?.responseStatus,domMs:Math.round(n?.domContentLoadedEventEnd),loadMs:Math.round(n?.loadEventEnd),resources:performance.getEntriesByType("resource").length}})()"#;
                command(
                    v,
                    "Runtime.evaluate",
                    json!({"expression":expression,"returnByValue":true}),
                    tx,
                    move |r| {
                        let mut value = r["result"]["value"].clone();
                        if !value.is_object() {
                            return Err("No navigation timing".into());
                        }
                        value["uboEnabled"] = json!(enabled);
                        Ok(value.to_string())
                    },
                )
            }
            "metrics" => command(v, "Performance.getMetrics", json!({}), tx, |v| {
                let mut out = json!({});
                for m in v["metrics"].as_array().into_iter().flatten() {
                    let name = m["name"].as_str().unwrap_or("");
                    if matches!(
                        name,
                        "JSHeapUsedSize"
                            | "TaskDuration"
                            | "Nodes"
                            | "Documents"
                            | "ScriptDuration"
                    ) {
                        out[name] = m["value"].clone();
                    }
                }
                Ok(out.to_string())
            }),
            "screenshot" => {
                let scale = a["scale"].as_f64().unwrap_or(1.).clamp(0.1, 2.);
                let next = v.clone();
                if a["ref"].is_u64() {
                    evaluate(v, a, "rect", tx, move |s, tx| {
                        let mut clip: Value = serde_json::from_str(&s).map_err(|_| "Bad bounds")?;
                        for k in ["width", "height"] {
                            clip[k] = json!(clip[k].as_f64().unwrap_or(1.).clamp(1., 4096.));
                        }
                        clip["scale"] = json!(scale);
                        screenshot(&next, clip, tx)
                    })
                } else {
                    let size = app
                        .window
                        .inner_size()
                        .to_logical::<f64>(app.window.scale_factor());
                    screenshot(
                        v,
                        json!({"x":0,"y":0,"width":size.width,"height":size.height,"scale":scale}),
                        tx,
                    )
                }
            }
            "upload" => {
                let root = self.uploads.as_ref().ok_or("Enable --uploads DIR first")?;
                let path = root
                    .join(a["file"].as_str().ok_or("Missing file")?)
                    .canonicalize()
                    .map_err(|e| e.to_string())?;
                if !path.is_file() || !path.starts_with(root) {
                    return Err("File outside upload directory".into());
                }
                upload(v.clone(), a["ref"].as_u64().unwrap_or(0), path, tx)
            }
            "back" | "forward" | "reload" => {
                nav(v, action).map_err(|e| e.to_string())?;
                ok("ok".into())
            }
            _ => native::run(v, &tab.frames, 0, &source(&a, 0), move |v| {
                let _ = tx.send(answer(&v));
            }),
        }
    }
}
#[test]
fn keys_and_names() {
    let k = key("Control+a").unwrap();
    assert_eq!(
        (k["modifiers"].as_u64(), k["text"].as_str()),
        (Some(2), Some(""))
    );
    assert_eq!(key("+").unwrap()["text"], "+");
    assert_eq!(key("enter").unwrap()["text"], "\r");
    assert!(key("Hyper+a").is_none() && key("Nope").is_none() && key("").is_none());
    let page = |rows: Value| vec![(0, json!({"ok":rows.to_string()}))];
    let two = page(json!([
        [1, "1 link Buy", "a", false],
        [2, "2 link Buy it", "b", false]
    ]));
    assert!(
        choose(&two, "buy", None)
            .unwrap_err()
            .contains("2 link Buy it")
    );
    let same = page(json!([
        [1, "1 link Buy", "a", false],
        [2, "2 link Buy it", "a", false]
    ]));
    assert_eq!(choose(&same, "buy", None), Ok(1));
    let exact = page(json!([
        [1, "1 link Buy it", "a", false],
        [2, "2 link Buy", "b", true]
    ]));
    assert_eq!(choose(&exact, "buy", None), Ok(2));
    assert!(choose(&page(json!([])), "buy", None).is_err());
}
