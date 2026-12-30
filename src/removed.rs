//! Site-specific removals are independent of filter lists and their pause switch.
use serde_json::{Value, json};

pub fn script(host: &str, sites: &Value) -> String {
    let host = host.strip_prefix("www.").unwrap_or(host);
    let mut css: String = sites[host]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|s| !s.contains(['{', '}']))
        .map(|s| format!("{s}{{display:none!important}}"))
        .collect();
    if let Some(custom) = sites["$css"][host].as_str() {
        css.push_str(custom);
    }
    format!(
        "(h=>{{if(location.hostname.replace(/^www\\./,'')!==h)return;const k=Symbol.for('searchit.hidden');if(!document[k]){{if(!{css})return;document.adoptedStyleSheets=[...document.adoptedStyleSheets,document[k]=new CSSStyleSheet()]}}document[k].replaceSync({css})}})({})",
        json!(host),
        css = json!(css)
    )
}
