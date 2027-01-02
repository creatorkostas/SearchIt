//! Blocking inside Edge. The filter lists become rules for an extension of SearchIt's own that has
//! no code and no process, so most requests never make the round trip to this program.
//! Documents stay with the built-in engine, which also knows dangerous addresses, blocked pages
//! and tracking parameters. So does everything else until the extension is ready.
use crate::lists::HOSTS;
use adblock::{
    Engine,
    filters::network::{NetworkFilter, NetworkFilterMask as Mask},
    lists::ParseOptions,
    request::Request,
    resources::Resource,
};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, BTreeSet, HashMap, HashSet, hash_map::Entry},
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    time::{Duration, Instant},
};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{KillTimer, SetTimer},
};
use windows_core::{HSTRING, Interface, PWSTR};

/// Follows from KEY, so it is the same in every profile.
pub const ID: &str = "bodageahlilpgkbhcjoohgabpdhimjko";
const KEY: &str = "MIGfMA0GCSqGSIb3DQEBAQUAA4GNADCBiQKBgQCqrrgltma1PWcw1mhMUplrbwuZHP+xUKLYuPuaiEeLTgUdsbRFYIBQUX8o8tFc3sQfxedI7sLpisNIoyoFwxyVZwnESP8S8LhAiBQQPr5ob45WqHRB0PBJcUtePeCS8akWmWz9rij/0i0meNjadGvlNrXM2HcvmGTtp+6K7eGPZwIDAQAB";

// Higher numbers win. Between equal ones Edge prefers allowing, then blocking, then redirecting.
const BLOCK: u32 = 1;
const STAND_IN: u32 = 2;
const ALLOW: u32 = 3;
const MUST_BLOCK: u32 = 4;
const MUST_STAND_IN: u32 = 5;
const MUST_ALLOW: u32 = 6;
const HOST: u32 = 7;
const PAUSED: u32 = 8;

const TYPES: [(Mask, &str); 11] = [
    (Mask::FROM_SCRIPT, "script"),
    (Mask::FROM_IMAGE, "image"),
    (Mask::FROM_STYLESHEET, "stylesheet"),
    (Mask::FROM_XMLHTTPREQUEST, "xmlhttprequest"),
    (Mask::FROM_SUBDOCUMENT, "sub_frame"),
    (Mask::FROM_FONT, "font"),
    (Mask::FROM_MEDIA, "media"),
    (Mask::FROM_OBJECT, "object"),
    (Mask::FROM_PING, "ping"),
    (Mask::FROM_WEBSOCKET, "websocket"),
    (Mask::FROM_OTHER, "other"),
];

