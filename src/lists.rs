//! The filter lists of the built-in blocker: the ones uBlock Origin uses by default, compiled for
//! adblock-rust and refreshed once a day.
use adblock::{
    Engine, FilterSet,
    lists::{FilterFormat, ParseOptions},
    resources::{PermissionMask, Resource},
};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

/// Where each list is in the uBlock Origin package and where its newest version is.
const LISTS: [(&str, &str); 9] = [
    (
        "ublock/filters.min.txt",
        "https://ublockorigin.github.io/uAssetsCDN/filters/filters.min.txt",
    ),
    (
        "ublock/badware.min.txt",
        "https://ublockorigin.github.io/uAssetsCDN/filters/badware.min.txt",
    ),
    (
        "ublock/privacy.min.txt",
        "https://ublockorigin.github.io/uAssetsCDN/filters/privacy.min.txt",
    ),
    (
        "ublock/quick-fixes.min.txt",
        "https://ublockorigin.github.io/uAssetsCDN/filters/quick-fixes.min.txt",
    ),
    (
        "ublock/unbreak.min.txt",
        "https://ublockorigin.github.io/uAssetsCDN/filters/unbreak.min.txt",
    ),
    (
        "thirdparties/easylist/easylist.txt",
        "https://ublockorigin.pages.dev/thirdparties/easylist.txt",
    ),
    (
        "thirdparties/easylist/easyprivacy.txt",
        "https://ublockorigin.pages.dev/thirdparties/easyprivacy.txt",
    ),
    (
        "thirdparties/urlhaus-filter/urlhaus-filter-online.txt",
        "https://curbengh.github.io/malware-filter/urlhaus-filter-vivaldi-online.txt",
    ),
    (
        "thirdparties/pgl.yoyo.org/as/serverlist",
        "https://pgl.yoyo.org/adservers/serverlist.php?hostformat=hosts&showintro=1&mimetype=plaintext",
    ),
];
/// Only uBlock Origin's own lists may use the scriptlets that need trust.
const TRUSTED: PermissionMask = PermissionMask::from_bits(1);
const FULL: &str = "filters-full.bin";
const POPUPS: &str = "filters-popups.bin";
const THREATS: &str = "filters-threats.bin";
/// The same rules for blocking inside Edge.
const EDGE: &str = "filters-edge.json";
const BASIC: &str = "filters-1.77.4.bin";

pub struct Engines {
    /// Requests, and what to hide or run in a page.
    pub main: Engine,
    /// The rules for new windows. They would block ordinary pages in the main engine.
    pub popups: Option<Engine>,
    /// Sorted hashes of dangerous addresses. As ordinary rules they would take half of the memory.
    threats: Vec<u64>,
    /// The file with the rules for Edge. Lists from before 0.2.6 have none.
    pub edge: Option<PathBuf>,
}
pub const HOSTS: &str = include_str!("hosts.txt");

pub fn blocked_host(host: &str) -> bool {
    static RULES: std::sync::LazyLock<HashSet<&str>> =
        std::sync::LazyLock::new(|| HOSTS.split_whitespace().collect());
    let mut suffix = host.trim_end_matches('.');
    loop {
        if RULES.contains(suffix) {
            return true;
        }
        let Some((_, rest)) = suffix.split_once('.') else {
            return false;
        };
        suffix = rest;
    }
}
pub fn decode(base64: &str) -> Vec<u8> {
    let (mut out, mut bits, mut held) = (vec![], 0u32, 0);
    for b in base64.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => break,
        };
        bits = bits << 6 | u32::from(v);
        held += 6;
        if held >= 8 {
            held -= 8;
            out.push((bits >> held) as u8);
        }
    }
    out
}

impl Engines {
    pub fn selectors(&self, seen: &str, exceptions: &HashSet<String>) -> Option<Value> {
        let seen: Value = serde_json::from_str(seen).ok()?;
        let names = |i: usize| {
            seen[i]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
        };
        Some(json!(self.main.hidden_class_id_selectors(
            names(0),
            names(1),
            exceptions
        )))
    }

