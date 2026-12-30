//! Pages shown by Servo. They live in a separate program, one per container, so a crash there
//! leaves SearchIt running. Its window is a child of ours and shows all its visible pages.
use crate::Cmd;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};
use tao::event_loop::EventLoopProxy;
use windows::Win32::Foundation::HWND;

// Keep the browser and its renderers in one Windows job. Other programs
// launched by the browser (including the updater) should stay independent.
fn group_renderer(child: &std::process::Child) {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::sync::OnceLock;
    use windows::Win32::{
        Foundation::HANDLE,
        System::{JobObjects::*, Threading::GetCurrentProcess},
    };
    static JOB: OnceLock<Option<OwnedHandle>> = OnceLock::new();
    // SAFETY: the job handle is owned for the application's lifetime, and the
    // limits structure and child handle remain valid throughout each call.
    unsafe {
        let job = JOB.get_or_init(|| {
            let handle = CreateJobObjectW(None, None).ok()?;
            let owned = OwnedHandle::from_raw_handle(handle.0);
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK;
            SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            )
            .ok()?;
            AssignProcessToJobObject(handle, GetCurrentProcess()).ok()?;
            Some(owned)
        });
        if let Some(job) = job {
            let _ = AssignProcessToJobObject(
                HANDLE(job.as_raw_handle()),
                HANDLE(child.as_raw_handle()),
            );
        }
    }
}

struct Page {
    container: String,
    /// The address of a page its program does not know yet.
    url: Option<String>,
    /// Its place in the window, while it is visible.
    place: Option<[i32; 4]>,
}
struct Link {
    /// Numbers the programs, so the last words of an old one are not taken for the new one's.
    run: u64,
    orders: mpsc::Sender<Value>,
    /// The last layout it got.
    layout: Option<Layout>,
    process: u32,
    /// Only a speculative process may expire. Once used, the container
    /// owns session cookies even when all of its tabs have closed.
    standby_until: Option<Instant>,
}
#[derive(PartialEq)]
struct Layout {
    parent: isize,
    above: Option<isize>,
    rects: Vec<(u64, [i32; 4])>,
}
#[derive(Default)]
pub struct Servo {
    /// What to send each running program. Dropping it ends the program.
    links: HashMap<String, Link>,
    next_expiry: Option<Instant>,
    started: u64,
    pages: HashMap<u64, Page>,
    /// What every new program has to know first.
    basics: HashMap<&'static str, Value>,
    /// The window of the interface, which lies above every page.
    pub above: Option<HWND>,
}
fn program() -> Option<PathBuf> {
    let path = crate::lists::beside_exe()?.join("searchit_servo.dll");
    path.is_file().then_some(path)
}
pub fn installed() -> bool {
    program().is_some()
}

