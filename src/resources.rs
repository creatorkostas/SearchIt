//! On-demand resource accounting. No background thread, timer, or retained process handles.
use serde_json::{Value, json};
use std::{cell::RefCell, collections::BTreeMap, time::Instant};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use windows::{
    Win32::{
        Foundation::{CloseHandle, FILETIME},
        System::{
            Diagnostics::ToolHelp::*,
            ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
            SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
            Threading::{
                GetActiveProcessorCount, GetProcessTimes, OpenProcess,
                PROCESS_QUERY_LIMITED_INFORMATION,
            },
        },
    },
    core::{IUnknown, Interface},
};
use wry::WebViewExtWindows;

/// Physical RAM in bytes, and Windows' percentage of physical RAM in use.
pub fn memory() -> Value {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: status is initialized and its size matches the Windows structure.
    if unsafe { GlobalMemoryStatusEx(&mut status) }.is_err() {
        return json!({"available":null,"total":null,"load":null});
    }
    json!({"available":status.ullAvailPhys,"total":status.ullTotalPhys,"load":status.dwMemoryLoad})
}

#[derive(Clone)]
struct Process {
    kind: &'static str,
    container: Option<String>,
    tabs: Vec<u64>,
}
struct Previous {
    created: u64,
    ticks: u64,
    at: Instant,
}
thread_local! { static PREVIOUS: RefCell<BTreeMap<u32, Previous>> = RefCell::default(); }
fn ticks(t: FILETIME) -> u64 {
    (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)
}

struct Environment {
    env: ICoreWebView2Environment,
    container: Option<String>,
    tabs: Vec<u64>,
}
fn environment(
    groups: &mut BTreeMap<usize, Environment>,
    env: ICoreWebView2Environment,
    container: Option<&str>,
    tab: Option<u64>,
) {
    let Ok(identity) = env.cast::<IUnknown>() else {
        return;
    };
    let group = groups
        .entry(identity.as_raw() as usize)
        .or_insert_with(|| Environment {
            env,
            container: container.map(str::to_owned),
            tabs: Vec::new(),
        });
    if group.container.as_deref() != container {
        group.container = None;
    }
    group.tabs.extend(tab);
}
fn web_processes(groups: BTreeMap<usize, Environment>, processes: &mut BTreeMap<u32, Process>) {
    for mut group in groups.into_values() {
        group.tabs.sort_unstable();
        group.tabs.dedup();
        // SAFETY: COM environments are used on their owning UI thread.
        unsafe {
            let Ok(env) = group.env.cast::<ICoreWebView2Environment8>() else {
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
                let Ok(info) = list.GetValueAtIndex(i) else {
                    continue;
                };
                let mut pid = 0;
                let mut kind = COREWEBVIEW2_PROCESS_KIND(-1);
                if info.ProcessId(&mut pid).is_err() || pid <= 0 {
                    continue;
                }
                let _ = info.Kind(&mut kind);
                let kind = match kind {
                    COREWEBVIEW2_PROCESS_KIND_BROWSER => "webview-browser",
                    COREWEBVIEW2_PROCESS_KIND_RENDERER => "webview-renderer",
                    COREWEBVIEW2_PROCESS_KIND_GPU => "webview-gpu",
                    COREWEBVIEW2_PROCESS_KIND_UTILITY => "webview-utility",
                    _ => "webview-other",
                };
                processes
                    .entry(pid as u32)
                    .and_modify(|p| {
                        if p.container != group.container {
                            p.container = None;
                        }
                        p.tabs.extend(group.tabs.iter().copied());
                    })
                    .or_insert_with(|| Process {
                        kind,
                        container: group.container.clone(),
                        tabs: group.tabs.clone(),
                    });
            }
        }
    }
}

