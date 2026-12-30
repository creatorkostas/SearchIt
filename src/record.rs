//! Writes down what the user does in one tab, to run again as a task.
use crate::mcp::Event;
use crate::native::cdp;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::rc::Rc;
use tao::event_loop::EventLoopProxy;
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows_core::{HSTRING, PWSTR};
use wry::{WebView, WebViewExtWindows};

/// The script lives in a world of its own, so a page cannot make up steps.
const WORLD: &str = "searchit";
const CALL: &str = "searchitRecord";
const MOST: usize = 100;

pub struct Recording {
    pub tab: u64,
    steps: Vec<Value>,
    _binding: Option<Binding>,
}
struct Binding {
    view: Rc<WebView>,
    receiver: ICoreWebView2DevToolsProtocolEventReceiver,
    token: i64,
    script: Rc<RefCell<Value>>,
}
impl Recording {
    pub fn servo(tab: u64, url: &str) -> Self {
        Self {
            tab,
            steps: vec![json!({"action":"open","url":url})],
            _binding: None,
        }
    }
    pub fn start(
        view: Rc<WebView>,
        tab: u64,
        proxy: EventLoopProxy<Event>,
    ) -> std::result::Result<Self, String> {
        let url = view.url().map_err(|e| e.to_string())?;
        let script = Rc::new(RefCell::new(Value::Null));
        let begin = || -> windows_core::Result<_> {
            let mut token = 0;
            let receiver = unsafe {
                let receiver = view
                    .webview()
                    .GetDevToolsProtocolEventReceiver(&HSTRING::from("Runtime.bindingCalled"))?;
                receiver.add_DevToolsProtocolEventReceived(
                    &DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args else { return Ok(()) };
                        let mut raw = PWSTR::null();
                        args.ParameterObjectAsJson(&mut raw)?;
                        let v: Value = serde_json::from_str(&take_pwstr(raw)).unwrap_or_default();
                        if v["name"] == CALL
                            && let Ok(step) =
                                serde_json::from_str(v["payload"].as_str().unwrap_or(""))
                        {
                            let _ = proxy.send_event(Event::Step(tab, step));
                        }
                        Ok(())
                    })),
                    &mut token,
                )?;
                receiver
            };
            for m in ["Page.enable", "Runtime.enable"] {
                cdp(&view, m, json!({}), |_| {})?;
            }
            cdp(
                &view,
                "Runtime.addBinding",
                json!({"name":CALL,"executionContextName":WORLD}),
                |_| {},
            )?;
            let source = include_str!("record.js").replace("PAGE", include_str!("page.js").trim());
            let made = script.clone();
            cdp(
                &view,
                "Page.addScriptToEvaluateOnNewDocument",
                json!({"source":source,"worldName":WORLD,"runImmediately":true}),
                move |r| drop(made.replace(r.unwrap_or_default()["identifier"].take())),
            )?;
            Ok((receiver, token))
        };
        let (receiver, token) = begin().map_err(|e| e.to_string())?;
        Ok(Recording {
            tab,
            steps: vec![json!({"action":"open","url":url})],
            _binding: Some(Binding {
                view,
                receiver,
                token,
                script,
            }),
        })
    }
    /// Adds a step and returns how many there are.
    pub fn add(&mut self, mut step: Value) -> usize {
        // More typing in one field replaces what it held before.
        if step["action"] == "fill"
            && self
                .steps
                .last()
                .is_some_and(|l| l["action"] == "fill" && l["did"] == step["did"])
        {
            self.steps.pop();
        }
        // Tasks look controls up by the name in "did".
        if step["did"]["name"].as_str().is_some_and(|s| !s.is_empty()) {
            step["name"] = step["did"]["name"].clone();
        }
        if self.steps.len() < MOST {
            self.steps.push(step);
        }
        self.steps.len()
    }
    /// Adds what the user picked from the bar instead of doing it on the page.
    pub fn picture(&mut self) -> usize {
        self.add(json!({"action":"screenshot","keep":true}))
    }
    pub fn save(&self, name: &str) -> std::result::Result<String, String> {
        crate::tasks::save(name, &self.steps)
    }
}
impl Drop for Binding {
    fn drop(&mut self) {
        unsafe {
            let _ = self
                .receiver
                .remove_DevToolsProtocolEventReceived(self.token);
        }
        let script = json!({"identifier":*self.script.borrow()});
        for (m, a) in [
            ("Page.removeScriptToEvaluateOnNewDocument", script),
            ("Runtime.removeBinding", json!({"name":CALL})),
            ("Runtime.disable", json!({})),
            ("Page.disable", json!({})),
        ] {
            let _ = cdp(&self.view, m, a, |_| {});
        }
    }
}
