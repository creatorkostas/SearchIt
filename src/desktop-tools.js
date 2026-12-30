// Desktop tools share the shell's sheet, focus handling and session store.
function toolInput(label,value=''){
 const e=node('input','','field grow');e.placeholder=label;e.value=value;e.setAttribute('aria-label',label);return e
}
const toolButton=(name,fn)=>btn(name,fn,'soft')
function browserTools(){
 sheet('Browser tools',...toolCommands().map(([art,title,run])=>btn(title,run,'tool-link',art)))
}
function toolCommands(){
 return [['search','Search open tabs',searchTabs],['side','Browser task manager',taskManager],
 ['clock','Session snapshots',snapshots],['shield','Blocking dashboard',blockingDashboard],
 ['edit','Website customizations',customSites],['gear','Customize new tab',customHome],
 ['moon','Memory saver',memorySettings]]
}
let cleanupTool
function stopTool(){
 cleanupTool?.();cleanupTool=null
 cancelHover()
}
function memorySettings(){
 const list=node('div',''),field=toolInput('Site to keep awake',host(active()?.url))
 function refresh(){
  list.replaceChildren(...state.awake.map(h=>setting(h,'',toolButton('Remove',()=>{state.awake=state.awake.filter(v=>v!==h);refresh();save();scheduleSleepCheck()}))))
 }
 function add(){
  const h=siteInput(field.value)
  if(!h)return toast('Enter a website address')
  if(!state.awake.includes(h))state.awake.push(h)
  field.value='';refresh();save()
 }
 field.onkeydown=e=>{if(e.key==='Enter')add()}
 refresh()
 sheet('Memory saver',setting('Adaptive sleep','When Windows reports 80% memory use, idle tabs can sleep after 3 minutes. At 90% they can sleep after 1 minute. Active panes, audio and unsaved edits stay protected.',
  choice([[false,'Off'],[true,'On']],state.smartSleep,v=>{state.smartSleep=v;memoryLoad=0;save();scheduleSleepCheck(1)})),
  node('h3','Never sleep automatically'),row(field,toolButton('Add site',add)),list)
}
function siteInput(s){
 const raw=s.trim()
 if(!raw||/\s/.test(raw))return ''
 try{const u=new URL(/^https?:\/\//i.test(raw)?raw:'https://'+raw);return u.username||u.password?'':host(u.href)}catch{return ''}
}
let memoryLoad=0,pressureRequested=0
function sleepDelay(){
 return 60000*Math.min(state.minutes,!state.smartSleep?Infinity:memoryLoad>=90?1:memoryLoad>=80?3:Infinity)
}
function applyPressure(m){
 if(!state.smartSleep)return
 memoryLoad=m.load||0
 if(memoryLoad<80)return
 const visible=shown(),now=Date.now()
 const candidates=[]
 for(const t of living.values()){
  if(!t.sleepRequest&&unused(t,visible,now))candidates.push(t)
 }
 candidates.sort((a,b)=>idleSince(a)-idleSince(b))
 for(const t of candidates.slice(0,4))hibernate(t,true)
}
let resourceView
const resourceName=kind=>({app:'SearchIt',servo:'Servo','webview-browser':'WebView2','webview-renderer':'WebView2 renderer','webview-utility':'WebView2 utility','webview-gpu':'WebView2 GPU','webview-other':'WebView2 process'}[kind]||kind)
function taskManager(){
 const summary=node('p','Measuring resources…','dim'),processes=node('div','','processes'),tabs=node('div','')
 const labels=row(...['Process','PID','CPU','Memory'].map(s=>node('strong',s)))
 const members=new Map()
 function update(data){
  const mem=data.memory,procs=data.processes
  summary.textContent=procs.length+' processes · '+(mem.load==null?'Memory unavailable':mem.load+'% system RAM used · '+size(mem.available)+' available')
  const seen=new Set()
  for(const p of procs){
   let r=members.get(p.pid)
   if(!r){
    r=row(node('span','','grow'),node('span',''),node('span',''),node('span',''))
    members.set(p.pid,r);processes.append(r)
   }
   seen.add(p.pid)
   const title=resourceName(p.kind)+(p.container?' · '+p.container:'')
   const cells=[title,String(p.pid),p.cpu==null?'—':p.cpu.toFixed(1)+'%',p.bytes==null?'—':size(p.bytes)]
   cells.forEach((v,i)=>{if(r.children[i].textContent!==v)r.children[i].textContent=v})
   r.title=title+(p.tabs.length?' · '+p.tabs.length+' tabs in this container':'')
   r.dataset.process=p.pid
  }
  for(const [pid,r] of members)if(!seen.has(pid)){r.remove();members.delete(pid)}
  const live=new Set(state.tabs),visible=shown()
  for(const [t,r] of tabList){
   if(!live.has(t)){r.remove();tabList.delete(t);continue}
   const status=t.sleep?'Sleeping':t.crashed?'Crashed':!living.has(t.id)?'Unloaded':t.servo?'Servo':'WebView2'
   const info=status+' · '+t.space+' · '+t.container
   if(r.children[1].textContent!==info)r.children[1].textContent=info
   r.children[2].disabled=!living.has(t.id)||visible.includes(t)||!!t.audio||t.id===recording?.id
  }
 }
 const tabList=new Map()
 for(const t of state.tabs)if(t.url&&!t.agent){
  const b=btn(t.title||pretty(t.url),()=>select(t.id),'grow');b.title=t.url
  const r=row(b,node('span','','dim'),toolButton('Sleep',()=>hibernate(t)),iconBtn('stop','Close tab',()=>{closeTab(t.id);r.remove();tabList.delete(t)},'mini'))
  tabList.set(t,r);tabs.append(r)
 }
 processes.append(labels)
 sheet('Browser task manager',summary,processes,node('p','CPU is a share of the whole computer. Memory is the working set of each process. Tabs can share processes.','dim'),node('h3','Tabs'),tabs)
 resourceView=update
 const timer=setInterval(()=>{if(!document.hidden)send('resources')},2000)
 cleanupTool=()=>{clearInterval(timer);resourceView=null}
 send('resources')
}
// Read the snapshot library only when opened. Regular session saves never rewrite it.
let savedSessions
const saveSnapshots=()=>send('snapshots',{items:savedSessions})
function snapshots(){
 if(privateMode){toast('Session snapshots are unavailable in private windows');return}
 if(!savedSessions){
  sheet('Session snapshots',node('p','Loading snapshots…','dim'))
  panel.dataset.view='snapshots';send('snapshots');return
 }
 const name=toolInput('Snapshot name',state.space+' · '+new Date().toLocaleDateString())
 const out=node('div','')
 function fill(){
  out.replaceChildren(...savedSessions.map(s=>setting(s.name,s.tabs.length+' tabs · '+new Date(s.at).toLocaleString(),
   toolButton('Restore',()=>restoreSnapshot(s)),iconBtn('bin','Delete snapshot',()=>{
    savedSessions=savedSessions.filter(v=>v!==s);saveSnapshots();fill()
    toast('Snapshot deleted','Undo',()=>{savedSessions.unshift(s);saveSnapshots();if(out.isConnected)fill()})
   },'mini'))))
 }
 function capture(){
  const tabs=local().filter(t=>t.url&&!t.agent).map(savedTab)
  if(!tabs.length)return toast('Open a page to save a snapshot')
  if(!name.value.trim())return name.focus()
  savedSessions.unshift({name:name.value.trim().slice(0,80),at:Date.now(),tabs,active:state.active,panes:[...panes],ratio:{...state.dividers[state.space]}})
  saveSnapshots();fill();name.select()
 }
 name.onkeydown=e=>{if(e.key==='Enter')capture()}
 fill();sheet('Session snapshots',node('p','Save this workspace’s tabs, groups, containers and split layout. Restore opens a new workspace without closing current tabs. Form entries are not saved.','dim'),row(name,btn('Save workspace',capture,'solid')),out)
 name.focus();name.select()
}
function restoreSnapshot(s){
 const stem=s.name.slice(0,34)
 let name=stem,n=2
 while(state.spaces.includes(name))name=stem+' ('+(n++)+')'
 const ids=new Map()
 const tabs=s.tabs.map(o=>{
  const id=++next;ids.set(o.id,id)
  return {...o,id,space:name,all:false,used:Date.now()}
 })
 state.spaces.push(name);state.tabs.push(...tabs)
 const split=s.panes.map(id=>ids.get(id)).filter(Boolean)
 if(split.length>1)state.splits[name]=split
 if(s.ratio)state.dividers[name]={...s.ratio}
 select(ids.get(s.active)||tabs[0].id)
}
let statsToken=0,statsView
function blockingDashboard(){
 const total=node('h2',''),sites=node('div',''),kinds=node('div',''),hosts=node('div','')
 const parts=new Map()
 function fill(out,counts){
  const sorted=[...counts].sort((a,b)=>b[1]-a[1])
  out.replaceChildren(...sorted.map(([name,count])=>{
   const bar=node('div','','count-bar')
   bar.style.setProperty('--share',100*count/sorted[0][1]+'%')
   bar.append(node('span',name,'grow'),node('strong',count.toLocaleString()))
   return bar
  }))
 }
 function update(data,container){
  parts.set(container,data)
  let n=0
  for(const v of parts.values())n+=v.total
  total.textContent=n.toLocaleString()+' blocked requests'
  for(const [key,out] of [['sites',sites],['kinds',kinds],['hosts',hosts]]){
   const counts=new Map()
   for(const v of parts.values())for(const [k,n] of Object.entries(v[key]))counts.set(k,(counts.get(k)||0)+n)
   fill(out,counts)
  }
 }
 function refresh(reset=false){parts.clear();send('block-stats',{token:++statsToken,reset})}
 sheet('Blocking dashboard',row(total,toolButton('Refresh',()=>refresh()),toolButton('Reset counts',()=>refresh(true))),
  node('p','Built-in filters in this window and its running Servo containers. Counts stay in memory. Extension activity and cosmetic hiding are excluded.','dim'),
  node('h3','Sites visited'),sites,node('h3','Request types'),kinds,node('h3','Blocked domains'),hosts)
 statsView=update;cleanupTool=()=>{statsView=null};refresh()
}

let searchToken=0,searchReply
function searchTabs(){
 const field=toolInput('Find text in loaded tabs'),out=node('div',''),status=node('p','Searches the first million characters of each loaded main page. Sleeping tabs stay asleep.','dim')
 let timer,queue=[],pending=new Map(),q='',found=0,missed=0
 function clear(){
  clearTimeout(timer);searchToken++
  for(const job of pending.values())clearTimeout(job.timer)
  pending.clear();queue=[];out.replaceChildren();found=missed=0
 }
 function pump(){
  while(pending.size<3&&queue.length){
   const t=queue.shift(),id=t.id
   if(living.get(id)!==t)continue
   const timeout=setTimeout(()=>{pending.delete(id);missed++;pump()},3500)
   pending.set(id,{t,url:t.url,timer:timeout})
   send('tab-search',{id,token:searchToken,query:q})
  }
  status.textContent=(pending.size||queue.length?'Searching… · ':'')+found+' matching tabs'+(missed?' · '+missed+' unavailable':'')+' · Loaded pages only'
 }
 function start(){
  clear();q=field.value.trim().replace(/\s+/g,' ').slice(0,200)
  if(!q){status.textContent='Type a phrase to search loaded pages.';return}
  queue=state.tabs.filter(t=>living.get(t.id)===t&&t.url&&!t.agent&&!t.crashed&&!t.sleep)
  pump()
 }
 field.maxLength=200
 field.oninput=()=>{clear();timer=setTimeout(start,350)}
 field.onkeydown=e=>{if(!e.isComposing&&e.key==='Enter'){e.preventDefault();start()}}
 sheet('Search open tabs',field,status,out)
 searchReply=(t,v)=>{
  const job=pending.get(t.id)
  if(!job||v.token!==searchToken)return
  clearTimeout(job.timer);pending.delete(t.id)
  const hit=v.tabSearch
  if(job.url===t.url&&typeof hit?.snippet==='string'&&Number.isInteger(hit.count)){
   found++
   const b=btn('',()=>{
    if(living.get(t.id)!==t||t.url!==job.url){toast('That page has changed');return}
    select(t.id);send('tab-search',{id:t.id,query:q,jump:true,token:0})
   },'search-hit')
   b.append(node('strong',t.title||pretty(t.url),'grow'),node('span',t.space+' · '+hit.count+(hit.count===999?'+':'')+' matches','dim'),node('p',hit.snippet.slice(0,340)))
   out.append(b)
  }
  pump()
 }
 cleanupTool=()=>{clear();searchReply=null}
 field.focus()
}
function sitePicker(values,current,format){
 const select=node('select','','field')
 for(const v of values)select.append(new Option(format(v),String(v),false,v===current))
 return select
}
function customSites(){
 const current=host(active()?.url),field=toolInput('Website',current)
 const all=new Set([current,...Object.keys(state.hidden),...Object.keys(state.styles),...Object.keys(state.speeds),...Object.keys(state.zoom),...state.awake,...state.paused])
 function edit(){const h=siteInput(field.value);if(h)editSite(h);else toast('Enter a website address')}
 field.onkeydown=e=>{if(e.key==='Enter')edit()}
 const links=[...all].filter(h=>h&&h!=='file').sort().map(h=>btn(h,()=>editSite(h),'tool-link','edit'))
 sheet('Website customizations',row(field,btn('Customize',edit,'solid')),...links)
}
function editSite(h){
 const css=node('textarea','','site-css');css.placeholder='Custom CSS for this site';css.maxLength=32000;css.value=state.styles[h]||''
 css.setAttribute('aria-label','Custom CSS')
 const zoom=sitePicker(zooms,state.zoom[h]||1,z=>Math.round(z*100)+'%'),speed=sitePicker(rates,state.speeds[h]||1,r=>r+'×')
 const awake=sitePicker([false,true],state.awake.includes(h),v=>v?'Always awake':'Automatic')
 const block=sitePicker([false,true],!state.paused.includes(h),v=>v?'On':'Off')
 const removed=node('div','')
 function listRules(){
  const rules=state.hidden[h]||[]
  removed.replaceChildren(...rules.map(selector=>{
   const label=node('code',selector,'grow');label.title=selector
   return row(label,toolButton('Restore',()=>{
    const keep=(state.hidden[h]||[]).filter(s=>s!==selector)
    if(keep.length)state.hidden[h]=keep;else delete state.hidden[h]
    sendHidden();save();listRules()
   }))
  }))
  if(!rules.length)removed.append(node('p','No elements removed.','dim'))
 }
 function apply(){
  const style=css.value.trim()
  if(style)state.styles[h]=style;else delete state.styles[h]
  for(const [store,value] of [[state.zoom,+zoom.value],[state.speeds,+speed.value]]){
   if(value===1)delete store[h];else store[h]=value
  }
  for(const [key,on] of [['awake',awake.value==='true'],['paused',block.value==='false']]){
   state[key]=state[key].filter(v=>v!==h);if(on)state[key].push(h)
  }
  for(const t of living.values())if(host(t.url)===h){applyZoom(t);applyRate(t,+speed.value,true)}
  sendHidden();sendPaused();save();toolbar();toast('Saved settings for '+h)
 }
 listRules()
 sheet(h,row(toolButton('All sites',customSites),btn('Apply changes',apply,'solid')),
 setting('Zoom','',zoom),setting('Playback speed','',speed),setting('Memory saver','',awake),
 setting('Built-in ad blocking','Reload to recheck existing requests.',block),node('h3','Custom CSS'),css,
 node('h3','Removed elements'),removed)
}
const wallpaperStyles={
 Lagoon:'radial-gradient(ellipse at 10% 110%,#039f9c88,transparent 65%),radial-gradient(ellipse at 95% -20%,#2c7ee088,transparent 62%)',
 Sunset:'radial-gradient(ellipse at 15% 110%,#f18932aa,transparent 60%),radial-gradient(ellipse at 100% -30%,#bb458e99,transparent 65%)',
 Forest:'radial-gradient(ellipse at 0% 40%,#46845188,transparent 65%),radial-gradient(ellipse at 90% 115%,#88b44e99,transparent 70%)'
}
let wallpaper='',clockTimer
function updateHomeWidgets(){
 clearTimeout(clockTimer)
 const p=state.startPage,box=$('homeWidgets'),now=new Date()
 box.replaceChildren()
 if(p.clock){
  box.append(node('strong',now.toLocaleTimeString([],{hour:'2-digit',minute:'2-digit'})))
 }
 if(p.clock||p.date)clockTimer=setTimeout(()=>{if(!active()?.url)updateHomeWidgets()},60000-Date.now()%60000)
 if(p.date)box.append(node('span',now.toLocaleDateString(undefined,{weekday:'long',month:'long',day:'numeric'})))
 if(p.focus)box.append(node('span',p.focus,'daily-focus'))
}
function styleHome(){
 const p=state.startPage,home=$('home')
 home.style.backgroundImage=p.wall==='Photo'&&wallpaper?'linear-gradient(#10182077,#101820aa),url("'+wallpaper+'")':wallpaperStyles[p.wall]||''
 home.classList.toggle('photo',p.wall==='Photo'&&!!wallpaper)
 home.classList.toggle('compact-links',!!p.compact)
 $('tip').hidden=!privateMode&&p.tips===false
 home.firstElementChild.hidden=p.greeting===false
 updateHomeWidgets()
}
function customHome(){
 const p=state.startPage
 function change(key,value){
  p[key]=value;lastHome='';save();if(!active()?.url)home()
 }
 const title=toolInput('Shortcut name'),url=toolInput('Website address'),links=node('div','')
 const fill=()=>links.replaceChildren(...p.links.map(([text,link],i)=>setting(text,link,iconBtn('bin','Remove shortcut',()=>{change('links',p.links.filter((_,k)=>k!==i));fill()},'mini'))))
 function add(){
  if(p.links.length>=8)return toast('Up to eight shortcuts fit on the new tab page')
  const h=siteInput(url.value)
  if(!h)return toast('Enter a website address')
  const link=new URL(/^https?:\/\//i.test(url.value.trim())?url.value.trim():'https://'+url.value.trim()).href
  change('links',[...p.links,[title.value.trim().slice(0,50)||h,link]]);fill();title.value=url.value=''
 }
 fill()
 const toggle=(key,defaultOn=false)=>choice([[false,'Off'],[true,'On']],p[key]??defaultOn,v=>change(key,v))
 const focus=toolInput('A reminder for today',p.focus||'');focus.maxLength=100
 focus.oninput=()=>change('focus',focus.value)
 const backgrounds=node('div','','wallpapers')
 for(const name of ['Default',...Object.keys(wallpaperStyles),...(wallpaper?['Photo']:[])]){
  const b=btn(name,()=>{change('wall',name);for(const el of backgrounds.children)el.classList.toggle('on',b===el)},(p.wall||'Default')===name?'on':'')
  b.style.backgroundImage=wallpaperStyles[name]||'';backgrounds.append(b)
 }
 const file=node('input','');file.type='file';file.accept='image/png,image/jpeg,image/webp';file.hidden=true
 file.onchange=async()=>{
  const f=file.files[0];if(!f)return
  try{
   if(f.size>20*1024*1024)throw Error()
   const pic=await createImageBitmap(f),scale=Math.min(1,1920/pic.width,1200/pic.height)
   const canvas=document.createElement('canvas');canvas.width=pic.width*scale;canvas.height=pic.height*scale
   canvas.getContext('2d').drawImage(pic,0,0,canvas.width,canvas.height);pic.close()
   const data=canvas.toDataURL('image/jpeg',.78)
   if(!data.startsWith('data:image/jpeg;base64,')||data.length>3000000)throw Error()
   wallpaper=data;send('wallpaper',{data});change('wall','Photo');if(file.isConnected)customHome()
  }catch{toast('Choose a smaller PNG, JPEG or WebP image')}
 }
 sheet('Customize new tab',node('h3','Wallpaper'),backgrounds,file,
 ...privateMode?[]:[row(toolButton('Choose photo…',()=>file.click()),...(wallpaper?[toolButton('Remove photo',()=>{wallpaper='';send('wallpaper',{data:''});change('wall','Default');customHome()})]:[]))],
 setting('Greeting','',toggle('greeting',true)),setting('Clock','',toggle('clock')),setting('Date','',toggle('date')),setting('Search tips','',toggle('tips',true)),row(focus),
 setting('Shortcut layout','',choice([[false,'Tiles'],[true,'Compact']],!!p.compact,v=>change('compact',v))),
 setting('Frequent sites','Fill unused shortcut spaces automatically.',toggle('frequent',true)),
 node('h3','Shortcuts'),row(title,url,toolButton('Add',add)),links)
}

// Keep only a handful of recent previews in RAM. Hover never wakes a sleeping tab.
const previewCache=new Map(),previewCard=$('tabPreview'),previewTimers=new Map()
const previewBudget=2*1024*1024,previewReuseMs=30000
let previewTimer,previewToken=0,hoverTab,hoverAnchor
// Both engines wait for a visible frame to answer a screenshot request.
// Avoid GPU readback during playback and reuse a recent frame on quick revisits.
const canCapture=t=>state.previews&&!privateMode&&!full&&!t.audio&&!t.loading&&
 t.url&&!t.agent&&!t.crashed&&!t.insecure
function scheduleThumbnails(visible){
 for(const [t,timer] of previewTimers)if(!visible.includes(t)||!canCapture(t)){
  clearTimeout(timer);previewTimers.delete(t)
 }
 if(!state.previews||privateMode)return
 for(const t of visible){
  if(!canCapture(t)||previewTimers.has(t)||t.previewToken)continue
  const cached=previewCache.get(t.id)
  if(cached?.url===t.url&&(cached.used===t.used||performance.now()-cached.at<previewReuseMs))continue
  const timer=setTimeout(()=>{
   previewTimers.delete(t)
   if(!canCapture(t)||document.hidden||living.get(t.id)!==t||!shown().includes(t))return
   t.previewToken=++previewToken
   send('thumbnail',{id:t.id,token:previewToken,width:t.viewWidth,height:t.viewHeight})
  },850)
  previewTimers.set(t,timer)
 }
}
function cancelHover(){
 clearTimeout(previewTimer);hoverTab=hoverAnchor=null
 if(!previewCard.hidden){previewCard.hidden=true;previewCard.replaceChildren();layout()}
}
function beginHover(t,anchor){
 cancelHover()
 if(!state.previews||!t.url||t===active()||!panel.hidden||dragged||privateMode)return
 hoverTab=t;hoverAnchor=anchor
 previewTimer=setTimeout(()=>{
  if(!anchor.isConnected||!panel.hidden||dragged||t===active())return
  const meta=t.sleep?'Sleeping':t.crashed?'Crashed':!living.has(t.id)?'Unloaded':t.servo?'Servo':'WebView2'
  previewCard.replaceChildren(node('strong',t.title||pretty(t.url),'grow'),node('div',host(t.url)+' · '+meta,'dim'))
  const bounds=anchor.getBoundingClientRect(),flat=mode()==='horizontal'
  previewCard.style.left=Math.max(6,Math.min(innerWidth-282,flat?bounds.left:bounds.right+8))+'px'
  previewCard.style.top=Math.max(6,Math.min(innerHeight-245,flat?bounds.bottom+6:bounds.top))+'px'
  previewCard.hidden=false
  const cached=previewCache.get(t.id)
  if(cached?.url===t.url)showThumb(cached.data)
  layout()
 },380)
}
function showThumb(data){
 const img=node('img','')
 img.alt='Page preview';img.src=data
 previewCard.prepend(img)
}
async function gotThumbnail(t,v){
 if(v.token!==t.previewToken)return
 let data
 try{
  if(!state.previews||typeof v.thumbnail!=='string'||!v.thumbnail||v.thumbnail.length>(t.servo?900000:4000000))return
  data='data:image/'+(t.servo?'png':'jpeg')+';base64,'+v.thumbnail
  if(!t.servo){
   const img=new Image()
   img.src=data
   await img.decode()
   // Navigation or closing the tab can invalidate this capture during decode.
   if(t.previewToken!==v.token||!state.previews)return
   const scale=Math.min(320/img.naturalWidth,400/img.naturalHeight,1)
   const canvas=document.createElement('canvas')
   canvas.width=Math.max(1,Math.round(img.naturalWidth*scale))
   canvas.height=Math.max(1,Math.round(img.naturalHeight*scale))
   canvas.getContext('2d').drawImage(img,0,0,canvas.width,canvas.height)
   data=canvas.toDataURL('image/jpeg',.65)
  }
 }catch{return}
 finally{if(t.previewToken===v.token)delete t.previewToken}
 previewCache.delete(t.id)
 // Encoded PNG sizes vary considerably. Bound the total ASCII payload as
 // well as the entry count, including after clearing history or preferences.
 let size=data.length
 for(const entry of previewCache.values())size+=entry.data.length
 for(const [id,entry] of previewCache){
  if(previewCache.size<12&&size<=previewBudget)break
  previewCache.delete(id);size-=entry.data.length
 }
 previewCache.set(t.id,{data,url:t.url,used:t.used,at:performance.now()})
 if(hoverTab===t&&!previewCard.hidden&&hoverAnchor?.isConnected){previewCard.querySelector('img')?.remove();showThumb(data);layout()}
}
function forgetThumbnail(t){
 clearTimeout(previewTimers.get(t));previewTimers.delete(t)
 if(t===hoverTab)cancelHover()
 previewCache.delete(t.id);delete t.previewToken
}
let splitPage,splitFrame
function movePane(t){
 const i=panes.indexOf(t.id)
 if(i<0||panes.length<2)return
 const j=(i+1)%panes.length
 ;[panes[i],panes[j]]=[panes[j],panes[i]]
 render()
}
function ratio(axis){return Math.max(.18,Math.min(.82,state.dividers[state.space]?.[axis]||.5))}
function splitHandle(axis){
 const bar=node('div','','divider '+axis)
 bar.hidden=true;bar.tabIndex=0;bar.setAttribute('role','separator')
 bar.setAttribute('aria-orientation',axis==='x'?'vertical':'horizontal')
 bar.setAttribute('aria-label',axis==='x'?'Resize columns':'Resize rows')
 bar.title='Drag to resize · Double-click to balance'
 function adjust(value){
  const r=state.dividers[state.space]??={}
  r[axis]=Math.min(.82,Math.max(.18,value))
  splitFrame??=requestAnimationFrame(()=>{splitFrame=null;layout()})
 }
 bar.ondblclick=()=>{adjust(.5);save()}
 bar.onpointerdown=e=>{
  if(e.button!==0)return
  e.preventDefault();bar.setPointerCapture(e.pointerId);bar.classList.add('drag')
 }
 bar.onpointermove=e=>{
  if(!bar.hasPointerCapture(e.pointerId)||!splitPage)return
  const p=splitPage
  adjust(axis==='x'?(e.clientX-p.x-4)/(p.w-8):(e.clientY-p.y-4)/(p.h-8))
 }
 bar.onlostpointercapture=()=>{bar.classList.remove('drag');save()}
 bar.onkeydown=e=>{
  const step={ArrowLeft:-1,ArrowRight:1,ArrowUp:-1,ArrowDown:1}[e.key]
  if(step){e.preventDefault();adjust(ratio(axis)+step*.05);save()}
 }
 document.body.append(bar);return bar
}
const columnBar=splitHandle('x'),rowBar=splitHandle('y')
function dividers(page,n){
 splitPage=page
 const w=Math.round((page.w-8)*ratio('x')),h=Math.round((page.h-8)*ratio('y'))
 columnBar.hidden=n<2;rowBar.hidden=n<3
 if(n>=2){
  Object.assign(columnBar.style,{left:page.x+w+'px',top:page.y+'px',height:page.h+'px'})
  columnBar.setAttribute('aria-valuenow',Math.round(ratio('x')*100))
 }
 if(n>=3){
  const left=n===3?w+8:0
  Object.assign(rowBar.style,{left:page.x+left+'px',top:page.y+h+'px',width:page.w-left+'px'})
  rowBar.setAttribute('aria-valuenow',Math.round(ratio('y')*100))
 }
 return [w,h]
}
