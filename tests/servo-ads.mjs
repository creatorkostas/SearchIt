import {start} from './ui.mjs'
import {createServer} from 'node:http'
import {once} from 'node:events'
import {setTimeout as delay} from 'node:timers/promises'
import {copyFileSync,existsSync,mkdirSync,mkdtempSync,rmSync} from 'node:fs'
import {tmpdir} from 'node:os'
import {resolve,dirname,join} from 'node:path'
import assert from 'node:assert/strict'

// Use the debug desktop's test-list compiler and the real Servo helper.
// Give both a disposable LOCALAPPDATA so no user lists or cookies can change.
const dir=dirname(resolve(process.argv[2]||'target/debug/searchit.exe'))
assert(dir.includes('debug'))
const root=mkdtempSync(join(tmpdir(),'searchit-ads-'))
process.env.LOCALAPPDATA=root
const exe=join(root,'searchit.exe')
for(const name of ['searchit.exe','searchit-servo.exe','libEGL.dll','libGLESv2.dll','ubo-resources.json','ubo-scriptlets.js'])
 copyFileSync(join(dir,name),join(root,name))
const rules=`/ad-lib.js$script,redirect=noop.js
/denied.js$script
127.0.0.1##.byhost
127.0.0.1##+js(set-constant, adsOn, false)
##.generic-ad
127.0.0.1##.label:has-text(/^Sponsored$/):upward(.card)
127.0.0.1##.gone:remove()
`
const hits=[],reports=[]
const server=createServer((q,r)=>{
 const path=q.url.split('?')[0]
 r.setHeader('cache-control','no-store')
 if(path.startsWith('/lists/'))return r.end((path.endsWith('/filters.min.txt')?rules:'')+'! filler\n'.repeat(50))
 if(path==='/report'){reports.push(q.url.split('?')[1]);return r.end()}
 hits.push(path)
 if(path.endsWith('.js')){r.setHeader('content-type','text/javascript');return r.end('')}
 r.setHeader('content-type','text/html')
 r.setHeader('content-security-policy',"default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self'")
 // Simulate a document with no installed selector callback at load completion.
 // The result callback must be able to evaluate the fallback in the same WebView.
 if(path==='/reenter')return r.end(`<!doctype html><script>
 Object.defineProperty(window,'__searchitFilters',{get(){
  if(document.readyState==='complete')fetch('/report?probe')
  return true
 }})
 </script><title>Nested evaluation</title><p>Playback page</p>`)
 r.end(`<!doctype html><title>Ad test</title><script>window.adsOn=true;window.stub=false</script>
 <script src="/ad-lib.js" onload="window.stub=true"></script><script src="/denied.js"></script><script src="/kept.js"></script>
 <p class=byhost>ad</p><p class=generic-ad>generic</p><div class=card><b class=label>Sponsored</b></div>
 <div id=real class=card><b class=label>Real content that should remain visible</b></div><p class=gone>gone</p>
 <script>
 setTimeout(()=>document.body.insertAdjacentHTML('beforeend','<p id=late class=generic-ad>late</p>'),400)
 setTimeout(()=>{
 const visible=s=>+(getComputedStyle(document.querySelector(s)).display!=='none')
 fetch('/report?'+['.byhost','.generic-ad','.card','#real','#late'].map(visible).concat(+!!document.querySelector('.gone'),+adsOn,+stub).join(''))
 },1200)
 </script>`)
}).listen(0,'127.0.0.1')
await once(server,'listening')
const url='http://127.0.0.1:'+server.address().port
const until=async f=>{for(let i=0;i<200;i++){if(await f())return;await delay(100)}throw Error('timeout '+JSON.stringify({hits,reports}))}
const a=await start(exe,'servoAds',{env:{SEARCHIT_LISTS_URL:url+'/lists'}})
try{
 await a.shell.js('refreshLists()')
 const lists=join(root,'SearchIt','filters')
 mkdirSync(lists,{recursive:true})
 await until(()=>existsSync(join(root,'filter-updates','filters-threats.bin')))
 for(const file of ['filters-full.bin','filters-popups.bin','filters-threats.bin'])
  copyFileSync(join(root,'filter-updates',file),join(lists,file))
 await a.shell.js("chooseEngine('servo');fresh('"+url+"/page')")
 for(const [i,enabled] of [true,false,true].entries()){
  if(i)await a.shell.js('pauseSite(active(),'+!enabled+')')
  await until(()=>reports.length>i)
  assert(await a.shell.js('active().servo'))
  assert(hits.includes('/kept.js'))
  for(const name of ['/ad-lib.js','/denied.js'])assert.equal(hits.includes(name),!enabled,name+' '+hits)
  assert.equal(reports[i],enabled?'00010001':'11111111','visibility, removal, scriptlet and stand-in')
  hits.length=0
 }
 await a.shell.js("fresh('"+url+"/reenter')")
 await until(()=>reports.filter(r=>r==='probe').length>=2)
 assert(await a.shell.js('!!active().servo&&!active().crashed'))
 console.log('ok: Servo ad blocking, pause, resume and nested evaluation')
}finally{
 await a.stop();server.close();server.closeAllConnections()
 rmSync(root,{recursive:true,force:true,maxRetries:10,retryDelay:250})
}
process.exit()