    /// Keep the exceptions from the same lookup for subsequent selector batches.
    pub fn page_rules(&self, url: &str) -> (Value, HashSet<String>) {
        let found = self.main.url_cosmetic_resources(url);
        let mut css = String::new();
        for selector in &found.hide_selectors {
            if !selector.contains(['{', '}']) {
                css.push_str(selector);
                css.push_str("{display:none!important}");
            }
        }
        let rules = found
            .procedural_actions
            .iter()
            .filter_map(|s| serde_json::from_str(s).ok())
            .collect::<Vec<Value>>();
        // The library writes one call per scriptlet, and the page has the functions.
        let calls = found
            .injected_script
            .split("try {\n")
            .skip(1)
            .filter_map(|s| {
                let (name, rest) = s.split_once("\n} catch")?.0.split_once('(')?;
                let args: Value =
                    serde_json::from_str(&format!("[{}]", rest.strip_suffix(')')?)).ok()?;
                Some(json!([name, args]))
            })
            .collect::<Vec<_>>();
        (
            json!({"css":css,"rules":rules,"calls":calls,"generic":!found.generichide}),
            found.exceptions,
        )
    }
    /// Whether a page is on the list of dangerous addresses, or lies below one that is.
    pub fn threat(&self, url: &str) -> bool {
        let url = url.to_ascii_lowercase();
        let Some((_, rest)) = url.split_once("://") else {
            return false;
        };
        let host = &rest[..rest.find([':', '/', '?', '#']).unwrap_or(rest.len())];
        // A rule for a site also holds for the sites below it.
        let starts = std::iter::once(0).chain(host.match_indices('.').map(|(i, _)| i + 1));
        let ends = |b: u8| !(b.is_ascii_alphanumeric() || b"_-.%".contains(&b) || b >= 128);
        starts.into_iter().any(|start| {
            let mut hash = START;
            let part = &rest.as_bytes()[start..];
            part.iter().enumerate().any(|(i, &b)| {
                hash = mix(hash, b);
                part.get(i + 1).is_none_or(|b| ends(*b))
                    && self.threats.binary_search(&hash).is_ok()
            })
        })
    }
}
/// FNV-1a, one byte at a time, so that every beginning of an address has its hash.
const START: u64 = 0xcbf29ce484222325;
fn mix(hash: u64, byte: u8) -> u64 {
    (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
}
/// The address of a rule that only blocks opening one page, such as "||a.com/b^$document".
fn address(line: &str) -> Option<&str> {
    let address = line.strip_prefix("||")?.strip_suffix("^$document")?;
    (!address.is_empty() && !address.contains(['*', '|', '^', '$'])).then_some(address)
}
pub fn beside_exe() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.to_path_buf())
}
/// Debug builds keep downloaded lists beside the program, away from the user's.
fn updated() -> Option<PathBuf> {
    if cfg!(debug_assertions) {
        return Some(beside_exe()?.join("filter-updates"));
    }
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("SearchIt/filters"))
}
fn read(path: &Path) -> Option<Engine> {
    let mut engine = Engine::default();
    engine.deserialize(&fs::read(path).ok()?).ok()?;
    Some(engine)
}
fn all(dir: &Path) -> Option<Engines> {
    let threats = fs::read(dir.join(THREATS)).ok()?;
    let (threats, rest) = threats.as_chunks();
    if !rest.is_empty() {
        return None;
    }
    // The two engines are the slow part of the first page, so read them side by side.
    let (main, popups) = std::thread::scope(|s| {
        let popups = s.spawn(|| read(&dir.join(POPUPS)));
        (read(&dir.join(FULL)), popups.join().ok().flatten())
    });
    Some(Engines {
        main: main?,
        popups: Some(popups?),
        threats: threats.iter().map(|b| u64::from_le_bytes(*b)).collect(),
        edge: Some(dir.join(EDGE)).filter(|f| f.is_file()),
    })
}
pub fn resources() -> Vec<Resource> {
    beside_exe()
        .and_then(|root| fs::read(root.join("ubo-resources.json")).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}
pub fn load(full: bool) -> Option<Engines> {
    let root = beside_exe()?;
    let assets = root.join("uBlock0.chromium/assets");
    let text = |name: &str| fs::read_to_string(assets.join(name)).ok();
    if !full {
        let main = read(&root.join(BASIC)).or_else(|| {
            let engine =
                Engine::new_with_list_text(format!("{}\n{}", text(LISTS[5].0)?, text(LISTS[6].0)?));
            let _ = fs::write(root.join(BASIC), engine.serialize());
            Some(engine)
        })?;
        return Some(Engines {
            main,
            popups: None,
            threats: vec![],
            edge: None,
        });
    }
    let mut engines = updated()
        .and_then(|dir| all(&dir))
        // Files from before the rules for Edge are compiled again.
        .or_else(|| all(&root).filter(|e| e.edge.is_some()))
        .or_else(|| {
            let lists = LISTS
                .iter()
                .map(|(name, _)| text(name))
                .collect::<Option<Vec<_>>>()?;
            let _ = save(&root, &compile(lists));
            all(&root)
        })?;
    engines.main.use_resources(resources());
    Some(engines)
}
fn compile(lists: Vec<String>) -> [Vec<u8>; 4] {
    let (mut main, mut popups) = (FilterSet::default(), FilterSet::default());
    let (mut threats, mut edge) = (vec![], vec![]);
    for (i, text) in lists.into_iter().enumerate() {
        let mut options = ParseOptions::default();
        if i < 5 {
            options.permissions = TRUSTED;
        }
        if i == 8 {
            options.format = FilterFormat::Hosts;
            let hosts = text.lines().filter_map(|l| l.split('#').next()?.split_whitespace().nth(1));
            edge.push(hosts.map(|h| format!("||{h}^\n")).collect());
            main.add_filter_list(text, options);
            continue;
        }
        let mut text = text;
        if i == 7 {
            let mut others = String::new();
            for line in text.lines() {
                match address(line.trim()) {
                    Some(a) => threats.push(a.to_ascii_lowercase().bytes().fold(START, mix)),
                    None => {
                        others.push_str(line);
                        others.push('\n');
                    }
                }
            }
            text = others;
        }
        let (rules, windows) = translate(&text);
        edge.push(rules.clone());
        main.add_filter_list(rules, options);
        popups.add_filter_list(windows, options);
    }
    threats.sort_unstable();
    let [main, popups] = [main, popups].map(Engine::new_with_filter_set);
    [
        main.serialize(),
        popups.serialize(),
        threats.iter().flat_map(|h| h.to_le_bytes()).collect(),
        crate::edge::rules(&edge, &main, &resources()),
    ]
}
fn save(dir: &Path, [main, popups, threats, edge]: &[Vec<u8>; 4]) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    // Another window may read these files right now.
    for (name, bytes) in [
        (EDGE, edge),
        (FULL, main),
        (POPUPS, popups),
        (THREATS, threats),
    ] {
        let temp = dir.join(format!("{name}.{}", std::process::id()));
        fs::write(&temp, bytes)?;
        fs::rename(temp, dir.join(name))?;
    }
    Ok(())
}
/// Downloads newer lists when the last ones are a day old. Returns whether there are any.
pub fn update() -> Result<bool, String> {
    let dir = updated().ok_or("Missing LOCALAPPDATA")?;
    let fresh = dir.join(EDGE).is_file() && fs::metadata(dir.join(THREATS))
        .and_then(|m| m.modified())
        .is_ok_and(|t| {
            SystemTime::now()
                .duration_since(t)
                .is_ok_and(|age| age < Duration::from_secs(86400))
        });
    if fresh {
        return Ok(false);
    }
    // Tests must not contact the real servers.
    let base = cfg!(debug_assertions).then(|| std::env::var("SEARCHIT_LISTS_URL"));
    if matches!(base, Some(Err(_))) {
        return Ok(false);
    }
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut lists = Vec::new();
    for (name, url) in LISTS {
        let url = match &base {
            Some(Ok(base)) => format!("{base}/{name}"),
            _ => url.to_owned(),
        };
        let bytes = crate::update::curl(&dir, &url, &["--compressed", "--max-time", "120"])?;
        let text = String::from_utf8_lossy(&bytes).into_owned();
        // An error page or a cut file must not switch the blocking off.
        if text.lines().count() < 40 || text.trim_start().starts_with('<') {
            return Err(format!("{name} is not a filter list"));
        }
        lists.push(text);
    }
    save(&dir, &compile(lists)).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Whether a condition such as `env_chromium && !env_mobile` holds here.
fn holds(condition: &str) -> bool {
    let c = condition.trim();
    let mut depth = 0;
    for op in ["||", "&&"] {
        for (i, ch) in c.char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ if depth == 0 && c[i..].starts_with(op) => {
                    let (a, b) = (holds(&c[..i]), holds(&c[i + 2..]));
                    return if op == "||" { a || b } else { a && b };
                }
                _ => {}
            }
        }
    }
    if let Some(rest) = c.strip_prefix('!') {
        return !holds(rest);
    }
    if let Some(inner) = c.strip_prefix('(').and_then(|c| c.strip_suffix(')')) {
        return holds(inner);
    }
    matches!(c, "ext_ublock" | "env_chromium" | "cap_user_stylesheet")
}
const TYPES: &[&str] = &[
    "script",
    "image",
    "stylesheet",
    "css",
    "xmlhttprequest",
    "xhr",
    "subdocument",
    "frame",
    "document",
    "doc",
    "font",
    "media",
    "object",
    "other",
    "ping",
    "websocket",
    "all",
];
/// Rewrites a uBlock Origin list for adblock-rust: page rules, and rules for new windows.
fn translate(text: &str) -> (String, String) {
    let (mut rules, mut windows) = (String::new(), String::new());
    // Whether each open "!#if" applies.
    let mut open: Vec<bool> = vec![];
    for line in text.lines().map(str::trim) {
        if let Some(condition) = line.strip_prefix("!#if ") {
            open.push(holds(condition));
        } else if line.starts_with("!#else") {
            if let Some(last) = open.last_mut() {
                *last = !*last;
            }
        } else if line.starts_with("!#endif") {
            open.pop();
        } else if line.is_empty() || line.starts_with('!') || open.contains(&false) {
            continue;
        } else if ["##", "#@#", "#?#", "#@?#", "#$#"]
            .iter()
            .any(|s| line.contains(s))
        {
            rules.push_str(line);
            rules.push('\n');
        } else {
            let (page, window) = network(line);
            for (out, rule) in [(&mut rules, page), (&mut windows, window)] {
                if let Some(rule) = rule {
                    out.push_str(&rule);
                    out.push('\n');
                }
            }
        }
    }
    (rules, windows)
}
/// The pattern of a rule, and its options.
pub fn parts(line: &str) -> (&str, &str) {
    let split = line.rfind('$').filter(|i| {
        line[i + 1..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '~' || c == '_')
    });
    split.map_or((line, ""), |at| (&line[..at], &line[at + 1..]))
}
fn network(line: &str) -> (Option<String>, Option<String>) {
    let (pattern, options) = parts(line);
    if options.is_empty() {
        return (Some(line.to_owned()), None);
    }
    // The reason is only shown to people. It comes last and may hold commas.
    let options = options.find("reason=").map_or(options, |i| &options[..i]);
    let hosts = |list: &str| {
        list.split('|')
            .map(|h| format!("~{h}"))
            .collect::<Vec<_>>()
            .join("|")
    };
    let mut to = String::new();
    let mut kept: Vec<String> = vec![];
    let mut popup = false;
    for option in options.split(',').filter(|o| !o.is_empty()) {
        if let Some(list) = option.strip_prefix("denyallow=") {
            to = format!("{to}|{}", hosts(list));
        } else if let Some(list) = option.strip_prefix("to=") {
            to = format!("{to}|{list}");
        } else {
            match option {
                "popup" => popup = true,
                "~popup" | "_" => {}
                "strict3p" => kept.push("3p".into()),
                _ => kept.push(option.into()),
            }
        }
    }
    if !to.is_empty() {
        kept.push(format!("to={}", &to[1..]));
    }
    let typed = |o: &String| TYPES.contains(&o.trim_start_matches('~'));
    let all = kept.iter().any(|o| o == "all");
    let rule = |options: Vec<String>| {
        if options.is_empty() {
            pattern.to_owned()
        } else {
            format!("{pattern}${}", options.join(","))
        }
    };
    let window = (popup || all).then(|| {
        let mut options: Vec<_> = kept.iter().filter(|o| !typed(o)).cloned().collect();
        options.push("document".into());
        rule(options)
    });
    let page = (!popup || kept.iter().any(typed)).then(|| rule(kept));
    (page, window)
}

