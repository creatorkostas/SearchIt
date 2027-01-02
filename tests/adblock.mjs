// The built-in blocker with uBlock Origin rules, in a debug build that takes its lists from this test.
import {createServer} from 'node:http';import {once} from 'node:events';import {existsSync,readFileSync,rmSync} from 'node:fs';import {dirname,join} from 'node:path';import {setTimeout as delay} from 'node:timers/promises'
import {profileRoot,start} from './ui.mjs'
const exe=process.argv[2]||'target/debug/searchit.exe'
if(!exe.includes('debug')){console.error('Only a debug build accepts test lists');process.exit(1)}
const rules=`/ad-lib.js$script,redirect=noop.js
/plain-ad.png$image
||localhost^$popup
||127.0.0.1^*/evil$document
*$removeparam=utm,domain=127.0.0.1
/denied.js$script,denyallow=other.test
!#if env_firefox
/kept.png$image
!#endif
127.0.0.1##+js(set-constant, adsOn, false)
localhost##+js(set-constant, adsOn, false)
127.0.0.1##.byhost
##.generic-ad
127.0.0.1##.label:has-text(/^Sponsored$/):upward(.card)
127.0.0.1##.paint:style(color: rgb(1, 2, 3) !important)
127.0.0.1##.gone:remove()
`+'! filler\n'.repeat(40)
const hits=[];let served=0
const server=createServer((q,r)=>{
 const path=q.url.split('?')[0]
 if(path.startsWith('/lists/')){served++;return r.end(path.endsWith('/filters.min.txt')?rules:path.includes('urlhaus')?`||127.0.0.1:${port}/malware/x^$document\n`+'! filler\n'.repeat(50):path.endsWith('serverlist')?'127.0.0.1 nothing.test\n'.repeat(50):'! filler\n'.repeat(50))}
 hits.push(q.url)
 if(path==='/sw.js'){r.setHeader('content-type','text/javascript');return r.end(`onactivate=e=>e.waitUntil(clients.claim());onfetch=e=>{if(e.request.mode==='navigate')e.respondWith(new Response('<title>/worker</title><script>window.adsOn=true;window.saw=adsOn;window.worker=1</script>',{headers:{'content-type':'text/html','content-security-policy':"script-src 'unsafe-inline'"}}))}`)}
 if(path.endsWith('.js')){r.setHeader('content-type','text/javascript');return r.end(`window.loaded=(window.loaded||'')+'${path}'`)}
 if(path.endsWith('.png'))return r.end()
 r.setHeader('content-type','text/html')
 if(path==='/strict')r.setHeader('content-security-policy',"default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self'")
 r.end(`<title>${path}</title><script>window.adsOn=true;window.saw=adsOn</script><script src="/ad-lib.js"></script><script src="/denied.js"></script><img src="/plain-ad.png"><img src="/kept.png">
  <p class=byhost>host</p><p class=generic-ad>generic</p><div class=card><b class=label>Sponsored</b></div><div class=card id=real><b class=label>Not Sponsored</b></div><p class=paint>paint</p><p class=gone>gone</p>`+(path==='/page'?`<iframe src="http://localhost:${port}/frame"></iframe>`:''))
}).listen(0,'0.0.0.0');await once(server,'listening')
const port=server.address().port,u=`http://127.0.0.1:${port}`,lists=join(dirname(exe),'filter-updates'),marker=join(profileRoot('adblockTest'),'native-default/blocker.txt')
let failed=false
const ok=(n,v,extra='')=>{if(!v){failed=true;console.error('FAIL',n,extra)}}
rmSync(lists,{recursive:true,force:true})
const guard=setTimeout(()=>{console.error('Timed out');process.exit(1)},70000)
const a=await start(exe,'adblockTest',{env:{SEARCHIT_LISTS_URL:u+'/lists'}}),j=a.shell.js
const until=async(n,f)=>{for(let i=0;i<100;i++){if(await f())return true;await delay(100)}ok(n,false,await j('JSON.stringify(active())'));return false}
const visit=async path=>{hits.length=0;await j(`open('${u+path}')`);await until('load '+path,()=>j(`!active().loading&&active().title==='${path.split('?')[0]}'`));await delay(400)}
const page=(at='')=>a.connect('native-default',t=>t.url.includes(at))
const shown=s=>`(()=>{const e=document.querySelector('${s}');return !!e&&getComputedStyle(e).display!=='none'})()`
try{
 ok('full by default',await j('state.full===true&&!state.extension'))
 await j('refreshLists()');await until('lists installed',()=>existsSync(join(lists,'filters-full.bin'))&&existsSync(join(lists,'filters-popups.bin'))&&existsSync(join(lists,'filters-threats.bin')));await until('Edge has the lists',()=>existsSync(marker)&&readFileSync(marker,'utf8').includes('filter-updates'));ok('every list asked for',served===9,served)
 for(const path of ['/page','/strict']){
  await visit(path);const p=await page(path)
  ok(path+' scriptlet runs before the page',await p.js('window.saw===false&&window.adsOn===false'),await p.js('[saw,adsOn].join()'))
  ok(path+' stand-in',!hits.includes('/ad-lib.js')&&!hits.includes('/denied.js')&&hits.includes('/kept.png')&&!hits.includes('/plain-ad.png'),hits.join())
  // The same through Edge, which has to answer requests of every kind.
  for(const how of ['anonymous',null])ok(`${path} stand-in runs, crossOrigin ${how}`,await p.js(`new Promise(r=>{const s=document.createElement('script');s.crossOrigin=${JSON.stringify(how)};s.onload=()=>r(!window.loaded?.includes('ad-lib'));s.onerror=()=>r(false);s.src='/ad-lib.js?'+Math.random();document.head.append(s)})`))
  for(const s of ['.byhost','.generic-ad','.card:not(#real)'])ok(`${path} hides ${s}`,await p.js(shown(s))===false)
  ok(path+' keeps the rest',await p.js(shown('#real')));ok(path+' style',await p.js(`getComputedStyle(document.querySelector('.paint')).color==='rgb(1, 2, 3)'`));ok(path+' remove',await p.js(`!document.querySelector('.gone')`))
  await p.js(`document.adoptedStyleSheets=[];document.body.insertAdjacentHTML('beforeend','<p class="generic-ad" id=late>late</p>');0`);await delay(400);ok(path+' hides what comes later',await p.js(shown('#late'))===false)
  await p.js(`document.querySelector('#real').className='x generic-ad';0`);await delay(400);ok(path+' hides what changes',await p.js(shown('#real'))===false)
 }
 await visit('/page');await delay(400);const inner=await page('/page')
 const {frameTree}=await inner.cdp('Page.getFrameTree');ok('frame present',frameTree.childFrames?.length===1||hits.includes('/frame'))
 const frame=await a.connect('native-default',t=>t.url.includes('/page')).then(async()=>{
  const port=(await import('node:fs')).readFileSync(join(process.env.LOCALAPPDATA,'SearchIt/Desktop-adblockTest/native-default/EBWebView/DevToolsActivePort'),'utf8').split('\n')[0]
  const t=(await(await fetch(`http://127.0.0.1:${port}/json`)).json()).find(t=>t.type==='iframe'&&t.url.includes('/frame'));if(!t)return null
  const w=new WebSocket(t.webSocketDebuggerUrl);await once(w,'open');return x=>new Promise(r=>{w.onmessage=e=>r(JSON.parse(e.data).result?.result?.value);w.send(JSON.stringify({id:1,method:'Runtime.evaluate',params:{expression:x,returnByValue:true}}))})})
 ok('frame found',!!frame);if(frame){ok('scriptlet in a frame',await frame('window.saw===false'));ok('hiding in a frame',await frame(shown('.generic-ad'))===false)}
 await visit('/clean?utm=1&a=2');ok('tracking parameter removed',hits.some(h=>h==='/clean?a=2')&&!hits.some(h=>h.includes('utm')),hits.join())
 const tabs=await j('state.tabs.length');await (await page('/clean')).cdp('Runtime.evaluate',{expression:`window.open('http://localhost:${port}/pop')`,userGesture:true});await delay(700);ok('popup blocked',await j('state.tabs.length')===tabs&&!hits.includes('/pop'))
 hits.length=0;await j(`open('${u}/evil')`);await until('blocked page',()=>j(`active().title==='Blocked'`));ok('dangerous page not loaded',!hits.includes('/evil'))
 await visit('/clean');hits.length=0;await j(`open('${u}/malware/x?y')`);await until('dangerous address',()=>j(`active().title==='Blocked'`));ok('dangerous address not loaded',!hits.some(h=>h.startsWith('/malware')))
 // A page from a service worker never asks for its address, here in a tab new to the site
 await visit('/clean');await (await page('/clean')).js(`navigator.serviceWorker.register('/sw.js').then(()=>navigator.serviceWorker.ready).then(()=>new Promise(r=>setTimeout(r,300)))`)
 await j(`(()=>{const t={id:++next,url:'${u}/worker',space:state.space,pin:false};state.tabs.push(t);select(t.id)})()`);await until('worker page',()=>j(`active().title==='/worker'`))
 {const p=await page('/worker');ok('scriptlet in a page from a service worker',await p.js('window.worker===1&&window.saw===false'));await p.js('navigator.serviceWorker.getRegistrations().then(a=>Promise.all(a.map(r=>r.unregister())))')}
 await j('closeTab(state.active)')
 // Off for one site, and for everything
 await visit('/page');await j('pauseSite(active(),true)');await until('paused page',()=>hits.includes('/ad-lib.js'));await delay(500)
 let p=await page('/page');ok('nothing hidden while paused',await p.js(shown('.byhost'))&&await p.js(shown('.generic-ad'))&&await p.js('window.saw'));await j('pauseSite(active(),false)');await delay(900)
 hits.length=0;await j('blockFully(false)');await until('basic page',()=>hits.includes('/ad-lib.js'));await until('tab ready',()=>j(`!active().loading&&active().title==='/page'`));p=await page('/page');ok('basic blocking runs no scriptlets',await p.js('window.saw===true'))
 await j('blockFully(true)');await until('full again',()=>j(`!active().loading&&active().title==='/page'&&living.has(state.active)`));await delay(900);p=await page('/page');ok('full blocking returns',await p.js('window.saw===false'),await p.js(`JSON.stringify([location.href,window.saw,document.adoptedStyleSheets.length,performance.now(),(()=>{try{return chrome.webview.hostObjects.sync.searchit[location.href]}catch(e){return String(e)}})()])`)+await j('state.full+JSON.stringify([...living])'))
}finally{clearTimeout(guard);await a.stop();rmSync(lists,{recursive:true,force:true})}
server.close();server.closeAllConnections()
if(failed)process.exit(1)
console.log('Ad blocking test passed');process.exit()
