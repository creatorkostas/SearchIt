//! In-memory counts only. Never retain request paths, queries, or page contents.
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::BTreeMap;

#[derive(Default)]
struct Counts {
    total: u64,
    sites: BTreeMap<String, u64>,
    hosts: BTreeMap<String, u64>,
    kinds: BTreeMap<String, u64>,
}
thread_local! {
    static COUNTS: RefCell<Counts> = RefCell::default();
}

fn increment(map: &mut BTreeMap<String, u64>, key: &str) {
    if let Some(count) = map.get_mut(key) {
        *count += 1;
    } else {
        let key = if map.len() >= 256 { "(other)" } else { key };
        *map.entry(key.to_owned()).or_default() += 1;
    }
}

pub fn record(page: &str, target: &str, kind: &str) {
    let host = |url: &str| url::Url::parse(url).ok().and_then(|u| u.host_str().map(str::to_owned));
    let site = host(page).unwrap_or_default();
    let dest = host(target).unwrap_or_default();
    COUNTS.with_borrow_mut(|stats| {
        stats.total += 1;
        increment(&mut stats.sites, if site.is_empty() { "(unknown)" } else { site.strip_prefix("www.").unwrap_or(&site) });
        increment(&mut stats.hosts, if dest.is_empty() { "(unknown)" } else { &dest });
        increment(&mut stats.kinds, kind);
    });
}

pub fn report(reset: bool) -> Value {
    COUNTS.with_borrow_mut(|stats| {
        if reset { *stats = Counts::default(); }
        json!({"total":stats.total,"sites":stats.sites,"hosts":stats.hosts,"kinds":stats.kinds})
    })
}

#[test]
fn private_counters_are_bounded_and_resettable() {
    report(true);
    for n in 0..300 {
        record("https://www.example.org/private", &format!("https://{n}.test/?secret"), "script");
    }
    let counts = report(false);
    assert_eq!(counts["sites"]["example.org"], 300);
    assert!(counts["hosts"].as_object().unwrap().len() <= 257);
    assert!(!counts.to_string().contains("secret"));
    assert_eq!(report(true)["total"], 0);
}
