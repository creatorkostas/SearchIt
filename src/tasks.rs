//! Jobs an agent has done once and saved, to run again without one.
use crate::mcp::{Link, step};
use serde_json::{Value, json};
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
        if !(crate::mcp::acts(action) || matches!(action, "open" | "wait")) {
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
pub fn save(name: &str, history: &[Value]) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 60 {
        return Err("Use a name of 1 to 60 characters".into());
    }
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
pub fn run(link: &Link, name: &str, progress: impl Fn(usize, usize)) -> Result<String, String> {
    let task = load().into_iter().find(|t| t["name"] == name);
    let task = task.ok_or_else(|| format!("No task named \"{name}\""))?;
    let steps = task["steps"].as_array().ok_or("Damaged task")?;
    let mut last = String::new();
    for (i, a) in steps.iter().enumerate() {
        progress(i + 1, steps.len());
        let what = format!(
            "Step {} ({} {})",
            i + 1,
            a["action"].as_str().unwrap_or(""),
            a["name"].as_str().or(a["url"].as_str()).unwrap_or("")
        );
        if a["secret"] == true {
            return Err(format!(
                "{what} needs a password or card number, which tasks do not keep. Do that part yourself first"
            ));
        }
        // Controls can appear later than they did while recording.
        let start = Instant::now();
        last = loop {
            match step(link, a.clone(), &mut vec![]) {
                Err(e)
                    if e.starts_with("No control named")
                        && start.elapsed() < Duration::from_secs(8) =>
                {
                    std::thread::sleep(Duration::from_millis(300));
                }
                r => break r.map_err(|e| format!("{what}: {e}"))?,
            }
        };
    }
    Ok(format!("Done, {} steps\n{last}", steps.len()))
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
