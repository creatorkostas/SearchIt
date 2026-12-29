// Only data travels through the page's console. Rust chooses the rules using
// the WebView's own URL, including after a redirect.
(()=>{
 if(location.href!==PAGE_URL||window.__searchitFilters)return
 const rules=PAGE_RULES
 const host={
  onSelectors:receive=>Object.defineProperty(window,'__searchitFilters',{value:receive}),
  searchit:{hide:(_,names)=>{
   console.debug('searchit:hide '+names)
   return Promise.resolve('[]')
  }}
 };
 /*APPLY*/
})()