/// The files that replace blocked ones, by every name a rule may use. Scriptlets are left out.
fn stand_ins(resources: &[Resource]) -> HashMap<&str, &Resource> {
    let file = |r: &&Resource| r.kind.supports_redirect() && !r.content.starts_with("ZnVuY3Rpb24g");
    resources
        .iter()
        .filter(file)
        .flat_map(|r| {
            let names = r.aliases.iter().chain([&r.name]);
            names.map(move |name| (name.as_str(), r))
        })
        .collect()
}
/// The names after a list option, without and with "~". Names Edge cannot express are left out,
/// like "google.*", which the built-in engine does not match either.
fn domains(options: &str, names: &[&str]) -> Option<(Vec<String>, Vec<String>)> {
    let (mut on, mut off, mut lost) = (vec![], vec![], false);
    for option in options.split(',') {
        let Some((name, list)) = option.split_once('=') else {
            continue;
        };
        if !names.contains(&name) {
            continue;
        }
        for entry in list.split('|') {
            let (out, entry) = match entry.strip_prefix('~') {
                Some(entry) => (&mut off, entry),
                None => (&mut on, entry),
            };
            match url::Host::parse(entry) {
                Ok(host) if !entry.contains(['*', '/']) => out.push(host.to_string()),
                _ => lost |= !std::ptr::eq(out, &off),
            }
        }
    }
    // A rule for sites that are all unknown must not become a rule for every site.
    (!on.is_empty() || !lost).then_some((on, off))
}
/// One rule without its number, and the host it blocks if that is all it looks at.
fn rule(
    line: &str,
    engine: &Engine,
    files: &HashMap<&str, &Resource>,
    excused: &HashMap<String, BTreeSet<String>>,
) -> Option<(Value, Option<String>)> {
    let filter = NetworkFilter::parse(line, false, ParseOptions::default()).ok()?;
    let mask = filter.mask;
    if filter.is_generic_hide() || filter.is_csp() || filter.is_badfilter() {
        return None;
    }
    let allow = mask.contains(Mask::IS_EXCEPTION);
    let (pattern, options) = crate::lists::parts(line);
    let pattern = pattern.strip_prefix("@@").unwrap_or(pattern);
    if !pattern.is_ascii() {
        return None;
    }
    let mut types: Vec<&str> = TYPES
        .iter()
        .filter(|(bit, _)| mask.contains(*bit))
        .map(|(_, name)| *name)
        .collect();
    if filter.is_removeparam() {
        // The built-in engine cleans the addresses of documents.
        types.retain(|t| *t == "xmlhttprequest");
    }
    if types.is_empty() {
        return None;
    }
    let (from, not_from) = domains(options, &["domain", "from"])?;
    let (to, not_to) = domains(options, &["to"])?;

    let mut condition = serde_json::Map::new();
    let mut host = None;
    if mask.contains(Mask::IS_COMPLETE_REGEX) {
        let regex = &pattern[1..pattern.len() - 1];
        // Edge's engine cannot look around or refer back.
        let backward = regex
            .as_bytes()
            .windows(2)
            .any(|w| w[0] == b'\\' && matches!(w[1], b'1'..=b'9'));
        // Nor repeat more than 1,000 times. One bad pattern makes it refuse the whole extension.
        let long = regex.split('{').skip(1).any(|s| {
            let count = s.split('}').next().unwrap_or("").split(',');
            count.filter_map(|n| n.parse::<u32>().ok()).any(|n| n > 1000)
        });
        if backward || long || ["(?=", "(?!", "(?<"].iter().any(|s| regex.contains(s)) {
            return None;
        }
        condition.insert("regexFilter".into(), regex.into());
        if mask.contains(Mask::MATCH_CASE) {
            condition.insert("isUrlFilterCaseSensitive".into(), true.into());
        }
    } else {
        let whole = pattern
            .strip_prefix("||")
            .and_then(|p| p.strip_suffix('^'))
            .filter(|p| p.contains('.') && !p.starts_with('.') && !p.ends_with('.'))
            .filter(|p| p.bytes().all(|b| b.is_ascii_alphanumeric() || b"-.".contains(&b)));
        if let Some(whole) = whole.filter(|_| to.is_empty()) {
            host = Some(whole.to_ascii_lowercase());
        } else {
            let pattern = match pattern.strip_prefix("||") {
                Some(rest) if rest.starts_with('*') => rest,
                _ => pattern,
            };
            let pattern = pattern.trim_start_matches('*').trim_end_matches('*');
            if !pattern.is_empty() {
                condition.insert("urlFilter".into(), pattern.into());
            }
        }
    }
    for (name, list) in [
        ("initiatorDomains", from),
        ("excludedInitiatorDomains", not_from),
        ("requestDomains", to),
        ("excludedRequestDomains", not_to),
    ] {
        if !list.is_empty() {
            condition.insert(name.into(), list.into());
        }
    }
    match (
        mask.contains(Mask::FIRST_PARTY),
        mask.contains(Mask::THIRD_PARTY),
    ) {
        (true, false) => condition.insert("domainType".into(), "firstParty".into()),
        (false, true) => condition.insert("domainType".into(), "thirdParty".into()),
        (false, false) => return None,
        _ => None,
    };
    let methods: Vec<&str> = [
        (Mask::FROM_GET, "get"),
        (Mask::FROM_HEAD, "head"),
        (Mask::FROM_POST, "post"),
    ]
    .iter()
    .filter(|(bit, _)| mask.contains(*bit))
    .map(|(_, name)| *name)
    .collect();
    if !methods.is_empty() {
        condition.insert("requestMethods".into(), methods.into());
    }

    let important = mask.contains(Mask::IS_IMPORTANT);
    let pick = |normal, must| if important { must } else { normal };
    let (action, priority) = if filter.is_removeparam() {
        let name = filter.modifier_option?;
        let transform = json!({"queryTransform":{"removeParams":[name]}});
        (json!({"type":"redirect","redirect":{"transform":transform}}), BLOCK)
    } else if filter.is_redirect() && !allow {
        // An exception from a redirect also lets the file through, as in the built-in engine.
        let name = filter.modifier_option?.split(':').next()?;
        let also_blocks = filter.also_block_redirect();
        if !also_blocks {
            // Edge cannot make one rule depend on another, and replacing a file that nothing
            // blocks would break pages.
            let (url, from, ty) = sample(pattern, &types, &condition)?;
            let blocked = |from: &str| {
                Request::new(&url, from, ty, "get")
                    .is_ok_and(|r| engine.check_network_request(&r).should_block())
            };
            if !blocked(&from) {
                return None;
            }
            let sites = anchor(pattern).and_then(|host| excused.get(host));
            let free = sites.into_iter().flatten();
            let free: Vec<&String> = free
                .filter(|site| !blocked(&format!("https://{site}/")))
                .collect();
            if !free.is_empty() {
                let list = condition.entry("excludedInitiatorDomains");
                let list = list.or_insert_with(|| json!([])).as_array_mut()?;
                list.extend(free.into_iter().map(|s| json!(s)));
            }
        }
        match files.get(name) {
            Some(file) => (
                json!({"type":"redirect","redirect":{"extensionPath":format!("/r/{}", file.name)}}),
                pick(STAND_IN, MUST_STAND_IN),
            ),
            None if also_blocks => (json!({"type":"block"}), pick(BLOCK, MUST_BLOCK)),
            None => return None,
        }
    } else if allow {
        (json!({"type":"allow"}), pick(ALLOW, MUST_ALLOW))
    } else {
        (json!({"type":"block"}), pick(BLOCK, MUST_BLOCK))
    };
    // Without a list, a rule covers everything but the page itself.
    if types.len() < TYPES.len() {
        condition.insert("resourceTypes".into(), types.into());
    }
    Some((
        json!({"action":action,"condition":condition,"priority":priority}),
        host,
    ))
}
/// The host a pattern starts with.
fn anchor(pattern: &str) -> Option<&str> {
    let rest = pattern.strip_prefix("||")?;
    rest.split(['/', '^', '*', ':']).next()
}
/// The address, page and type of a request a rule is for.
fn sample(
    pattern: &str,
    types: &[&str],
    condition: &serde_json::Map<String, Value>,
) -> Option<(String, String, &'static str)> {
    let first = |name: &str| condition.get(name).and_then(|l| l[0].as_str());
    let path = pattern
        .trim_start_matches('|')
        .trim_end_matches('|')
        .replace('^', "/")
        .replace('*', "x");
    let url = if path.contains("://") {
        path
    } else if pattern.starts_with("||") {
        format!("https://{path}")
    } else {
        let host = first("requestDomains")?;
        format!("https://{host}/{}", path.trim_start_matches('/'))
    };
    let from = match first("initiatorDomains") {
        Some(host) => format!("https://{host}/"),
        None if condition.get("domainType").is_some_and(|t| t == "firstParty") => url.clone(),
        None => "https://searchit.invalid/".into(),
    };
    let ty = TYPES.iter().find(|(_, name)| types.contains(name))?.1;
    let ty = if ty == "sub_frame" { "subdocument" } else { ty };
    Some((url, from, ty))
}