/// Add only descendants executing the Servo binary. Externally opened programs
/// are deliberately excluded, even when their parent is a Servo process.
fn servo_children(processes: &mut BTreeMap<u32, Process>) {
    if !processes.values().any(|p| p.kind == "servo") {
        return;
    }
    // SAFETY: the snapshot and process entry remain valid until CloseHandle.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut children = Vec::new();
        let mut valid = Process32FirstW(snapshot, &mut entry).is_ok();
        while valid {
            let end = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            if String::from_utf16_lossy(&entry.szExeFile[..end])
                .eq_ignore_ascii_case("searchit-servo.exe")
            {
                children.push((entry.th32ProcessID, entry.th32ParentProcessID));
            }
            valid = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
        loop {
            let mut added = false;
            for &(pid, parent) in &children {
                if processes.contains_key(&pid) {
                    continue;
                }
                if let Some(p) = processes
                    .get(&parent)
                    .filter(|p| p.kind == "servo")
                    .cloned()
                {
                    processes.insert(pid, p);
                    added = true;
                }
            }
            if !added {
                break;
            }
        }
    }
}

/// Each PID appears once. Tabs name the environment/container sharing a process,
/// not an assertion that one tab exclusively owns a renderer or its memory.
/// CPU is a percentage of the whole machine, null until two successful samples.
pub fn sample(app: &crate::Browser) -> Value {
    let mut processes = BTreeMap::new();
    processes.insert(
        std::process::id(),
        Process {
            kind: "app",
            container: None,
            tabs: Vec::new(),
        },
    );
    for (pid, container, tabs) in app.servo.processes() {
        processes.insert(
            pid,
            Process {
                kind: "servo",
                container: Some(container.to_owned()),
                tabs,
            },
        );
    }
    servo_children(&mut processes);
    let mut groups = BTreeMap::new();
    for tab in app.tabs.values().chain(app.parked.iter()) {
        environment(
            &mut groups,
            tab.view.environment(),
            Some(&tab.container),
            Some(tab.id),
        );
    }
    if let Some(bar) = &app.bar {
        environment(&mut groups, bar.environment(), None, None);
    }
    if let Some((path, warm)) = &app.warm {
        if let Some(env) = warm.borrow().environment.clone() {
            let name = path.file_name().and_then(|n| n.to_str()).and_then(|n| {
                n.strip_prefix("site-")
                    .or_else(|| n.strip_prefix("native-"))
            });
            environment(&mut groups, env, name, None);
        }
    }
    web_processes(groups, &mut processes);
    // ALL_PROCESSOR_GROUPS includes machines with more than 64 logical CPUs.
    let cpus = unsafe { GetActiveProcessorCount(u16::MAX) }.max(1) as f64;
    let rows = PREVIOUS.with(|previous| {
        let mut previous = previous.borrow_mut();
        let mut next = BTreeMap::new();
        let mut rows = Vec::new();
        for (pid, mut p) in processes {
            p.tabs.sort_unstable();
            p.tabs.dedup();
            let mut cpu = None;
            let mut bytes = None;
            // SAFETY: the process handle is closed after all queries, and each
            // out-parameter points to a correctly sized initialized structure.
            unsafe {
                if let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                    let mut memory = PROCESS_MEMORY_COUNTERS::default();
                    let size = size_of_val(&memory) as u32;
                    if GetProcessMemoryInfo(handle, &mut memory, size).is_ok() { bytes = Some(memory.WorkingSetSize); }
                    let [mut created, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
                    if GetProcessTimes(handle, &mut created, &mut end, &mut kernel, &mut user).is_ok() {
                        let at = Instant::now();
                        let created = ticks(created);
                        let ticks = ticks(kernel) + ticks(user);
                        if let Some(old) = previous.get(&pid).filter(|old| old.created == created && ticks >= old.ticks) {
                            let elapsed = at.duration_since(old.at).as_secs_f64();
                            if elapsed > 0. { cpu = Some(((ticks - old.ticks) as f64 / 100_000. / elapsed / cpus).clamp(0., 100.)); }
                        }
                        next.insert(pid, Previous { created, ticks, at });
                    }
                    let _ = CloseHandle(handle);
                }
            }
            rows.push(json!({"pid":pid,"kind":p.kind,"container":p.container,"cpu":cpu,"bytes":bytes,"tabs":p.tabs}));
        }
        *previous = next;
        rows
    });
    json!({"memory":memory(),"processes":rows})
}
