// Runs before any script of the page: applies what the filter lists say about this site.
((host=window.chrome?.webview?.hostObjects)=>{
 if(!host||!/^https?:$/.test(location.protocol))return
 let found
 try{found=JSON.parse(host.sync.searchit[location.href])}catch{}
 if(!found)return
 const {css,rules,code,generic}=found
 // Usually a script of its own, which a strict page cannot refuse, has run this site's scriptlets.
 // This is for a page that opened without asking for its address first, such as from a service worker.
 if(code)try{
  const safe=window.trustedTypes?.createPolicy('searchit',{createScript:s=>s})
  ;(0,eval)(safe?safe.createScript(code):code)
 }catch{}
 // Nothing to hide here, so leave the page alone.
 if(!css&&!generic&&!rules.length)return
 const sheet=new CSSStyleSheet()
 sheet.replaceSync(css)
 // Pages may replace the list of sheets, so this is checked again after changes.
 const attach=()=>{if(!document.adoptedStyleSheets.includes(sheet))document.adoptedStyleSheets=[...document.adoptedStyleSheets,sheet]}
 const add=rule=>{try{sheet.insertRule(rule,sheet.cssRules.length)}catch{}}
 // Keep the installed rules, not an unbounded history of page-generated names.
 const hidden=new Set()
 const hideSelectors=selectors=>selectors?.forEach(s=>{
  if(hidden.has(s))return
  hidden.add(s)
  add(s+'{display:none!important}')
 })
 const pattern=s=>{const m=/^\/(.+)\/([a-z]*)$/s.exec(s);return m?new RegExp(m[1],m[2]):new RegExp(s.replace(/[.*+?^${}()|[\]\\]/g,'\\$&'))}
 const styled=pseudo=>arg=>{
  const i=arg.indexOf(':'),name=arg.slice(0,i).trim(),value=arg.slice(i+1).trim(),re=/^\/.+\/[a-z]*$/.test(value)?pattern(value):null
  return e=>{const now=getComputedStyle(e,pseudo).getPropertyValue(name);return (re?re.test(now):now===value)?[e]:[]}
 }
 const steps={
  'css-selector':arg=>e=>{
   if(/^\s*[>\s]/.test(arg))return [...e.querySelectorAll(':scope'+arg)]
   if(/^\s*[+~]/.test(arg))return e.parentElement?[...e.parentElement.querySelectorAll(`:scope>:nth-child(${1+[...e.parentElement.children].indexOf(e)})${arg}`)]:[]
   return e.matches(arg)?[e]:[]
  },
  'has-text':arg=>{const re=pattern(arg);return e=>re.test(e.textContent)?[e]:[]},
  'matches-attr':arg=>{
   const [,name,value]=/^("[^"]*"|[^=]*)(?:=(.*))?$/s.exec(arg).map(s=>s?.replace(/^"(.*)"$/s,'$1')),n=/^\/.+\/[a-z]*$/.test(name)?pattern(name):null,v=value===undefined?null:pattern(value)
   return e=>[...e.attributes].some(a=>(n?n.test(a.name):a.name===name)&&(!v||(/^\//.test(value)?v.test(a.value):a.value===value)))?[e]:[]
  },
  'matches-css':styled(null),'matches-css-before':styled('::before'),'matches-css-after':styled('::after'),
  'matches-path':arg=>{const re=pattern(arg);return e=>re.test(location.pathname+location.search)?[e]:[]},
  'min-text-length':arg=>e=>e.textContent.length>=+arg?[e]:[],
  'upward':arg=>e=>{
   if(!/^\d+$/.test(arg)){const up=e.parentElement?.closest(arg);return up?[up]:[]}
   for(let i=+arg;i>0&&e;i--)e=e.parentElement
   return e?[e]:[]
  },
  'xpath':arg=>e=>{const r=document.evaluate(arg,e,null,XPathResult.ORDERED_NODE_SNAPSHOT_TYPE,null);return Array.from({length:r.snapshotLength},(_,i)=>r.snapshotItem(i)).filter(n=>n.nodeType===1)}
 }
 const actions={
  remove:()=>e=>e.remove(),
  style:arg=>e=>{if(!e.style.cssText.endsWith(arg))e.style.cssText+=';'+arg},
  'remove-attr':arg=>e=>e.removeAttribute(arg),
  'remove-class':arg=>e=>e.classList.remove(arg)
 }
 const jobs=[]
 for(const {selector,action} of rules){
  const [first,...rest]=selector,plain=first.type==='css-selector'
  if(plain&&!rest.length&&action?.type==='style'){add(`${first.arg}{${action.arg}}`);continue}
  try{
   const chain=(plain?rest:selector).map(s=>steps[s.type](s.arg)),act=action?actions[action.type](action.arg):e=>e.style.setProperty('display','none','important')
   jobs.push(()=>{let found=[...document.querySelectorAll(plain?first.arg:'*')];for(const step of chain)found=[...new Set(found.flatMap(step))];found.forEach(act)})
  }catch{}
 }
 const run=()=>{attach();for(const job of jobs)try{job()}catch{}}
 // Most lists only name classes and ids. SearchIt knows which of them to hide.
 const ids=new Set(),names=new Set(),lists=new Set()
 const survey=nodes=>{
  let found=[[],[]],size=0
  const send=()=>{
   if(!size)return
   host.searchit.hide(location.href,JSON.stringify(found)).then(s=>hideSelectors(JSON.parse(s))).catch(()=>{})
   found=[[],[]];size=0
  }
  // Bound each batch, allowing for JSON escaping and UTF-8.
  const collect=(kind,value)=>{
   const cost=6*value.length+3
   if(size+cost>128*1024-8)send()
   found[kind].push(value);size+=cost
  }
  const look=e=>{
   const id=e.getAttribute('id'),list=e.getAttribute('class')
   if(id&&!ids.has(id)){ids.add(id);collect(1,id)}
   // Many elements share one list of classes, so most are done after this check.
   if(!list||lists.has(list))return
   lists.add(list)
   for(const c of list.split(/\s+/))if(c&&!names.has(c)){names.add(c);collect(0,c)}
  }
  // Batches can include both an inserted subtree and later changes several
  // levels below it. Only the outermost inserted roots need a selector scan.
  const covered=e=>{
   for(let p=e.parentNode;p;p=p.parentNode)if(nodes.has(p))return true
   return false
  }
  for(const n of nodes){
   if(!n.isConnected||nodes.size>1&&covered(n))continue
   look(n)
   if(n.childElementCount)n.querySelectorAll('[id],[class]').forEach(look)
  }
  for(const e of changed)if(e.isConnected&&!nodes.has(e)&&(!nodes.size||!covered(e)))look(e)
  changed.clear()
  // These caches only avoid repeat lookups. A recycled ID or class still
  // matches the original sheet, and a repeated reply can't add a second rule.
  if(lists.size>=2048)lists.clear()
  if(ids.size>=4096)ids.clear()
  if(names.size>=8192)names.clear()
  send()
 }
 let fresh=new Set(),timer
 const changed=new Set()
 const work=()=>{timer=null;const nodes=fresh;fresh=new Set();if(generic)survey(nodes);run()}
 attach()
 if(document.documentElement){fresh.add(document.documentElement);timer=setTimeout(work,0)}
 new MutationObserver(list=>{
  for(const m of list)if(m.type==='attributes'){if(generic)changed.add(m.target)}else if(generic)for(const n of m.addedNodes)if(n.nodeType===1)fresh.add(n)
  timer??=setTimeout(work,document.readyState==='loading'?20:100)
 }).observe(document,{subtree:true,childList:true,...(generic||jobs.length)&&{attributes:true,attributeFilter:['class','id']}})
 addEventListener('DOMContentLoaded',()=>{clearTimeout(timer);work()},{once:true})
})(/*HOST*/)