/// Turns translated lists into the rule file of the extension.
pub fn rules(lists: &[String], engine: &Engine, resources: &[Resource]) -> Vec<u8> {
    let files = stand_ins(resources);
    let id = |line: &str| {
        NetworkFilter::parse(line, false, ParseOptions::default())
            .ok()
            .map(|f| (f.is_badfilter(), f.get_id()))
    };
    let lines = || {
        lists.iter().flat_map(|l| l.lines()).filter(|l| {
            !l.starts_with(['!', '[']) && !["##", "#@#", "#?#", "#@?#", "#$#"].iter().any(|s| l.contains(s))
        })
    };
    let cancelled: HashSet<_> = lines()
        .filter(|l| l.contains("badfilter"))
        .filter_map(id)
        .filter(|(bad, _)| *bad)
        .map(|(_, id)| id)
        .collect();
    // The sites each host is not blocked on.
    let mut excused: HashMap<String, BTreeSet<String>> = HashMap::new();
    for line in lines().filter(|l| l.contains('~')) {
        let (pattern, options) = crate::lists::parts(line);
        if let Some(host) = anchor(pattern)
            && let Some((_, sites)) = domains(options, &["domain", "from"])
            && !sites.is_empty()
        {
            excused.entry(host.into()).or_default().extend(sites);
        }
    }
    let mut out: Vec<Value> = vec![];
    // Most rules only name a host. Edge looks up a long list of hosts as fast as a single one.
    let mut hosts: BTreeMap<String, (Value, BTreeSet<String>)> = BTreeMap::new();
    let mut seen = HashSet::new();
    let mut add = |(rule, host): (Value, Option<String>)| match host {
        Some(host) => {
            let (_, list) = hosts
                .entry(rule.to_string())
                .or_insert_with(|| (rule, BTreeSet::new()));
            list.insert(host);
        }
        None => {
            if seen.insert(rule.to_string()) {
                out.push(rule);
            }
        }
    };
    for line in lines() {
        if !cancelled.is_empty() && id(line).is_some_and(|(_, id)| cancelled.contains(&id)) {
            continue;
        }
        if let Some(found) = rule(line, engine, &files, &excused) {
            add(found);
        }
    }
    for host in HOSTS.split_whitespace() {
        add((
            json!({"action":{"type":"block"},"condition":{},"priority":HOST}),
            Some(host.into()),
        ));
    }
    for (_, (mut rule, list)) in hosts {
        rule["condition"]["requestDomains"] = json!(list);
        out.push(rule);
    }
    let mut out = compact(out);
    for (i, rule) in out.iter_mut().enumerate() {
        rule["id"] = json!(i + 1);
        // The default, which most rules have.
        if rule["priority"] == BLOCK {
            rule.as_object_mut().unwrap().remove("priority");
        }
    }
    json!(out).to_string().into_bytes()
}

