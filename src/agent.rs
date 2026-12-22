use super::*;
use native::cdp;
use std::path::PathBuf;

pub struct Agent {
    pub active: u64,
    pub next: u64,
    pub shown: bool,
    pub uploads: Option<PathBuf>,
    pub max: usize,
}
fn script(view: &WebView, a: Value, tx: Reply) -> Result<(), String> {
    let js = format!("{}({a})", include_str!("page.js"));
    view.evaluate_script_with_callback(&js, move |s| {
        let v: Value = serde_json::from_str(&s).unwrap_or_default();
        let _ = tx.send(
            v["ok"]
                .as_str()
                .map(|s| s.chars().take(8000).collect())
                .ok_or_else(|| {
                    v["error"]
                        .as_str()
                        .unwrap_or("Page changed")
                        .chars()
                        .take(180)
                        .collect()
                }),
        );
    })
    .map_err(|e| e.to_string())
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
fn upload(view: Rc<WebView>, path: PathBuf, tx: Reply) -> Result<(), String> {
    let v = view.clone();
    cdp(&view, "DOM.getDocument", json!({"depth":0}), move |r| {
        let result = r.and_then(|doc| {
            let next = v.clone();
            let reply = tx.clone();
            let query = json!({
                "nodeId":doc["root"]["nodeId"],
                "selector":"input[type=file][data-searchit-upload]"
            });
            cdp(&v, "DOM.querySelector", query, move |node| {
                let result = node.and_then(|node| {
                    let args = json!({"nodeId":node["nodeId"],"files":[path]});
                    command(&next, "DOM.setFileInputFiles", args, reply.clone(), |_| {
                        Ok("ok".into())
                    })
                });
                if let Err(e) = result {
                    let _ = reply.send(Err(e));
                }
            })
            .map_err(|e| e.to_string())
        });
        if let Err(e) = result {
            let _ = tx.send(Err(e));
        }
    })
    .map_err(|e| e.to_string())
}
impl Agent {
    pub fn handle(&mut self, app: &mut Browser, a: Value, tx: Reply) -> Result<(), String> {
        let action = a["action"].as_str().unwrap();
        let ok = |s: String| {
            let _ = tx.send(Ok(s));
            Ok(())
        };
        if self.shown && !matches!(action, "hide" | "tabs" | "show") {
            return Err("Human takeover active. Use hide to resume".into());
        }
        if app.policy.readonly && matches!(action, "fill" | "click" | "submit" | "upload" | "show")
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
                return ok("ok".into());
            }
            _ => {}
        }
        let tab = app.tabs.get_mut(&self.active).ok_or("Missing tab")?;
        let v = &tab.view;
        match action {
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
                let next = v.clone();
                evaluate(v, a, "mark", tx, move |_, tx| upload(next, path, tx))
            }
            "back" | "forward" | "reload" => {
                nav(v, action).map_err(|e| e.to_string())?;
                ok("ok".into())
            }
            _ => script(v, a, tx),
        }
    }
}
