//! Lets one agent at a time work in a marked tab of the desktop window.
//! Agents connect over loopback and prove access with a secret from the profile folder.
use crate::mcp::{Event, Link, Reply, call};
use crate::{Browser, agent, native, web_url};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{OnceLock, mpsc::channel};
use std::time::{Duration, Instant};
use tao::event_loop::EventLoopProxy;
use windows::Win32::Security::Cryptography::*;

const FILE: &str = "agent-window.txt";
/// How long a request waits for the user before the agent hears about it.
const ASK: Duration = Duration::from_secs(50);
static OPEN: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);

/// Holds the one place in the window until dropped.
struct Seat(EventLoopProxy<Event>);
impl Seat {
    fn take(proxy: &EventLoopProxy<Event>) -> Option<Self> {
        (!BUSY.swap(true, SeqCst)).then(|| Seat(proxy.clone()))
    }
}
impl Drop for Seat {
    fn drop(&mut self) {
        let _ = self.0.send_event(Event::AgentGone);
        BUSY.store(false, SeqCst);
    }
}
fn secret() -> Option<String> {
    let mut bytes = [0u8; 32];
    unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }
        .ok()
        .ok()?;
    Some(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
/// Opens or closes the door for agents. Closing also ends a running session.
fn listen(root: &Path, proxy: &EventLoopProxy<Event>, on: bool) -> Result<(), String> {
    static DOOR: OnceLock<String> = OnceLock::new();
    OPEN.store(on, SeqCst);
    let file = root.join(FILE);
    if !on {
        let _ = std::fs::remove_file(file);
        return Ok(());
    }
    if DOOR.get().is_none() {
        let door = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
        let port = door.local_addr().map_err(|e| e.to_string())?.port();
        let secret = secret().ok_or("No random numbers from Windows")?;
        let _ = DOOR.set(format!("{port} {secret}"));
        let proxy = proxy.clone();
        std::thread::spawn(move || {
            for stream in door.incoming().flatten() {
                let (proxy, secret) = (proxy.clone(), secret.clone());
                std::thread::spawn(move || drop(serve(stream, &secret, proxy)));
            }
        });
    }
    std::fs::write(file, DOOR.get().ok_or("Not ready")?).map_err(|e| e.to_string())
}
fn serve(stream: TcpStream, secret: &str, proxy: EventLoopProxy<Event>) -> std::io::Result<()> {
    let mut out = stream.try_clone()?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut lines = BufReader::new(stream);
    let mut first = String::new();
    lines.by_ref().take(200).read_line(&mut first)?;
    if first.trim_end() != secret || !OPEN.load(SeqCst) {
        return Ok(());
    }
    let Some(_seat) = Seat::take(&proxy) else {
        return writeln!(
            out,
            "{}",
            json!({"err":"Another agent or task is using the window"})
        );
    };
    writeln!(out, "{}", json!({"ok":""}))?;
    // An agent that went quiet frees the window. It connects again by itself.
    lines
        .get_ref()
        .set_read_timeout(Some(Duration::from_secs(600)))?;
    let link = Link::Desk(proxy);
    loop {
        let mut line = String::new();
        if lines.by_ref().take(1 << 20).read_line(&mut line)? == 0 || !OPEN.load(SeqCst) {
            return Ok(());
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(a) => call(&link, a),
            Err(_) => Err("Bad request".into()),
        };
        let reply = reply.map_or_else(|e| json!({"err":e}), |s| json!({"ok":s}));
        writeln!(out, "{reply}")?;
    }
}
/// The agent's end of the connection. Connects when first used and after a break.
pub struct Client {
    root: PathBuf,
    open: Option<BufReader<TcpStream>>,
}
impl Client {
    pub fn new(root: PathBuf) -> Self {
        Client { root, open: None }
    }
    fn exchange(stream: &mut BufReader<TcpStream>, line: &str) -> Option<Result<String, String>> {
        stream
            .get_mut()
            .write_all(format!("{line}\n").as_bytes())
            .ok()?;
        let mut reply = String::new();
        stream.read_line(&mut reply).ok().filter(|n| *n > 0)?;
        let v: Value = serde_json::from_str(&reply).ok()?;
        Some(match v["ok"].as_str() {
            Some(s) => Ok(s.into()),
            None => Err(v["err"].as_str().unwrap_or("Browser closed").into()),
        })
    }
    pub fn call(&mut self, a: &Value) -> Result<String, String> {
        const CLOSED: &str =
            "Ask the user to open SearchIt and turn on Settings, Agents in this window";
        if self.open.is_none() {
            let door = std::fs::read_to_string(self.root.join(FILE)).map_err(|_| CLOSED)?;
            let (port, secret) = door.split_once(' ').ok_or(CLOSED)?;
            let port = port.parse::<u16>().map_err(|_| CLOSED)?;
            let stream = TcpStream::connect(("127.0.0.1", port)).map_err(|_| CLOSED)?;
            stream
                .set_read_timeout(Some(Duration::from_secs(90)))
                .map_err(|e| e.to_string())?;
            let mut stream = BufReader::new(stream);
            Self::exchange(&mut stream, secret).ok_or(CLOSED)??;
            self.open = Some(stream);
        }
        let reply = self
            .open
            .as_mut()
            .and_then(|s| Self::exchange(s, &a.to_string()));
        // Not repeated by itself, because the action may already have happened.
        reply.unwrap_or_else(|| {
            self.open = None;
            Err("Connection to the window ended. Try again".into())
        })
    }
}

/// The window's side of the session: which tab, which sites, and what waits for the user.
pub struct Desk {
    pub session: agent::Agent,
    always: HashSet<String>,
    once: HashSet<String>,
    denied: HashSet<String>,
    asking: Option<(Instant, String, Value, Reply)>,
    waiting: Option<(Value, Reply)>,
    stopped: bool,
    /// A task the user started shows its tab.
    show: bool,
    task: String,
    /// An action whose control has no name yet: site and action.
    acted: Option<(String, String)>,
}
impl Desk {
    pub fn new(session: agent::Agent) -> Self {
        Desk {
            session,
            always: HashSet::new(),
            once: HashSet::new(),
            denied: HashSet::new(),
            asking: None,
            waiting: None,
            stopped: false,
            show: false,
            task: String::new(),
            acted: None,
        }
    }
    /// Adds a line to the list of what agents did here.
    fn log(&self, app: &Browser, host: &str, what: String) {
        app.emit(json!(["log", what, host, self.task]));
    }
    /// Writes down an action once the page has named the control.
    fn name_action(&mut self, app: &Browser, done: bool) {
        let Some((host, action)) = self.acted.take() else {
            return;
        };
        let tab = app.tabs.get(&self.session.active);
        let name = tab.map(|t| t.did.borrow()["name"].as_str().unwrap_or("").to_owned());
        self.log(app, &host, told(&action, &name.unwrap_or_default(), done));
    }
    pub fn owns(&self, tab: u64) -> bool {
        tab == self.session.active
    }
    pub fn call(&mut self, app: &mut Browser, a: Value, tx: Reply) {
        let fail = tx.clone();
        if let Err(e) = self.handle(app, a, tx) {
            let _ = fail.send(Err(e));
        }
    }
    fn handle(&mut self, app: &mut Browser, mut a: Value, tx: Reply) -> Result<(), String> {
        let action = a["action"].as_str().ok_or("Missing action")?.to_owned();
        match action.as_str() {
            "settle" | "diff" => {}
            "did" => self.name_action(app, true),
            _ => self.name_action(app, false),
        }
        if self.stopped {
            return Err("The user stopped this session. Ask them before you continue".into());
        }
        if self.session.shown {
            return Err("The user paused you and may be using the tab. Try again later".into());
        }
        let tab = app.tabs.get(&self.session.active);
        match action.as_str() {
            // A task lets the user do a part, until they press Continue.
            "handover" => {
                tab.ok_or("Use open first")?;
                self.session.shown = true;
                self.files(app);
                app.emit(json!(["agent", {"show":true,"handover":a["text"]}]));
                let _ = tx.send(Ok("ok".into()));
                return Ok(());
            }
            "tabs" | "new" | "switch" | "close" | "hide" | "upload" => {
                return Err("You have one tab in the user's window. Use open".into());
            }
            "show" => {
                tab.ok_or("Use open first")?;
                app.emit(json!(["agent", {"show":true}]));
                let _ = tx.send(Ok("ok".into()));
                return Ok(());
            }
            _ => {}
        }
        let url = if action == "open" {
            a["url"].as_str().unwrap_or("").to_owned()
        } else {
            tab.ok_or("Use open first")?.view.url().unwrap_or_default()
        };
        // Waiting for a page and naming a pressed control reveal nothing about the page.
        if !matches!(action.as_str(), "settle" | "did") {
            let host = url::Url::parse(&url)
                .ok()
                .filter(|_| web_url(&url))
                .and_then(|u| u.host_str().map(String::from))
                .ok_or("This page is private to the user. Use open with a web address")?;
            if self.denied.contains(&host) {
                return Err(format!("The user does not allow {host}"));
            }
            if !self.always.contains(&host) && !self.once.contains(&host) {
                app.emit(json!(["agent", {"ask":host}]));
                self.asking = Some((Instant::now(), host, a, tx));
                return Ok(());
            }
            // The page may move on before the script runs.
            if action != "open" {
                a["only"] = json!(host);
            }
        }
        if !app.tabs.contains_key(&self.session.active) {
            app.emit(json!(["agent", {"tab":true,"show":std::mem::take(&mut self.show)}]));
            self.waiting = Some((a, tx));
            return Ok(());
        }
        self.note(app, &action, &url, &a);
        self.session.handle(app, a, tx)
    }
    fn note(&mut self, app: &Browser, action: &str, url: &str, a: &Value) {
        let Ok(at) = url::Url::parse(url) else { return };
        let host = at.host_str().unwrap_or("").to_owned();
        let what = match action {
            // The rest of an address can hold private codes.
            "open" => format!(
                "Opened {host}{}",
                at.path().chars().take(120).collect::<String>()
            ),
            "read" | "markdown" | "search" | "structured" | "snapshot" => "Read the page".into(),
            "screenshot" => "Took a picture of the page".into(),
            "network" | "console" | "downloads" => format!("Looked at {action}"),
            "press" if a["ref"].is_null() && a["name"].is_null() => {
                format!("Pressed {}", key_name(a))
            }
            "back" => "Went back".into(),
            "forward" => "Went forward".into(),
            "reload" => "Reloaded the page".into(),
            "click" | "fill" | "submit" | "press" => {
                self.acted = Some((host, action.into()));
                return;
            }
            _ => return,
        };
        self.log(app, &host, what);
    }
    /// Commands from the interface.
    pub fn ui(&mut self, app: &mut Browser, a: &Value) -> Result<(), String> {
        match a["op"].as_str().unwrap_or("") {
            "agents" => {
                self.always = a["sites"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|s| s.as_str().map(String::from))
                    .collect();
                listen(&app.root, &app.proxy, a["on"] == true && !app.private)?;
            }
            "agent-tab" => {
                let id = a["id"].as_u64().ok_or("Missing tab")?;
                let made = app
                    .create(id, "default", "")
                    .and_then(|_| app.watch(id).map_err(|e| e.to_string()));
                if let Some(t) = app.tabs.get(&id) {
                    t.secure.off.set(true);
                }
                self.session.active = id;
                if let Some((next, tx)) = self.waiting.take() {
                    match made {
                        Ok(()) => self.call(app, next, tx),
                        Err(e) => drop(tx.send(Err(e))),
                    }
                }
            }
            "agent-answer" => {
                let Some((since, host, next, tx)) = self.asking.take() else {
                    return Ok(());
                };
                if a["host"] != host {
                    self.asking = Some((since, host, next, tx));
                    return Ok(());
                }
                if a["allow"] == true {
                    self.once.insert(host);
                } else {
                    self.log(app, &host, "You did not allow this site".into());
                    self.denied.insert(host);
                }
                // An agent that was told to try again must not find this done twice.
                if since.elapsed() < ASK {
                    self.call(app, next, tx);
                }
            }
            "agent-pause" => {
                self.session.shown = a["on"] == true;
                self.files(app);
            }
            "agent-stop" => {
                self.stopped = BUSY.load(SeqCst);
                self.release(app);
            }
            "agent-tasks" => app.emit(json!(["tasks", crate::tasks::load()])),
            "agent-forget" => {
                crate::tasks::forget(a["name"].as_str().unwrap_or(""))?;
                app.emit(json!(["tasks", crate::tasks::load()]));
            }
            "agent-edit" => {
                let name = a["name"].as_str().unwrap_or("").trim();
                let steps = a["steps"].as_array().ok_or("Missing steps")?;
                crate::tasks::edit(a["old"].as_str().unwrap_or(""), name, steps)?;
                app.emit(json!(["tasks", crate::tasks::load()]));
                app.emit(json!(["task", {"name":name,"saved":true}]));
            }
            "agent-files" => {
                let folder = crate::tasks::folder(a["name"].as_str().unwrap_or(""))?;
                native::launch(&folder.to_string_lossy())?;
            }
            "agent-run" => {
                let name = a["name"].as_str().unwrap_or("").to_owned();
                let values = a["values"].clone();
                let proxy = app.proxy.clone();
                let seat = Seat::take(&proxy).ok_or("An agent or task is using the window")?;
                self.show = true;
                self.task = name.clone();
                std::thread::spawn(move || {
                    let _seat = seat;
                    let told = proxy.clone();
                    let link = Link::Desk(proxy.clone());
                    let result = crate::tasks::run(&link, &name, &values, |i, n| {
                        let _ = told.send_event(Event::Task(json!({"name":name,"step":i,"of":n})));
                    });
                    let _ = proxy.send_event(Event::Task(match result {
                        Ok((_, files)) => json!({"name":name,"done":true,"files":files.len()}),
                        Err(e) => json!({"name":name,"error":e}),
                    }));
                });
            }
            _ => {}
        }
        Ok(())
    }
    /// The Windows file picker belongs to the user, so it only works while they are in charge.
    fn files(&self, app: &Browser) {
        if let Some(t) = app.tabs.get(&self.session.active) {
            let _ = native::files_dialog(&t.view, self.session.shown || self.session.active == 0);
        }
    }
    /// Hands the tab back to the user.
    fn release(&mut self, app: &mut Browser) {
        self.name_action(app, false);
        if let Some(t) = app.tabs.get(&self.session.active) {
            t.secure.off.set(false);
        }
        self.task.clear();
        self.session.shown = true;
        self.files(app);
        self.session.shown = false;
        self.session.active = 0;
        self.once.clear();
        self.denied.clear();
        self.show = false;
        let told = "The user stopped this session";
        for tx in [
            self.asking.take().map(|a| a.3),
            self.waiting.take().map(|w| w.1),
        ]
        .into_iter()
        .flatten()
        {
            let _ = tx.send(Err(told.into()));
        }
        app.emit(json!(["agent", {"done":true}]));
    }
    pub fn gone(&mut self, app: &mut Browser) {
        self.release(app);
        self.stopped = false;
    }
}
/// Keys that type something are not repeated in the list.
fn key_name(a: &Value) -> String {
    let key = a["text"].as_str().unwrap_or("");
    if key.chars().count() > 1 {
        key.chars().take(20).collect()
    } else {
        "a key".into()
    }
}
fn told(action: &str, name: &str, done: bool) -> String {
    let what = match (action, done) {
        ("click", true) => "Clicked",
        ("fill", true) => "Filled in",
        ("submit", true) => "Sent the form of",
        (_, true) => "Pressed a key in",
        ("click", false) => "Tried to click",
        ("fill", false) => "Tried to fill in",
        ("submit", false) => "Tried to send the form of",
        (_, false) => "Tried to press a key in",
    };
    if name.is_empty() {
        format!("{what} something without a name")
    } else {
        format!("{what} “{name}”")
    }
}
/// Waits for the window's answer, which may depend on the user.
pub fn wait(proxy: &EventLoopProxy<Event>, a: Value) -> Result<String, String> {
    let (tx, rx) = channel();
    proxy
        .send_event(Event::Window(a, tx))
        .map_err(|_| "Browser closed")?;
    rx.recv_timeout(ASK).map_err(|_| {
        "The page is slow, or the user has not answered SearchIt's question about this site. Try again"
            .to_owned()
    })?
}
