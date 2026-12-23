// Tells SearchIt whether this page holds text someone typed, so the tab is not put to sleep.
(()=>{
  const typed=new Set()
  const search='[type=search],[role=searchbox],[role=search] *,search *,[name=q],[name=query],[name=search_query]'
  addEventListener('input',e=>{
    const t=e.composedPath()[0]
    for(const old of typed)if(!old.isConnected)typed.delete(old)
    if(e.isTrusted&&!t.matches?.(search)&&!/^(checkbox|radio|range|color|file)$/.test(t.type))typed.add(t)
  },true)
  Object.defineProperty(window,'__searchitTyped',{value:()=>[...typed].some(e=>e.isConnected&&(e.isContentEditable?e.textContent:e.value)?.trim())})
})()