#[test]
fn translates_ublock_rules() {
    let both = |s: &str| {
        let (a, b) = translate(s);
        (a.trim().to_owned(), b.trim().to_owned())
    };
    assert_eq!(
        both("||a.com^$popup,3p"),
        ("".into(), "||a.com^$3p,document".into())
    );
    assert_eq!(
        both("||a.com^$script,popup"),
        ("||a.com^$script".into(), "||a.com^$document".into())
    );
    assert_eq!(
        both("||a.com^$all,reason=Bad, really"),
        ("||a.com^$all".into(), "||a.com^$document".into())
    );
    assert_eq!(
        both("*$script,denyallow=b.c|d.e,domain=f.g").0,
        "*$script,domain=f.g,to=~b.c|~d.e"
    );
    assert_eq!(both("/ad[0-9]+$/").0, "/ad[0-9]+$/");
    assert_eq!(both("!#if env_mobile || (env_firefox && ext_ublock)\na\n!#else\nb\n!#if !env_chromium\nc\n!#endif\n!#endif\nd").0, "b\nd");
}
#[test]
fn blocks_what_ublock_blocks() {
    use adblock::request::Request;
    let text = "||ads.test^$script,redirect=noop.js\n||pop.test^$popup\n*$script,3p,denyallow=cdn.test,domain=site.test\n\
        ||track.test^$removeparam=utm\nsite.test##+js(set-constant, adsOn, false)\nsite.test##.promo:has-text(Ad)\n##.banner\n".to_owned()
        + &"||filler.test^\n".repeat(3);
    let [main, popups, ..] = compile(vec![text]);
    let engine = |bytes: &[u8]| {
        let mut e = Engine::default();
        e.deserialize(bytes).unwrap();
        e
    };
    let (mut main, popups) = (engine(&main), engine(&popups));
    let resource = |name: &str, text: &str| {
        serde_json::from_value::<Resource>(serde_json::json!({"name":name,"kind":{"mime":"application/javascript"},"content":text})).unwrap()
    };
    // "function set(){}" and "0" in base64.
    main.use_resources([
        resource("set-constant.js", "ZnVuY3Rpb24gc2V0KCl7fQ=="),
        resource("noop.js", "MA=="),
    ]);
    let check = |e: &Engine, url: &str, kind: &str| {
        e.check_network_request(&Request::new(url, "https://site.test/", kind, "get").unwrap())
    };
    let ad = check(&main, "https://ads.test/a.js", "script");
    assert!(
        ad.should_block()
            && ad
                .redirect
                .is_some_and(|r| r.starts_with("data:application/javascript"))
    );
    assert!(check(&popups, "https://pop.test/", "document").should_block());
    assert!(!check(&main, "https://pop.test/", "document").should_block());
    assert!(check(&main, "https://other.test/x.js", "script").should_block());
    assert!(!check(&main, "https://cdn.test/x.js", "script").should_block());
    assert!(
        check(&main, "https://track.test/?utm=1&a=2", "document")
            .rewritten_url
            .is_some()
    );
    let page = main.url_cosmetic_resources("https://site.test/");
    assert!(
        page.injected_script.contains(r#"set("adsOn", "false")"#),
        "{}",
        page.injected_script
    );
    assert_eq!(page.procedural_actions.len(), 1);
    assert_eq!(
        main.hidden_class_id_selectors(["banner"], [""], &page.exceptions),
        [".banner"]
    );
}
#[test]
fn finds_dangerous_addresses() {
    use adblock::request::Request;
    let mut lists = vec![String::new(); 7];
    lists[4] = "@@||bad.test/fixed^$document".into();
    lists.push(
        "||bad.test^$document\n||1.2.3.4:81/x/Run.sh^$document\n||files.test/a*b^$document\n"
            .into(),
    );
    let [main, popups, threats, _] = compile(lists);
    let engine = |bytes: &[u8]| {
        let mut e = Engine::default();
        e.deserialize(bytes).unwrap();
        e
    };
    let engines = Engines {
        main: engine(&main),
        popups: Some(engine(&popups)),
        threats: threats
            .as_chunks()
            .0
            .iter()
            .map(|b| u64::from_le_bytes(*b))
            .collect(),
        edge: None,
    };
    assert_eq!(engines.threats.len(), 2);
    let blocked = |url: &str| {
        let request = Request::new(url, url, "document", "get").unwrap();
        let known = engines.threat(url);
        engines
            .main
            .check_network_request_subset(&request, known, false)
            .should_block()
    };
    for bad in [
        "https://bad.test/",
        "https://www.BAD.test:8080/a?b",
        "http://1.2.3.4:81/x/run.sh",
        "http://1.2.3.4:81/x/run.sh?q=1",
        "https://files.test/a1b/",
    ] {
        assert!(blocked(bad), "{bad}");
    }
    for good in [
        "https://notbad.test/",
        "https://bad.test.example/",
        "http://1.2.3.4:81/x/run.sh2",
        "http://1.2.3.4/x/run.sh",
        "https://a.test/bad.test/",
        "https://bad.test/fixed/",
    ] {
        assert!(!blocked(good), "{good}");
    }
}
