// The shell may retire a speculative blank page, but must keep live WebView2
// pages intact across resizes and mixed-engine layouts.
import assert from 'node:assert/strict'
import {execFileSync} from 'node:child_process'
import {once} from 'node:events'
import {createServer} from 'node:http'
import {setTimeout as delay} from 'node:timers/promises'
import {start} from './ui.mjs'

const visibility=[]
const server=createServer((q,r)=>{
 if(q.url.startsWith('/visibility/')){
  visibility.push(q.url.split('/').pop())
  return r.end()
 }
 r.setHeader('content-type','text/html')
 r.end(`<title>${q.url}</title><h1>A working page for ${q.url}</h1><input>
 <script>if(location.pathname==='/servo')document.onvisibilitychange=()=>fetch('/visibility/'+document.visibilityState)</script>`)
}).listen(0,'127.0.0.1')
await once(server,'listening')
const url='http://127.0.0.1:'+server.address().port
let app
try{
 app=await start(process.argv[2]||'target/debug/searchit.exe','engine-ui-'+process.pid,{args:['--no-ubo']})
 const {js,cdp}=app.shell
 const until=async (expr,evaluate=js)=>{
  for(let i=0;i<120;i++){if(await evaluate(expr))return;await delay(100)}
  assert.fail('Timed out waiting for '+expr)
 }
 await until('servoHere&&state.web==="webview"&&warmId===active().id')
 // Typing preserves unchanged results, resets keyboard selection, and
 // updates the action and remaining matches when the URL narrows.
 assert.deepEqual(await js(`(()=>{
  const saved=state.bookmarks
  state.bookmarks=[['First','https://example.org/one'],['Second','https://example.org/two']]
  const type=q=>{address.value=q;address.oninput()}
  try{
   type('exa')
   const go=panel.firstElementChild,first=panel.children[1]
   address.onkeydown(new KeyboardEvent('keydown',{key:'ArrowDown'}))
   const selectedFirst=first.classList.contains('primary')
   type('example.org')
   const stable=go===panel.firstElementChild&&first===panel.children[1]
   const reset=go.classList.contains('primary')&&!first.classList.contains('primary')
   type('example.org/two')
   const result=[selectedFirst,stable,reset,go.lastChild.textContent,panel.childElementCount,panel.lastChild.title]
   type('no match here')
   return [...result,panel.childElementCount,go.firstChild.tagName.toLowerCase()]
  }finally{state.bookmarks=saved;type('')}
 })()`),[true,true,true,'Open',2,'https://example.org/two',1,'svg'])
 // Updating activity on a stable tab strip should keep each row in place.
 // Reordering and pinning the same objects must still move the rows.
 assert.deepEqual(await js(`(()=>{
  const first=active(),oldLayout=state.layout
  const other={...first,id:++next,title:'Second'}
  state.layout='vertical'
  state.tabs.push(other)
  try{
   render()
   const box=$('tabs'),r=tabRows.get(other),observer=new MutationObserver(()=>{})
   observer.observe(box,{childList:true})
   other.loading=true;other.title='Updated';render()
   const stable=observer.takeRecords().length===0&&r===tabRows.get(other)
   observer.disconnect()
   const changed=r.querySelector('.label').textContent==='Updated'&&!!r.querySelector('.spin')
   state.tabs.reverse();render()
   const moved=box.firstElementChild===r
   other.pin=true;render()
   const pinned=r.parentElement===$('pins')
   other.pin=false;other.loading=false;render()
   return [stable,changed,moved,pinned,r.parentElement===box&&!r.querySelector('.spin')]
  }finally{state.tabs=[first];state.layout=oldLayout;render()}
 })()`),[true,true,true,true,true])
 await js("chooseEngine('servo')")
 assert.equal(await js('warmId==null&&warming==null'),true)
 await js("chooseEngine('webview')")
 await until('warmId===active().id')
 await js(`fresh('${url}/web')`)
 await until('active().title==="/web"&&!active().loading&&!active().servo&&warmId==null')
 const web=await app.connect('native-default',t=>t.url===url+'/web')
 await web.js("document.querySelector('input').value='keep me'")
 // A remembered WebView2 site and a Servo tab in the same window.
 await js(`state.webSites.push('127.0.0.1');chooseEngine('servo');fresh('${url.replace('127.0.0.1','localhost')}/servo')`)
 await until('active().title==="/servo"&&active().servo&&!active().loading')
 await js("panes=state.tabs.filter(t=>t.url).map(t=>t.id);state.layout='horizontal';render()")
 for(const width of [1120,940,790,760,1080]){
  await cdp('Emulation.setDeviceMetricsOverride',{width,height:710,deviceScaleFactor:1,mobile:false})
  await until(`innerWidth===${width}&&$('strip').hidden===${width<820}&&parseFloat($('card').style.width)===${width-16}`)
  assert.equal(await js('shown().length===2&&shown().filter(t=>t.servo).length===1'),true)
  assert.equal(await web.js("document.querySelector('input').value"),'keep me')
 }
 await cdp('Emulation.clearDeviceMetricsOverride')
 visibility.length=0
 const hwnd=execFileSync('powershell',['-NoProfile','-Command',
  `(Get-Process -Id ${app.child.pid}).MainWindowHandle.ToInt64()`],{encoding:'utf8'}).trim()
 assert.match(hwnd,/^[1-9]\d*$/)
 await js("send('minimize')")
 await until('Servo hidden',()=>visibility.at(-1)==='hidden')
 await until('WebView2 hidden',()=>web.js('document.hidden'))
 // Restore only the test process's own window.
 execFileSync('powershell',['-NoProfile','-Command',`
  Add-Type 'using System;using System.Runtime.InteropServices;public class RestoreTestWindow{
   [DllImport("user32.dll")]public static extern bool ShowWindowAsync(IntPtr hwnd,int cmd);
   [DllImport("user32.dll")]public static extern bool IsIconic(IntPtr hwnd);}'
  if(![RestoreTestWindow]::IsIconic([IntPtr]${hwnd})){exit 1}
  if(![RestoreTestWindow]::ShowWindowAsync([IntPtr]${hwnd},9)){exit 2}`])
 await until('Servo visible',()=>visibility.at(-1)==='visible')
 await until('WebView2 visible',()=>web.js('!document.hidden'))
 assert.equal(await js('shown().length'),2)
 await js("chooseEngine('webview')")
 await until('!active().servo&&active().title==="/servo"&&!active().loading')
 const other=await app.connect('native-default',t=>t.url===url.replace('127.0.0.1','localhost')+'/servo')
 // The shell retains the old title while WebView2 commits the navigation.
 await until('document.title==="/servo"&&document.readyState==="complete"',other.js)
 assert.equal(await web.js("document.querySelector('input').value"),'keep me')
 console.log('WebView2 state, warm-up, engine switching, mixed split and resize passed')
}finally{
 await app?.stop()
 server.close()
}