/// Says the same with less work for Edge. It finds rules by five letters in a row of their pattern,
/// and has to try every rule without them on every request.
fn compact(rules: Vec<Value>) -> Vec<Value> {
    // Rules for whole hosts, which make weaker ones for the same hosts pointless.
    let whole = |rule: &Value| {
        let condition = rule["condition"].as_object();
        condition.is_some_and(|c| {
            c.contains_key("requestDomains") && c.keys().all(|k| k == "requestDomains" || k == "domainType")
        })
    };
    let broad: Vec<(Value, HashSet<String>)> = rules
        .iter()
        .filter(|r| whole(r))
        .map(|r| {
            let hosts = r["condition"]["requestDomains"].as_array().into_iter().flatten();
            let hosts = hosts.filter_map(|h| h.as_str().map(str::to_owned)).collect();
            let mut rule = r.clone();
            rule["condition"]["requestDomains"].take();
            (rule, hosts)
        })
        .collect();
    let covered = |rule: &Value, host: &str| {
        broad.iter().any(|(other, hosts)| {
            let (ours, theirs) = (&rule["condition"]["domainType"], &other["condition"]["domainType"]);
            let (low, high) = (rule["priority"].as_u64(), other["priority"].as_u64());
            let equal = low == high && rule["action"] == other["action"];
            if !(theirs.is_null() || ours == theirs) || !(high > low || equal) {
                return false;
            }
            // A host in this very list is only covered by its parents.
            let own = equal && ours == theirs && whole(rule);
            let parents = host.match_indices('.').map(|(i, _)| &host[i + 1..]);
            parents.chain((!own).then_some(host)).any(|h| hosts.contains(h))
        })
    };
    let simple = |h: &str| h.bytes().all(|b| b.is_ascii_alphanumeric() || b"-.".contains(&b));
    let mut out: Vec<(Value, Option<BTreeSet<String>>)> = vec![];
    let mut places = HashMap::new();
    for mut rule in rules {
        let pattern = rule["condition"]["urlFilter"].as_str().unwrap_or("");
        // Only with one of these after it is the host complete.
        let host = pattern.strip_prefix("||").and_then(|p| p.split_once(['/', '^', ':']));
        if host.is_some_and(|(h, _)| simple(h) && covered(&rule, &h.to_ascii_lowercase())) {
            continue;
        }
        let mut split = vec![];
        if let Some(Value::Array(mut hosts)) = rule["condition"].get("requestDomains").cloned() {
            hosts.retain(|h| !h.as_str().is_some_and(|h| covered(&rule, h)));
            if hosts.is_empty() {
                continue;
            }
            let condition = rule["condition"].as_object_mut().unwrap();
            let other = ["urlFilter", "regexFilter", "excludedRequestDomains"];
            let names: Vec<&str> = hosts.iter().filter_map(Value::as_str).collect();
            if names.len() < 5
                && names.iter().all(|h| h.len() >= 5 && simple(h))
                && !other.iter().any(|k| condition.contains_key(*k))
            {
                condition.remove("requestDomains");
                for name in names {
                    let mut one = rule.clone();
                    one["condition"]["urlFilter"] = format!("||{name}^").into();
                    split.push(one);
                }
            } else {
                condition.insert("requestDomains".into(), hosts.into());
            }
        }
        if split.is_empty() {
            split.push(rule);
        }
        // Rules that differ only in the sites they are for become one.
        for mut rule in split {
            let condition = rule["condition"].as_object_mut().unwrap();
            let sites = condition.remove("initiatorDomains").map(|list| {
                let list = list.as_array().into_iter().flatten();
                list.filter_map(|s| s.as_str().map(str::to_owned)).collect::<BTreeSet<_>>()
            });
            // A site may be named to undo the exclusion of its parent, which "every site" does not.
            let apart = sites.is_none() && condition.contains_key("excludedInitiatorDomains");
            match places.entry((rule.to_string(), apart)) {
                Entry::Vacant(place) => {
                    place.insert(out.len());
                    out.push((rule, sites));
                }
                Entry::Occupied(place) => {
                    let (_, all) = &mut out[*place.get()];
                    match (all.as_mut(), sites) {
                        (Some(all), Some(sites)) => all.extend(sites),
                        _ => *all = None,
                    }
                }
            }
        }
    }
    let finish = |(mut rule, sites): (Value, Option<BTreeSet<String>>)| {
        if let Some(sites) = sites {
            rule["condition"]["initiatorDomains"] = json!(sites);
        }
        rule
    };
    out.into_iter().map(finish).collect()
}

