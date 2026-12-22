// Fetch a linked page while the pointer rests on it, so the click can reuse it.
// WebView2 prefetches bypass our request filter, so stay on the current origin.
// Prefetch runs no page scripts. Skip links that may change something on GET.
addEventListener('DOMContentLoaded',()=>{
  const words=['logout','log-out','log_out','logoff','signout','sign-out','sign_out','signoff','delete','remove','unsubscribe','cart','checkout','action=','confirm','token=','redirect','url=','%3a%2f']
  const skip=['[download]','[onclick]','[ping]','[role=button]','[data-method]',...words.map(w=>`[href*="${w}" i]`)].join()
  const rules=document.createElement('script')
  rules.type='speculationrules'
  rules.textContent=JSON.stringify({prefetch:[{where:{and:[{href_matches:'/*',relative_to:'document'},{not:{selector_matches:skip}}]},eagerness:'moderate'}]})
  document.head?.append(rules)
},{once:true})
