//! Page commands. Only the address bar can start a tool. Never interpret page
//! console output as a shell command or an arbitrary page-state update.
use super::*;
use std::hash::{BuildHasher, RandomState};

#[derive(Default)]
pub(super) struct Tools {
    zap: Cell<Option<u64>>,
    reader: Cell<Option<u64>>,
    console: RefCell<std::collections::VecDeque<String>>,
}
impl Tools {
    pub fn reset(&self) {
        self.zap.set(None);
        self.reader.set(None);
        self.console.borrow_mut().clear();
    }
}

impl Page {
    pub fn hide_removed(&self, view: &WebView, refresh: bool) {
        let (Some(app), Some(url)) = (self.app.upgrade(), view.url()) else {
            return;
        };
        let Some(host) = url.host_str() else { return };
        let sites = app.hidden.borrow();
        let host = host.strip_prefix("www.").unwrap_or(host);
        if refresh || sites[host].is_array() || sites["$css"][host].is_string() {
            view.evaluate_javascript(removed::script(host, &sites), |_| {});
        }
    }

    pub fn tool(self: &Rc<Self>, op: &str, a: &Value) {
        let id = self.id;
        let view = self.view();
        let script = match op {
            "zap" | "reader" => {
                if op == "zap" || a["size"].is_number() {
                    self.canvas.activate(self);
                    dialogs::focus(&self.canvas.window);
                }
                let token = RandomState::new().hash_one(id);
                let expression = if op == "reader" {
                    if self.tools.reader.get().is_some() {
                        return;
                    }
                    self.tools.reader.set(Some(token));
                    format!("({})({a})", include_str!("../../src/reader.js").trim())
                } else {
                    self.tools.zap.set(Some(token));
                    include_str!("../../src/zap.js").to_owned()
                };
                // Servo's evaluator returns immediately for a Promise. Scope its
                // eventual answer to this invocation and invalidate on navigation.
                let js = format!(
                    r#"(()=>{{
                  const send=console.debug.bind(console), encode=JSON.stringify
                  const reply=v=>send('searchit:{op} {token} '+encode(v))
                  try{{Promise.resolve({expression}).then(reply,()=>reply(null))}}catch{{reply(null)}}
                }})()"#
                );
                view.evaluate_javascript(js, |_| {});
                return;
            }
            "rate" => {
                let rate = a["rate"].as_f64().unwrap_or(1.).clamp(0.25, 4.);
                let players = self.media.get().unwrap().speed(Some(rate));
                format!(
                    "JSON.stringify(Math.max({players},{}({rate})))",
                    include_str!("../../src/video.js").trim()
                )
            }
            "find" => format!("({})({a})", include_str!("find.js")),
            "print" => include_str!("print.js").to_owned(),
            "tools" => match a["mode"].as_str() {
                Some("console") => {
                    emit(
                        id,
                        json!({"inspection":self.tools.console.borrow().iter().cloned().collect::<Vec<_>>().join("\n")}),
                    );
                    return;
                }
                Some("run") => {
                    let expression = a["expression"].as_str().unwrap_or("");
                    format!(
                        "(()=>{{try{{const v=(\n{expression}\n);return (typeof v==='object'?JSON.stringify(v,null,2):String(v)).slice(0,500000)}}catch(e){{return String(e)}}}})()"
                    )
                }
                _ => "document.documentElement.outerHTML.slice(0,1000000)".to_owned(),
            },
            _ => return,
        };
        let page = Rc::downgrade(self);
        let load = self.load.get();
        let command = a.clone();
        view.evaluate_javascript(script, move |result| {
            let Some(page) = page.upgrade() else { return };
            if page.load.get() != load || page.view.borrow().is_none() || command["silent"] == true {
                return;
            }
            let Ok(JSValue::String(text)) = result else {
                emit(
                    id,
                    json!({"toolError":"The page could not complete this command"}),
                );
                return;
            };
            let event = match command["op"].as_str() {
                Some("find") => json!({"found":text,"request":command["request"]}),
                Some("print") => json!({"printPage":text}),
                Some("rate") => {
                    json!({"videos":text.parse::<u32>().unwrap_or(0),"rate":command["rate"]})
                }
                _ => json!({"inspection":text}),
            };
            emit(id, event);
        });
    }

    pub fn tool_message(&self, view: &WebView, text: &str) -> bool {
        let (pending, answer) = if let Some(s) = text.strip_prefix("searchit:zap ") {
            (&self.tools.zap, s)
        } else if let Some(s) = text.strip_prefix("searchit:reader ") {
            (&self.tools.reader, s)
        } else {
            if !text.starts_with("searchit:") {
                let mut log = self.tools.console.borrow_mut();
                if log.len() == 100 {
                    log.pop_front();
                }
                log.push_back(text.chars().take(2000).collect());
            }
            return false;
        };
        if let Some((token, data)) = answer.split_once(' ')
            && let Ok(token) = token.parse::<u64>()
            && pending.get() == Some(token)
        {
            pending.take();
            let result = if data.len() <= 8192 {
                serde_json::from_str::<Value>(data).ok()
            } else {
                None
            };
            let result = result.unwrap_or_default();
            if text.starts_with("searchit:zap ") {
                let selector = result.as_str().filter(|s| !s.contains(['{', '}']));
                let host = view.url().and_then(|u| u.host_str().map(str::to_owned));
                emit(self.id, json!({"zap":selector,"zapHost":host}));
            } else if let (Some(on), Some(size @ 14..=32)) =
                (result["on"].as_bool(), result["size"].as_u64())
            {
                emit(self.id, json!({"reader":{"on":on,"size":size}}));
            } else {
                emit(self.id, json!({"reader":{"error":true}}));
            }
        }
        true
    }
}
