// Only compiled for the desktop benchmark. Never touch an existing profile.
use super::*;
pub fn sample(app: &Browser, msg: &Value) {
    let Some(t) = msg["id"].as_u64().and_then(|id| app.tabs.get(&id)) else {
        return;
    };
    let Some(enabled) = t.extension.as_ref().map(|id| !id.is_empty()) else {
        return;
    };
    let Some(start) = msg["start"].as_f64() else {
        return;
    };
    let visit = msg["visit"].clone();
    let p = app.proxy.clone();
    let _=t.view.evaluate_script_with_callback(r#"(()=>{
 const n=performance.getEntriesByType('navigation')[0]
 if(location.hostname!=='www.youtube.com'||location.pathname!=='/'||!n?.loadEventEnd||n.responseStatus!==200||document.readyState!=='complete'||performance.now()-n.loadEventEnd<900)return null
 const fcp=performance.getEntriesByName('first-contentful-paint')[0]
 return {origin:performance.timeOrigin,paint:fcp?.startTime,load:n.loadEventEnd,theme:location.search.includes('themeRefresh'),dark:matchMedia('(prefers-color-scheme: dark)').matches,search:!!document.querySelector('input[name=search_query]'),title:document.title.slice(0,24),bytes:n.transferSize}
 })()"#,move |raw|{
 let Ok(mut v)=serde_json::from_str::<Value>(&raw)else{return};
 let Some(origin)=v["origin"].as_f64()else{return};
 if origin+3.<start{return}
 for key in ["paint","load"]{if let Some(ms)=v[key].as_f64(){v[key]=json!((ms+origin-start).round() as i64);}}
 v["restartMs"]=json!((origin-start).round() as i64);
 v.as_object_mut().unwrap().remove("origin");
 v["ubo"]=json!(enabled);
 v["visit"]=visit.clone();
 let _=p.send_event(Cmd::Bar(json!({"op":"sampled","data":v}).to_string()));
 });
}
