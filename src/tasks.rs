//! Jobs the user or an agent saved, to run again with one click.
use crate::mcp::{Link, step};
use serde_json::{Value, json};
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn file() -> Result<PathBuf, String> {
    let home = std::env::var_os("LOCALAPPDATA").ok_or("No profile folder")?;
    Ok(PathBuf::from(home).join("SearchIt").join("tasks.json"))
}
/// All tasks, as [{name, steps}].
pub fn load() -> Vec<Value> {
    file()
        .ok()
        .and_then(|f| std::fs::read(f).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}
fn store(tasks: &[Value]) -> Result<(), String> {
    let (file, temp) = (
        file()?,
        file()?.with_extension(format!("{}.tmp", std::process::id())),
    );
    std::fs::create_dir_all(file.parent().ok_or("No folder")?)
        .and_then(|_| std::fs::write(&temp, json!(tasks).to_string()))
        .and_then(|_| std::fs::rename(temp, file))
        .map_err(|e| e.to_string())
}
pub fn forget(name: &str) -> Result<(), String> {
    let mut all = load();
    all.retain(|t| t["name"] != name);
    store(&all)
}
/// The steps worth repeating. Controls are kept by name, because numbers change.
fn steps(history: &[Value]) -> Result<Vec<Value>, String> {
    let mut out = vec![];
    for a in history {
        let action = a["action"].as_str().unwrap_or("");
        if !(crate::mcp::acts(action) || matches!(action, "open" | "wait") || a["keep"] == true) {
            continue;
        }
        let mut step = json!({"action":action});
        for key in ["url", "waitUntil", "text", "accept", "timeout"] {
            if !a[key].is_null() {
                step[key] = a[key].clone();
            }
        }
        if a["ref"].is_u64()
            || a["name"].is_string()
            || matches!(action, "click" | "hover" | "submit")
        {
            let who = &a["did"];
            let name = who["name"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    format!(
                        "Step {} ({action}) used a control without a label",
                        out.len() + 1
                    )
                })?;
            step["name"] = json!(name);
            step["nth"] = who["nth"].clone();
            if who["secret"] == true {
                step["secret"] = json!(true);
                step["text"] = json!("");
            }
            if matches!(action, "click" | "hover" | "submit") {
                step.as_object_mut().map(|s| s.remove("text"));
            }
        }
        out.push(step);
    }
    if out.first().is_none_or(|s| s["action"] != "open") {
        return Err("A task starts with open. Pass index of that step in history".into());
    }
    Ok(out)
}
fn named(name: &str) -> Result<&str, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 60 {
        return Err("Use a name of 1 to 60 characters".into());
    }
    Ok(name)
}
pub fn save(name: &str, history: &[Value]) -> Result<String, String> {
    let name = named(name)?;
    let steps = steps(history)?;
    let secret = steps.iter().any(|s| s["secret"] == true);
    let told = format!(
        "Saved {} steps as \"{name}\"{}",
        steps.len(),
        if secret {
            ". Passwords and card numbers were left out, so the user does that part first"
        } else {
            ""
        }
    );
    let mut all = load();
    all.retain(|t| t["name"] != name);
    all.push(json!({"name":name,"steps":steps}));
    store(&all)?;
    Ok(told)
}
/// Checks steps the user put together, and keeps only what they need.
fn check(steps: &[Value]) -> Result<Vec<Value>, String> {
    if steps.first().is_none_or(|s| s["action"] != "open") {
        return Err("A task starts with opening a page".into());
    }
    if steps.len() > 100 {
        return Err("A task holds up to 100 steps".into());
    }
    let mut out = vec![];
    for (i, a) in steps.iter().enumerate() {
        let text = |k: &str| a[k].as_str().map_or("", str::trim);
        let number = |k: &str, most: u64| a[k].as_u64().is_some_and(|n| (1..=most).contains(&n));
        let action = text("action");
        let wrong = match action {
            "open" => {
                let url = text("url");
                (!crate::web_url(url) && !url.starts_with("{{")).then_some("needs a web address")
            }
            "click" | "hover" | "submit" | "fill" => {
                (text("name").is_empty()).then_some("needs the name of the control")
            }
            "press" => (!text("text").contains("{{")
                && crate::agent::key(a["text"].as_str().unwrap_or("")).is_none())
            .then_some("needs a key such as Enter, Tab, Escape, ArrowDown or Control+a"),
            "wait" => (text("text").is_empty()).then_some("needs the text to wait for"),
            "scroll" => (!matches!(text("text"), "up" | "down" | "top" | "bottom")
                && text("name").is_empty())
            .then_some("needs a direction"),
            "pause" => (!number("seconds", 600)).then_some("takes 1 to 600 seconds"),
            // The first of the repeated steps must exist.
            "repeat" => (!number("back", i as u64) || !number("times", 100))
                .then_some("repeats steps above it, up to 100 times"),
            "back" | "forward" | "reload" | "screenshot" | "collect" | "handover" => None,
            _ => Some("is unknown"),
        };
        if let Some(wrong) = wrong {
            return Err(format!("Step {} {wrong}", i + 1));
        }
        let mut step = json!({"action":action});
        for key in [
            "url",
            "waitUntil",
            "text",
            "accept",
            "timeout",
            "name",
            "nth",
            "secret",
            "optional",
            "full",
            "seconds",
            "back",
            "times",
        ] {
            if !a[key].is_null() {
                step[key] = a[key].clone();
            }
        }
        if action == "fill" && !a["text"].is_string() {
            step["text"] = json!("");
        }
        // A blank is asked for at every run. Anything else in a password field is not kept.
        if step["secret"] == true
            && !(text("text").starts_with("{{") && text("text").ends_with("}}"))
        {
            step["text"] = json!("");
        }
        out.push(step);
    }
    Ok(out)
}
/// Saves a task from the editor, in the place of the one it changes.
pub fn edit(old: &str, name: &str, steps: &[Value]) -> Result<(), String> {
    let name = named(name)?;
    let task = json!({"name":name,"steps":check(steps)?});
    let mut all = load();
    if name != old && all.iter().any(|t| t["name"] == name) {
        return Err(format!("There is already a task named \"{name}\""));
    }
    match all.iter_mut().find(|t| !old.is_empty() && t["name"] == old) {
        Some(t) => *t = task,
        None => all.push(task),
    }
    store(&all)
}
/// Splits text at its first "{{blank}}".
fn blank(text: &str) -> Option<(&str, &str, &str)> {
    let (before, rest) = text.split_once("{{")?;
    let (name, after) = rest.split_once("}}")?;
    Some((before, name.trim(), after))
}
const BLANKS: [&str; 3] = ["url", "name", "text"];
/// The names of the blanks that a run needs values for.
fn blanks(task: &Value) -> Vec<&str> {
    let mut out = vec![];
    for step in task["steps"].as_array().into_iter().flatten() {
        for mut text in BLANKS.iter().filter_map(|k| step[k].as_str()) {
            while let Some((_, name, after)) = blank(text) {
                if !out.contains(&name) {
                    out.push(name);
                }
                text = after;
            }
        }
    }
    out
}
/// The name of a task, with its blanks.
pub fn title(task: &Value) -> String {
    let (name, blanks) = (task["name"].as_str().unwrap_or(""), blanks(task));
    if blanks.is_empty() {
        return name.into();
    }
    format!("{name} (values: {})", blanks.join(", "))
}
fn filled(mut text: &str, values: &Value, url: bool) -> String {
    // A blank may be the whole address. Inside one, its value must not change the rest.
    let url = url && !text.starts_with("{{");
    let mut out = String::new();
    while let Some((before, name, after)) = blank(text) {
        out.push_str(before);
        for b in values[name].as_str().unwrap_or("").chars() {
            if url && !(b.is_ascii_alphanumeric() || "-_.~".contains(b)) {
                let mut bytes = [0; 4];
                for b in b.encode_utf8(&mut bytes).bytes() {
                    out.push_str(&format!("%{b:02X}"));
                }
            } else {
                out.push(b);
            }
        }
        text = after;
    }
    out + text
}
/// Where the pictures and texts of a task go.
pub fn folder(name: &str) -> Result<PathBuf, String> {
    use windows::Win32::{System::Com::CoTaskMemFree, UI::Shell::*};
    let raw = unsafe { SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_DEFAULT, None) }
        .map_err(|e| e.to_string())?;
    let pictures = unsafe { raw.to_string() }.map_err(|e| e.to_string());
    unsafe { CoTaskMemFree(Some(raw.0.cast())) };
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " -_".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    Ok(PathBuf::from(pictures?).join("SearchIt").join(safe.trim()))
}
/// The files of one run, named after the time it started.
struct Files {
    start: PathBuf,
    made: Vec<PathBuf>,
}
impl Files {
    fn new(name: &str) -> Result<Self, String> {
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        let start = folder(name)?.join(format!(
            "{}-{:02}-{:02} {:02}-{:02}-{:02}",
            t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
        ));
        Ok(Files {
            start,
            made: vec![],
        })
    }
    /// Pictures get a file each, and all text of a run goes into one.
    fn add(&mut self, end: &str, bytes: &[u8]) -> Result<(), String> {
        let mut path = self.start.clone().into_os_string();
        path.push(end);
        let path = PathBuf::from(path);
        std::fs::create_dir_all(path.parent().ok_or("No folder")?)
            .and_then(|_| {
                let mut file = std::fs::File::options();
                file.create(true).append(true).open(&path)?.write_all(bytes)
            })
            .map_err(|e| format!("could not save to {}: {e}", path.display()))?;
        if !self.made.contains(&path) {
            self.made.push(path);
        }
        Ok(())
    }
}
/// Waits while the user has the tab. Fails once they stopped the task.
fn turn(link: &Link) -> Result<bool, String> {
    let mut waited = false;
    loop {
        match crate::mcp::call(link, json!({"action":"settle","limit":20})) {
            Err(e) if e.starts_with("The user paused") => waited = true,
            Err(e) if e.starts_with("The user stopped") => return Err(e),
            _ => return Ok(waited),
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}
/// The readable text of the page, in as many parts as it takes.
fn text(link: &Link) -> Result<String, String> {
    let mut out = String::new();
    loop {
        let offset = out.encode_utf16().count();
        let part = json!({"action":"markdown","offset":offset,"limit":8000});
        let part = crate::mcp::call(link, part)?;
        // shortcut: 2 million characters, upgrade by asking the page for a stream
        if part.is_empty() || offset > 2_000_000 {
            return Ok(out);
        }
        out += &part;
    }
}
fn perform(link: &Link, a: &Value, files: &mut Files) -> Result<String, String> {
    match a["action"].as_str().unwrap_or("") {
        "pause" => {
            let end = Instant::now() + Duration::from_secs(a["seconds"].as_u64().unwrap_or(1));
            while Instant::now() < end {
                std::thread::sleep(Duration::from_millis(250));
                turn(link)?;
            }
            Ok("ok".into())
        }
        "handover" => {
            if !matches!(link, Link::Desk(_)) {
                return Err("needs the user. They can run this task in their window".into());
            }
            crate::mcp::call(link, a.clone())?;
            turn(link)?;
            Ok("ok".into())
        }
        "screenshot" => {
            let picture = crate::block::decode(&step(link, a.clone(), &mut vec![])?);
            let count = files.made.len() + 1;
            files.add(&format!(" {count}.png"), &picture)?;
            Ok("ok".into())
        }
        "collect" => {
            let text = text(link)?;
            if text.is_empty() {
                return Err("found no text on the page".into());
            }
            files.add(".txt", format!("{text}\n\n").as_bytes())?;
            Ok("ok".into())
        }
        _ => step(link, a.clone(), &mut vec![]),
    }
}
/// Runs a task and returns the last answer of the page and the files it made.
pub fn run(
    link: &Link,
    name: &str,
    values: &Value,
    progress: impl Fn(usize, usize),
) -> Result<(String, Vec<PathBuf>), String> {
    let task = load().into_iter().find(|t| t["name"] == name);
    let task = task.ok_or_else(|| format!("No task named \"{name}\""))?;
    let steps = task["steps"].as_array().ok_or("Damaged task")?;
    let missing: Vec<_> = blanks(&task)
        .into_iter()
        .filter(|b| !values[b].is_string())
        .collect();
    if !missing.is_empty() {
        return Err(format!("Give values for: {}", missing.join(", ")));
    }
    let mut files = Files::new(name)?;
    let mut last = String::new();
    let mut rounds = vec![0; steps.len()];
    let mut i = 0;
    while let Some(a) = steps.get(i) {
        progress(i + 1, steps.len());
        let what = format!(
            "Step {} ({} {})",
            i + 1,
            a["action"].as_str().unwrap_or(""),
            a["name"].as_str().or(a["url"].as_str()).unwrap_or("")
        );
        if a["action"] == "repeat" {
            rounds[i] += 1;
            if rounds[i] <= a["times"].as_u64().unwrap_or(0) {
                i = i.saturating_sub(a["back"].as_u64().unwrap_or(0) as usize);
            } else {
                rounds[i] = 0;
                i += 1;
            }
            continue;
        }
        if a["secret"] == true && a["text"].as_str().and_then(blank).is_none() {
            return Err(format!(
                "{what} needs a password or card number, which tasks do not keep. Do that part yourself first, or edit the task to ask for it"
            ));
        }
        let mut a = a.clone();
        for key in BLANKS {
            if let Some(text) = a[key].as_str() {
                a[key] = json!(filled(text, values, key == "url"));
            }
        }
        let optional = a["optional"] == true;
        // Controls can appear later than they did while recording.
        let patience = Duration::from_secs(if optional { 3 } else { 8 });
        let mut start = Instant::now();
        loop {
            match perform(link, &a, &mut files) {
                Ok(answer) => {
                    last = answer;
                    break;
                }
                Err(e) => {
                    if turn(link).map_err(|e| format!("{what}: {e}"))? {
                        start = Instant::now();
                    } else if e.starts_with("No control named") && start.elapsed() < patience {
                        std::thread::sleep(Duration::from_millis(300));
                    } else if optional {
                        break;
                    } else {
                        return Err(format!("{what}: {e}"));
                    }
                }
            }
        }
        i += 1;
    }
    Ok((last, files.made))
}
#[test]
fn checks_and_fills_edited_steps() {
    let open = json!({"action":"open","url":"https://a.example/?q={{Dish}}"});
    let good = [
        open.clone(),
        json!({"action":"fill","name":"Password","text":"pw","secret":true,"did":1}),
        json!({"action":"fill","name":"Password","text":"{{Password}}","secret":true}),
        json!({"action":"repeat","back":3,"times":2}),
    ];
    let s = check(&good).unwrap();
    assert_eq!(
        s[1],
        json!({"action":"fill","name":"Password","text":"","secret":true})
    );
    assert_eq!(s[2]["text"], "{{Password}}");
    for bad in [
        json!({"action":"repeat","back":2,"times":2}),
        json!({"action":"pause","seconds":0}),
        json!({"action":"press","text":"Nope"}),
        json!({"action":"click","name":" "}),
        json!({"action":"open","url":"file:///C:/x"}),
        json!({"action":"save"}),
    ] {
        assert!(check(&[open.clone(), bad.clone()]).is_err(), "{bad}");
    }
    assert!(check(&good[1..]).is_err());
    let task = json!({"name":"t","steps":s});
    assert_eq!(title(&task), "t (values: Dish, Password)");
    let v = json!({"Dish":"a&b {{x}} ü"});
    assert_eq!(
        filled("https://a/?q={{ Dish }}&z", &v, true),
        "https://a/?q=a%26b%20%7B%7Bx%7D%7D%20%C3%BC&z"
    );
    assert_eq!(filled("{{Dish}}!", &v, false), "a&b {{x}} ü!");
    assert_eq!(filled("{{open", &v, false), "{{open");
}
#[test]
fn keeps_names_and_drops_secrets() {
    let done = [
        json!({"action":"open","url":"https://a.example/","limit":1600}),
        json!({"action":"snapshot"}),
        json!({"action":"fill","ref":3,"text":"pw","did":{"name":"Password","nth":0,"secret":true}}),
        json!({"action":"click","text":"go","did":{"name":"Go","nth":1,"secret":false}}),
        json!({"action":"press","text":"Enter"}),
    ];
    let s = steps(&done).unwrap();
    assert_eq!(s.len(), 4);
    assert!(!json!(s).to_string().contains("pw"));
    assert_eq!(s[2], json!({"action":"click","name":"Go","nth":1}));
    assert_eq!(s[3], json!({"action":"press","text":"Enter"}));
    assert!(steps(&done[2..]).is_err());
    assert!(
        steps(&[
            done[0].clone(),
            json!({"action":"click","ref":1,"did":null})
        ])
        .is_err()
    );
}