/// Run the optional renderer in a child with the browser's executable identity.
/// Only load our sibling DLL and its dependencies, never the working directory.
pub fn run_renderer() -> i32 {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::System::LibraryLoader::*;
    use windows::core::{PCWSTR, s};
    let Some(path) = program() else { return 1 };
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: this is the versioned entry point of our packaged DLL. It takes
    // no arguments and stays loaded until this dedicated process exits.
    unsafe {
        let module = LoadLibraryExW(
            PCWSTR(wide.as_ptr()),
            None,
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        let Ok(module) = module else {
            eprintln!("Could not load Servo: {:?}", module.err());
            return 1;
        };
        let Some(entry) = GetProcAddress(module, s!("searchit_renderer_v1")) else {
            eprintln!("Incompatible Servo engine");
            return 1;
        };
        let run: unsafe extern "system" fn() -> i32 = std::mem::transmute(entry);
        run()
    }
}
impl Servo {
    /// Running container processes, including warm containers without a page.
    pub fn processes(&self) -> impl Iterator<Item = (u32, &str, Vec<u64>)> + '_ {
        self.links.iter().map(|(container, link)| {
            let tabs = self.pages.iter().filter_map(|(&id, page)|
                (page.container == *container).then_some(id)).collect();
            (link.process, container.as_str(), tabs)
        })
    }
    /// Ask current programs without retaining this command for future programs.
    pub fn broadcast(&self, a: Value) {
        for link in self.links.values() {
            let _ = link.orders.send(a.clone());
        }
    }
    pub fn has(&self, id: u64) -> bool {
        self.pages.contains_key(&id)
    }
    pub fn container(&self, id: u64) -> Option<&str> {
        self.pages.get(&id).map(|p| p.container.as_str())
    }
    pub fn clear(&mut self) {
        self.pages.clear();
        self.links.clear();
        self.next_expiry = None;
    }
    /// Something every program should know, now and when it starts.
    pub fn tell_all(&mut self, op: &'static str, a: Value) {
        if self.basics.get(op) == Some(&a) {
            return;
        }
        for link in self.links.values() {
            let _ = link.orders.send(a.clone());
        }
        self.basics.insert(op, a);
    }
    pub fn tell(&self, id: u64, mut a: Value) {
        if let Some(link) = self
            .pages
            .get(&id)
            .and_then(|p| self.links.get(&p.container))
        {
            a["id"] = id.into();
            let _ = link.orders.send(a);
        }
    }
    fn link(
        &mut self,
        container: &str,
        folder: &Path,
        flags: &[&str],
        proxy: &EventLoopProxy<Cmd>,
    ) -> Result<&mut Link, String> {
        if !self.links.contains_key(container) {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            if !installed() {
                return Err("The Servo engine is not installed".into());
            }
            let program = std::env::current_exe().map_err(|e| e.to_string())?;
            std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
            let mut child = Command::new(program)
                .arg("--servo-renderer")
                .arg(folder)
                .args(flags)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map_err(|e| format!("Servo did not start: {e}"))?;
            group_renderer(&child);
            let (Some(mut input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
                return Err("Servo did not start".into());
            };
            let (process, errors) = (child.id(), child.stderr.take());
            std::thread::spawn(move || {
                let lines = errors
                    .into_iter()
                    .flat_map(|e| BufReader::new(e).split(b'\n'));
                // Few of them, so that a chatty program leaves room for the rest of the log.
                let (mut minute, mut said) = (Instant::now(), 0);
                for line in lines.map_while(Result::ok) {
                    if minute.elapsed().as_secs() >= 60 {
                        (minute, said) = (Instant::now(), 0);
                    }
                    said += 1;
                    if said > 40 {
                        continue;
                    }
                    let line = crate::debug::clean(String::from_utf8_lossy(&line).trim());
                    crate::debug::write(json!({"servo_says":line}));
                }
            });
            self.started += 1;
            let run = self.started;
            let (link, orders) = mpsc::channel::<Value>();
            // Its own thread, so a stuck program cannot hold up the window.
            std::thread::spawn(move || {
                // ChildStdin is unbuffered. Write a whole command at once
                // instead of crossing the pipe for each JSON token.
                let mut line = Vec::with_capacity(512);
                for a in orders {
                    if serde_json::to_writer(&mut line, &a).is_err() {
                        break;
                    }
                    line.push(b'\n');
                    if input.write_all(&line).is_err() {
                        break;
                    }
                    line.clear();
                    if line.capacity() > 64 * 1024 {
                        line = Vec::with_capacity(512);
                    }
                }
            });
            let (proxy, name) = (proxy.clone(), container.to_owned());
            std::thread::spawn(move || {
                for line in BufReader::new(output).lines().map_while(Result::ok) {
                    if let Ok(v) = serde_json::from_str(&line) {
                        let _ = proxy.send_event(Cmd::Servo(run, name.clone(), v));
                    }
                }
                let code = child.wait().ok().and_then(|s| s.code());
                let _ = proxy.send_event(Cmd::Servo(run, name, json!({"gone":true,"code":code})));
            });
            for a in self.basics.values() {
                let _ = link.send(a.clone());
            }
            let link = Link {
                run,
                orders: link,
                layout: None,
                process,
                standby_until: Some(Instant::now() + Duration::from_secs(8)),
            };
            self.links.insert(container.to_owned(), link);
        }
        self.links
            .get_mut(container)
            .ok_or_else(|| "Servo did not start".into())
    }
    /// Queue the import before the first layout can start a navigation.
    pub fn handoff(
        &mut self,
        container: &str,
        folder: &Path,
        flags: &[&str],
        proxy: &EventLoopProxy<Cmd>,
        request: Value,
    ) -> Result<(), String> {
        let link = self.link(container, folder, flags, proxy)?;
        link.standby_until = None;
        link.orders
            .send(request)
            .map_err(|_| "Servo stopped".into())
    }
    /// Starts the program of a container before its first page, and lets it get ready.
    pub fn warm(
        &mut self,
        container: &str,
        parent: isize,
        folder: &Path,
        flags: &[&str],
        proxy: &EventLoopProxy<Cmd>,
    ) -> Result<(), String> {
        let link = self.link(container, folder, flags, proxy)?;
        let _ = link.orders.send(json!({"op":"warm","parent":parent}));
        if let Some(until) = &mut link.standby_until {
            *until = Instant::now() + Duration::from_secs(8);
            let at = *until;
            self.next_expiry.get_or_insert(at);
        }
        Ok(())
    }
    /// Closing the command pipe lets an unused helper shut down normally.
    pub fn expire_standby(&mut self) -> Option<Instant> {
        let deadline = self.next_expiry?;
        let now = Instant::now();
        if now < deadline {
            return Some(deadline);
        }
        let mut next = None;
        self.links.retain(|_, link| {
            let Some(at) = link.standby_until else {
                return true;
            };
            if at <= now {
                return false;
            }
            next = Some(next.map_or(at, |t: Instant| t.min(at)));
            true
        });
        self.next_expiry = next;
        next
    }
    /// Forgets which pages are visible, before the next ones are placed.
    pub fn hide(&mut self) {
        self.pages.values_mut().for_each(|p| p.place = None);
    }
    pub fn reposition(&mut self, id: u64, place: [i32; 4]) -> bool {
        let Some(page) = self.pages.get_mut(&id) else { return false };
        page.place = Some(place);
        true
    }
    /// Gives a page a place in the window, and starts its program first if needed.
    pub fn place(
        &mut self,
        id: u64,
        url: &str,
        container: &str,
        place: [i32; 4],
        (folder, flags): (&Path, &[&str]),
        proxy: &EventLoopProxy<Cmd>,
    ) -> Result<(), String> {
        if !self.has(id) {
            self.link(container, folder, flags, proxy)?.standby_until = None;
            let page = Page {
                container: container.to_owned(),
                url: Some(url.to_owned()),
                place: None,
            };
            self.pages.insert(id, page);
        }
        if let Some(page) = self.pages.get_mut(&id) {
            page.place = Some(place);
        }
        Ok(())
    }
    /// Sends the programs whose pages changed their new places.
    pub fn arrange(&mut self, parent: isize) {
        let above = self.above.map(|w| w.0 as isize);
        for (name, link) in &mut self.links {
            let mut rects = Vec::new();
            let mut opening = false;
            for (&id, page) in &self.pages {
                if page.container == *name && let Some(rect) = page.place {
                    opening |= page.url.is_some();
                    rects.push((id, rect));
                }
            }
            let layout = Layout { parent, above, rects };
            if !opening && link.layout.as_ref() == Some(&layout) {
                continue;
            }
            // Same order as Canvas::layout. The address travels only on creation.
            let pages = layout.rects.iter().map(|(id, [x, y, w, h])| {
                let mut row = vec![Value::from(*id), (*x).into(), (*y).into(), (*w).into(), (*h).into()];
                if let Some(url) = self.pages.get_mut(id).and_then(|p| p.url.take()) {
                    row.push(Value::String(url));
                }
                Value::Array(row)
            }).collect();
            let mut message = json!({"op":"layout","parent":parent,"above":above});
            message["pages"] = Value::Array(pages);
            let _ = link.orders.send(message);
            link.layout = Some(layout);
        }
    }
    pub fn close(&mut self, id: u64) {
        self.tell(id, json!({"op":"drop"}));
        self.pages.remove(&id);
    }
    /// Clears what a container keeps, also when no page of it is open.
    pub fn erase(
        &mut self,
        container: &str,
        a: &Value,
        folder: &Path,
        flags: &[&str],
        proxy: &EventLoopProxy<Cmd>,
    ) -> Result<(), String> {
        if installed() && folder.is_dir() {
            let link = self.link(container, folder, flags, proxy)?;
            link.standby_until = None;
            let _ = link.orders.send(a.clone());
        }
        Ok(())
    }
    /// Whether a message comes from the program that shows this container now.
    pub fn current(&self, run: u64, container: &str) -> bool {
        self.links.get(container).is_some_and(|l| l.run == run)
    }
    /// The memory and processor time a program uses, for the debug log.
    pub fn used(&self, container: &str) -> Value {
        let link = self.links.get(container);
        link.map_or(Value::Null, |l| crate::native::used(l.process))
    }
    /// Remove all of this program's pages before the shell redraws any split.
    pub fn gone(&mut self, container: &str) -> Vec<u64> {
        self.links.remove(container);
        let mut lost = Vec::new();
        self.pages.retain(|&id, page| {
            if page.container != container {
                return true;
            }
            lost.push(id);
            false
        });
        lost
    }
}