/// Nothing is blocked on these sites. The list holds hosts, for which "www." makes no difference.
fn paused_rules(sites: &BTreeSet<String>) -> Value {
    let mut out = vec![];
    for site in sites {
        for start in ["https://", "https://www.", "http://", "http://www."] {
            out.push(json!({
                "id":out.len() + 1,
                "priority":PAUSED,
                "action":{"type":"allowAllRequests"},
                "condition":{"urlFilter":format!("|{start}{site}^"),"resourceTypes":["main_frame"]},
            }));
        }
    }
    json!(out)
}
fn write(
    dir: &Path,
    rules: &Path,
    paused: &BTreeSet<String>,
    patterns: bool,
) -> std::io::Result<()> {
    let files = dir.join("r");
    std::fs::create_dir_all(&files)?;
    if patterns {
        std::fs::copy(rules, dir.join("rules.json"))?;
    } else {
        let mut all: Vec<Value> = serde_json::from_slice(&std::fs::read(rules)?)?;
        all.retain(|r| r["condition"]["regexFilter"].is_null());
        std::fs::write(dir.join("rules.json"), json!(all).to_string())?;
    }
    std::fs::write(dir.join("paused.json"), paused_rules(paused).to_string())?;
    let resources = crate::lists::resources();
    for file in stand_ins(&resources).values() {
        // The names come from the package, so this only guards against a broken one.
        if !file.name.contains(['/', '\\', ':']) {
            std::fs::write(files.join(&file.name), crate::lists::decode(&file.content))?;
        }
    }
    let manifest = json!({
        "manifest_version":3,
        "name":"SearchIt ad blocking",
        "version":env!("CARGO_PKG_VERSION"),
        "key":KEY,
        "permissions":["declarativeNetRequest"],
        "host_permissions":["<all_urls>"],
        "declarative_net_request":{"rule_resources":[
            {"id":"lists","enabled":true,"path":"rules.json"},
            {"id":"paused","enabled":true,"path":"paused.json"},
        ]},
        "web_accessible_resources":[{"resources":["r/*"],"matches":["<all_urls>"],"use_dynamic_url":true}],
    });
    std::fs::write(dir.join("manifest.json"), manifest.to_string())
}

/// A page whose requests Edge can filter.
pub struct Page {
    core: ICoreWebView2,
    /// The profile folder. The extension belongs to it.
    data: PathBuf,
    /// Whether every request still comes to this process.
    wide: Cell<bool>,
    loading: Cell<bool>,
    /// The address being opened, unless a form sent data to it.
    going: RefCell<String>,
}
impl Page {
    /// `opens` says that an address will follow at once.
    pub fn new(core: ICoreWebView2, data: &Path, opens: bool) -> windows_core::Result<Rc<Self>> {
        let page = Rc::new(Self {
            core: core.clone(),
            data: data.to_owned(),
            wide: Cell::new(true),
            loading: Cell::new(opens),
            going: RefCell::default(),
        });
        let (start, end) = (Rc::downgrade(&page), Rc::downgrade(&page));
        let saved = Rc::downgrade(&page);
        let mut token = 0;
        unsafe {
            core.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                    if let (Some(page), Some(args)) = (start.upgrade(), args) {
                        let (mut raw, mut form) = (PWSTR::null(), Default::default());
                        args.Uri(&mut raw)?;
                        let url = take_pwstr(raw);
                        args.RequestHeaders()?
                            .Contains(&HSTRING::from("Content-Type"), &mut form)?;
                        page.going
                            .replace(if form.as_bool() { String::new() } else { url });
                        page.loading.set(true);
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            core.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
                &DownloadStartingEventHandler::create(Box::new(move |_, _| {
                    if let Some(page) = saved.upgrade() {
                        page.going.take();
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            core.add_NavigationCompleted(
                &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                    if let (Some(page), Some(args)) = (end.upgrade(), args) {
                        let mut status = Default::default();
                        args.WebErrorStatus(&mut status)?;
                        page.arrived(status == COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED)?;
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        }
        PAGES.with_borrow_mut(|pages| {
            pages.retain(|p| p.strong_count() > 0);
            pages.push(Rc::downgrade(&page));
        });
        Ok(page)
    }
    fn arrived(&self, aborted: bool) -> windows_core::Result<()> {
        self.loading.set(false);
        let opened = !aborted || self.going.borrow().is_empty();
        // Changing the extension aborts pages that are just opening, so open them again.
        let changed = with(&self.data, |p| {
            p.changed.is_some_and(|at| at.elapsed() < Duration::from_secs(2))
        });
        if !opened && changed {
            // A download looks the same and is only announced a moment later, which empties
            // `going`. It must not be asked for twice.
            unsafe { SetTimer(None, 0, 400, Some(open_again)) };
            return Ok(());
        }
        self.going.take();
        self.rest();
        Ok(())
    }
    /// Makes a change that waited for the pages to open.
    fn rest(&self) {
        let idle = !pages(&self.data).iter().any(|p| p.loading.get());
        if idle && with(&self.data, |p| p.due) {
            sync(&self.data, false, None);
        }
    }
    fn ask(&self, wide: bool) -> windows_core::Result<()> {
        if self.wide.get() == wide {
            return Ok(());
        }
        let (all, documents) = (
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT,
        );
        let (on, off) = if wide { (all, documents) } else { (documents, all) };
        // The new filter comes first, so no request slips through between the two.
        filter(&self.core, WEB, on)?;
        self.wide.set(wide);
        unsafe {
            match self.core.cast::<ICoreWebView2_22>() {
                Ok(core) => core.RemoveWebResourceRequestedFilterWithRequestSourceKinds(
                    &HSTRING::from(WEB),
                    off,
                    COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
                ),
                Err(_) => self
                    .core
                    .RemoveWebResourceRequestedFilter(&HSTRING::from(WEB), off),
            }
        }
    }
}
unsafe extern "system" fn open_again(_: HWND, _: u32, timer: usize, _: u32) {
    let _ = unsafe { KillTimer(None, timer) };
    for page in open().iter().filter(|p| !p.loading.get()) {
        let url = page.going.take();
        if url.is_empty() {
            page.rest();
        } else {
            let _ = unsafe { page.core.Navigate(&HSTRING::from(url)) };
        }
    }
}
impl Drop for Page {
    /// Another page takes over what this one was waiting for, or its tab would never open.
    fn drop(&mut self) {
        let lost = with(&self.data, |p| {
            let lost = p.busy.as_ref().is_some_and(|b| b.strong_count() == 0);
            lost.then(|| p.busy = None).is_some()
        });
        if lost {
            sync(&self.data, true, None);
        }
    }
}
/// The addresses of ordinary requests.
pub const WEB: &str = "http*";
pub fn filter(
    core: &ICoreWebView2,
    pattern: &str,
    context: COREWEBVIEW2_WEB_RESOURCE_CONTEXT,
) -> windows_core::Result<()> {
    let pattern = HSTRING::from(pattern);
    unsafe {
        // Also covers requests from workers, where the runtime can.
        match core.cast::<ICoreWebView2_22>() {
            Ok(core) => core.AddWebResourceRequestedFilterWithRequestSourceKinds(
                &pattern,
                context,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            ),
            Err(_) => core.AddWebResourceRequestedFilter(&pattern, context),
        }
    }
}

type Done = Box<dyn FnOnce()>;
/// What a profile should have: the rule file and the sites without blocking, or no extension.
pub type Wanted = Option<(PathBuf, BTreeSet<String>)>;
#[derive(Default)]
struct Profile {
    /// The page whose profile is being looked at or changed. Closing it loses the answer.
    busy: Option<Weak<Page>>,
    /// Asked again in the meantime, and whether that may interrupt pages.
    again: Option<bool>,
    /// A change waits until no page is loading.
    due: bool,
    /// The stamp of what the extension was last told to do, and whether it does.
    now: Option<(String, bool)>,
    changed: Option<Instant>,
    waiting: Vec<Done>,
}
thread_local! {
    static PAGES: RefCell<Vec<Weak<Page>>> = RefCell::default();
    static PROFILES: RefCell<HashMap<PathBuf, Profile>> = RefCell::default();
}
fn with<T>(data: &Path, f: impl FnOnce(&mut Profile) -> T) -> T {
    PROFILES.with_borrow_mut(|profiles| f(profiles.entry(data.to_owned()).or_default()))
}
fn open() -> Vec<Rc<Page>> {
    PAGES.with_borrow(|pages| pages.iter().filter_map(Weak::upgrade).collect())
}
fn pages(data: &Path) -> Vec<Rc<Page>> {
    open().into_iter().filter(|p| p.data == data).collect()
}
/// Every profile with an open page.
pub fn profiles() -> BTreeSet<PathBuf> {
    open().iter().map(|p| p.data.clone()).collect()
}
fn stamp(wanted: &Wanted) -> String {
    let Some((rules, paused)) = wanted else {
        return String::new();
    };
    let about = std::fs::metadata(rules).ok();
    let time = about.as_ref().and_then(|m| m.modified().ok());
    format!(
        "{} {} {:?} {:?} {paused:?}",
        env!("CARGO_PKG_VERSION"),
        rules.display(),
        about.map(|m| m.len()),
        time,
    )
}
/// Brings the extension of a profile up to date and hands its requests over once it is ready.
/// A change aborts pages that are just opening. Without `now` it waits for them, and they start
/// with the built-in engine. `done` runs when a page may open.
pub fn sync(data: &Path, now: bool, done: Option<Done>) {
    let wanted = crate::block::edge_rules();
    let stamp = stamp(&wanted);
    let page = pages(data).into_iter().next();
    let known = with(data, |profile| {
        profile.waiting.extend(done);
        if profile.busy.is_some() {
            profile.again = Some(now || profile.again == Some(true));
            return None;
        }
        profile.due = false;
        let known = profile.now.as_ref().is_some_and(|(s, _)| *s == stamp);
        if !known {
            profile.busy = page.as_ref().map(Rc::downgrade);
        }
        Some(known)
    });
    match (known, page) {
        (None, _) => {}
        (Some(false), Some(page)) => {
            if install(&page, wanted, stamp.clone(), now).is_err() {
                settle(data, stamp, false);
            }
        }
        _ => hand_over(data),
    }
}
fn settle(data: &Path, stamp: String, ok: bool) {
    let again = with(data, |profile| {
        profile.busy = None;
        profile.now = Some((stamp, ok));
        profile.again.take()
    });
    match again {
        Some(now) => sync(data, now, None),
        None => hand_over(data),
    }
}
fn hand_over(data: &Path) {
    let (ok, waiting) = with(data, |profile| {
        let ok = profile.now.as_ref().is_some_and(|(s, ok)| *ok && !s.is_empty());
        (ok, std::mem::take(&mut profile.waiting))
    });
    if ok {
        for page in pages(data) {
            let _ = page.ask(false);
        }
    }
    for done in waiting {
        done();
    }
}
/// Whether the profile may change now. If not, its pages open and the change follows.
fn clear(data: &Path, now: bool) -> bool {
    let free = now || !pages(data).iter().any(|p| p.loading.get());
    if free {
        for page in pages(data) {
            let _ = page.ask(true);
        }
        with(data, |p| p.changed = Some(Instant::now()));
    } else {
        let waiting = with(data, |profile| {
            profile.busy = None;
            profile.again = None;
            profile.due = true;
            profile.now = None;
            std::mem::take(&mut profile.waiting)
        });
        for done in waiting {
            done();
        }
    }
    free
}
fn install(page: &Page, wanted: Wanted, stamp: String, now: bool) -> windows_core::Result<()> {
    let data = page.data.clone();
    let dir = data.join("blocker");
    let marker = data.join("blocker.txt");
    unsafe {
        let profile = page
            .core
            .cast::<ICoreWebView2_13>()?
            .Profile()?
            .cast::<ICoreWebView2Profile7>()?;
        let installer = profile.clone();
        profile.GetBrowserExtensions(&ProfileGetBrowserExtensionsCompletedHandler::create(
            Box::new(move |_, list| {
                let mut found = None;
                if let Some(list) = list {
                    let mut count = 0;
                    list.Count(&mut count)?;
                    for i in 0..count {
                        let ext = list.GetValueAtIndex(i)?;
                        if let Some((id, on)) = crate::native::extension_id(&ext)
                            && id == ID
                        {
                            found = Some((ext, on));
                        }
                    }
                }
                let same = || std::fs::read_to_string(&marker).is_ok_and(|s| s == stamp);
                let change = match (&wanted, &found) {
                    (None, Some((_, true))) => Some(false),
                    (Some(_), Some((_, false))) if same() => Some(true),
                    (Some(_), Some((_, true))) if same() => None,
                    (None, _) => None,
                    (Some(_), _) => Some(true),
                };
                let Some(on) = change else {
                    settle(&data, stamp, true);
                    return Ok(());
                };
                // Switching it off cannot wait, or the page would open with blocking.
                if !clear(&data, now || !on) {
                    return Ok(());
                }
                let keeps = same();
                let (Some((rules, paused)), false) = (wanted, keeps) else {
                    let Some((ext, _)) = found else {
                        return Ok(());
                    };
                    return ext.Enable(
                        on,
                        &BrowserExtensionEnableCompletedHandler::create(Box::new(move |result| {
                            settle(&data, stamp, result.is_ok());
                            Ok(())
                        })),
                    );
                };
                let _ = std::fs::remove_file(&marker);
                let ready = move |ok: bool| {
                    if ok {
                        // Without the marker, the next launch only installs it again.
                        let _ = std::fs::write(marker, &stamp);
                    }
                    settle(&data, stamp, ok);
                };
                if write(&dir, &rules, &paused, true).is_err() {
                    ready(false);
                    return Ok(());
                }
                let (again, folder) = (installer.clone(), dir.clone());
                add(&installer, &dir, move |ok| {
                    // A pattern Edge does not understand, in a newer list.
                    if ok || write(&folder, &rules, &paused, false).is_err() {
                        ready(ok);
                        return Ok(());
                    }
                    add(&again, &folder, move |ok| {
                        ready(ok);
                        Ok(())
                    })
                })
            }),
        ))
    }
}
fn add(
    profile: &ICoreWebView2Profile7,
    dir: &Path,
    done: impl FnOnce(bool) -> windows_core::Result<()> + 'static,
) -> windows_core::Result<()> {
    let done = move |_, ext: Option<ICoreWebView2BrowserExtension>| {
        let about = ext.as_ref().and_then(crate::native::extension_id);
        done(about.is_some_and(|(id, on)| on && id == ID))
    };
    unsafe {
        profile.AddBrowserExtension(
            &HSTRING::from(dir),
            &ProfileAddBrowserExtensionCompletedHandler::create(Box::new(done)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_lists_into_edge_rules() {
        let list = "||ads.test^\n||more.test^\n||third.test^$3p\n||cut.test^\n||cut.test^$badfilter\n\
            @@||ads.test/ok.js$script\n/lib.js$script,redirect=noopjs,domain=a.test|~b.a.test\n\
            ||ads.test/x.js$script,redirect-rule=noop.js\n||free.test/x.js$script,redirect-rule=noop.js\n||part.test/x.js$script,redirect-rule=noop.js\n||part.test/x.js$script,domain=~ok.test\n\
            *$xhr,removeparam=utm\n||page.test^$document\n||shop.*^$domain=google.*\n/ad(?!d)/\n/ad{2,1300}/\n/ad[0-9]+/$image\n\
            *$script,domain=f.test,to=~c.test\nsite.test##.ad\n@@||page.test^$ghide\n";
        let engine = Engine::new_with_list_text("||ads.test^\n||part.test/x.js$script,domain=~ok.test");
        let noop = serde_json::from_value(json!({"name":"noop.js","aliases":["noopjs"],"kind":{"mime":"application/javascript"},"content":"MA=="})).unwrap();
        let rules: Vec<Value> =
            serde_json::from_slice(&rules(&[list.into()], &engine, &[noop])).unwrap();
        let has = |action: &str, priority: u32, condition: Value| {
            let hit = |r: &&Value| {
                r["action"]["type"] == action
                    && r["priority"].as_u64().unwrap_or(1) == u64::from(priority)
                    && r["condition"] == condition
            };
            assert!(rules.iter().any(|r| hit(&r)), "{condition} in {rules:#?}");
        };
        has("block", 1, json!({"urlFilter":"||ads.test^"}));
        has("block", 1, json!({"urlFilter":"||more.test^"}));
        has("block", 1, json!({"urlFilter":"||third.test^","domainType":"thirdParty"}));
        has("allow", 3, json!({"urlFilter":"||ads.test/ok.js","resourceTypes":["script"]}));
        has("redirect", 2, json!({"urlFilter":"/lib.js","resourceTypes":["script"],"initiatorDomains":["a.test"],"excludedInitiatorDomains":["b.a.test"]}));
        has("redirect", 2, json!({"urlFilter":"||ads.test/x.js","resourceTypes":["script"]}));
        has("redirect", 2, json!({"urlFilter":"||part.test/x.js","resourceTypes":["script"],"excludedInitiatorDomains":["ok.test"]}));
        has("block", 1, json!({"urlFilter":"||part.test/x.js","resourceTypes":["script"],"excludedInitiatorDomains":["ok.test"]}));
        has("redirect", 1, json!({"resourceTypes":["xmlhttprequest"]}));
        has("block", 1, json!({"regexFilter":"ad[0-9]+","resourceTypes":["image"]}));
        has("block", 1, json!({"initiatorDomains":["f.test"],"excludedRequestDomains":["c.test"],"resourceTypes":["script"]}));
        // Those and the built-in hosts, and nothing for what Edge cannot do.
        assert_eq!(rules.len(), 12, "{rules:#?}");
    }

    #[test]
    fn compacts_rules_without_changing_them() {
        let rule = |action: &str, priority: u32, condition: Value| json!({"action":{"type":action},"priority":priority,"condition":condition});
        let hosts = ["a.test", "b.test", "c.test", "d.test", "e.test"];
        let list = rule("block", 1, json!({"requestDomains":hosts}));
        let kept = [
            // Not the end of the host, a stronger rule, and hosts too short to be found by.
            rule("block", 1, json!({"urlFilter":"||a.test"})),
            rule("allow", 3, json!({"urlFilter":"||a.test/x"})),
            rule("allow", 3, json!({"requestDomains":["t.co"]})),
            // Undoing the exclusion of a parent.
            rule("block", 1, json!({"urlFilter":"/ad/","excludedInitiatorDomains":["s.test"]})),
            rule("block", 1, json!({"urlFilter":"/ad/","excludedInitiatorDomains":["s.test"],"initiatorDomains":["x.s.test"]})),
            rule("block", 1, json!({"requestDomains":["x.f.test"],"excludedRequestDomains":["f.test"]})),
        ];
        let mut all = vec![
            rule("block", 1, json!({"requestDomains":["a.test","b.test","c.test","d.test","e.test","x.a.test"]})),
            rule("block", 1, json!({"urlFilter":"||x.A.test/y","resourceTypes":["script"]})),
            rule("block", 1, json!({"requestDomains":["b.test"],"domainType":"thirdParty"})),
        ];
        all.extend(kept.clone());
        for site in ["p.test", "q.test"] {
            all.push(rule("allow", 3, json!({"requestDomains":["a.test"],"initiatorDomains":[site]})));
        }
        let mut wanted = vec![list];
        wanted.extend(kept);
        wanted.push(rule("allow", 3, json!({"urlFilter":"||a.test^","initiatorDomains":["p.test","q.test"]})));
        assert_eq!(compact(all), wanted);
    }
}
