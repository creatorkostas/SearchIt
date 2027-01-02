// Checks downloads, zoom, permissions, passwords, local files, bookmark folders and uBlock Origin in the desktop window.
import {createServer} from 'node:http';import {once} from 'node:events';import {mkdirSync,mkdtempSync,readFileSync,rmSync,writeFileSync,existsSync} from 'node:fs'
import {tmpdir} from 'node:os';import {join} from 'node:path';import {pathToFileURL} from 'node:url';import {setTimeout as delay} from 'node:timers/promises'
import {start,profileRoot} from './ui.mjs'
const exe=process.argv[2]||'target/debug/searchit.exe',hits=[],names=[]
const server=createServer((q,r)=>{
 hits.push(q.url)
 if(q.url.startsWith('/file')){
  const name=`searchit-test-${process.pid}-${q.url.slice(6)}.bin`;names.push(name)
  r.writeHead(200,{'content-type':'application/octet-stream','content-disposition':`attachment; filename="${name}"`,'content-length':300000});r.write(Buffer.alloc(100000))
  if(q.url.includes('slow')){const t=setTimeout(()=>r.end(Buffer.alloc(200000)),6000);r.on('close',()=>clearTimeout(t))}else r.end(Buffer.alloc(200000))
  return
 }
 r.setHeader('content-type','text/html');r.setHeader('cache-control','no-store')
 r.end(`<title>${q.url}</title><form><input id=a name=user autocomplete=username><input id=b name=pass type=password autocomplete=current-password></form><p class=zap>zap</p><img src="/only-ubo.jpg"><img src="/normal.jpg">`)
}).listen(0,'0.0.0.0');await once(server,'listening')
const port=server.address().port,u=`http://127.0.0.1:${port}/`,dir=mkdtempSync(join(tmpdir(),'searchit files ')),file=join(dir,'a #1 ü.html')
writeFileSync(file,'<title>Local page</title>')
let failed=false
const ok=(n,v,extra='')=>{if(!v){failed=true;console.error('FAIL',n,extra)}}
const until=async(name,f,n=80)=>{for(let i=0;i<n;i++){if(await f())return true;await delay(100)}ok(name,false);return false}
async function main(){
 const a=await start(exe,'featureTest',{args:[file,'--no-ubo']}),j=x=>a.shell.js(x)
 try{
  await until('file argument',()=>j(`active().title==='Local page'&&isFile(active().url)`))
  ok('path in address bar',await j(`urlFor(${JSON.stringify(file)})`)===pathToFileURL(file).href,await j(`urlFor(${JSON.stringify(file)})`))
  await j(`open('${u}one')`);await until('page',()=>j(`active().title==='/one'`))
  const page=await a.connect('native-default',t=>t.url.endsWith('/one'))
  // Zoom belongs to the site and returns after visiting another one.
  const base=await page.js('devicePixelRatio')
  await j('zoom(1);zoom(1)');await until('zoom in',async()=>Math.abs(await page.js('devicePixelRatio')/base-1.25)<.01)
  await j(`open('http://localhost:${port}/two')`);await until('zoom stays with its site',async()=>await page.js(`location.pathname`)==='/two'&&Math.abs(await page.js('devicePixelRatio')/base-1)<.01)
  await j(`open('${u}three')`);await until('zoom returns',async()=>await page.js(`location.pathname`)==='/three'&&Math.abs(await page.js('devicePixelRatio')/base-1.25)<.01)
  await j('zoom(0)')
  // Sound needs a click or a site permission.
  const sound=`new AudioContext().state`
  await j(`state.hidden['127.0.0.1']=['.zap'];sendHidden()`)
  await j(`open('${u}sound')`);await until('sound page',()=>j(`active().title==='/sound'&&!active().loading`));ok('sound blocked',await page.js(sound)==='suspended',await page.js(sound))
  ok('removed before any click',await page.js(`getComputedStyle(document.querySelector('.zap')).display`)==='none');await j('state.hidden={};sendHidden()')
  // Permissions
  await j('siteInfo()');await until('permission rows',()=>j(`panel.querySelectorAll('select').length===7`))
  await j(`(()=>{const e=panel.querySelector('select');e.value=1;e.onchange()})()`);await until('permission saved',()=>j(`sites.length===1&&sites[0][0]===2&&sites[0][2]===1`))
  ok('camera allowed',await page.js(`navigator.permissions.query({name:'camera'}).then(p=>p.state)`)==='granted')
  await j('allSites()');await until('permission list',()=>j(`panel.textContent.includes('Camera')`))
  await j(`(()=>{const e=panel.querySelector('select');e.value=0;e.onchange()})()`);await until('permission reset',()=>j(`sites.length===0`));await j('hide()')
  // Downloads, one of which outlives its tab
  await j(`open('${u}file/quick')`);await until('download',()=>j(`state.downloads[0]?.state==='done'`))
  const saved=await j('state.downloads[0].path');ok('file saved',existsSync(saved)&&readFileSync(saved).length===300000,saved)
  await j(`fresh('${u}file/slow')`);await until('download runs',()=>j(`state.downloads[0]?.state==='active'&&state.downloads[0].got>0`))
  await j('closeTab(state.active)');await j(`library('downloads')`);await until('rows',()=>j(`panel.querySelectorAll('[data-download]').length===2`))
  ok('passwords wait for downloads',await j(`(async()=>{send('forget',{container:'default',row:1});await new Promise(r=>setTimeout(r,300));return $('toast').textContent.includes('downloads finish')})()`))
  await until('download outlives tab',()=>j(`state.downloads[0].state==='done'&&state.downloads[0].got===300000`),120)
  await j(`fresh('${u}file/slow2')`);await until('second slow',()=>j(`state.downloads[0]?.state==='active'`))
  const act=x=>j(`send('transfer',{id:state.downloads[0].id,act:'${x}'})`)
  await act('pause');await until('paused',()=>j(`state.downloads[0].state==='paused'`));await act('cancel');await until('cancelled',()=>j(`state.downloads[0].state==='failed'`));await j('closeTab(state.active)')
  // Bookmark folders survive an export and an import
  await j(`state.bookmarks=[['Top','https://top.example/',''],['A & <b>"q"</b>','https://a.example/?x=1&y=2','Work / Deep']];window.html=exportBookmarks();window.was=JSON.stringify(state.bookmarks);state.bookmarks=[];merge({bookmarks:readBookmarks(html)})`)
  ok('bookmark round trip',await j('JSON.stringify(state.bookmarks.toSorted((a,b)=>b[1].localeCompare(a[1])))===was'),await j('JSON.stringify(state.bookmarks)'))
  await j(`library('bookmarks')`);ok('folder listed',await j(`panel.textContent.includes('Work')&&!panel.textContent.includes('a.example')`))
  await j(`refile('Work / Deep','Work')`);ok('folder removed',await j(`JSON.stringify(allFolders())`)==='["Work"]');await j('hide()')
  // Passwords: import through the native side, then fill, show and remove
  await j(`open('${u}login')`);await until('login page',()=>j(`active().title==='/login'`))
  const csv=join(dir,'p.csv');writeFileSync(csv,`name,url,username,password\nx,${u}login?a=1,kostas,"s3,cret-π"\nx,android://app,z,z\n`)
  if(exe.includes('debug')){
   await j(`send('pick',{what:'passwords',container:'default',test:${JSON.stringify(csv)}})`)
   await until('passwords imported',()=>j(`$('toast').textContent.includes('Added 1 passwords')`),150)
   await until('tabs return',()=>j(`living.has(state.active)&&active().title==='/login'&&!active().loading`))
   const p=await a.connect('native-default',t=>t.url.endsWith('/login'));await delay(800)
   for(const type of ['mousePressed','mouseReleased'])await p.cdp('Input.dispatchMouseEvent',{type,x:600,y:400,button:'left',clickCount:1})
   await until('password filled',async()=>await p.js(`a.value+b.value`)==='kostass3,cret-π')
   await j('logins()');await until('password listed',()=>j(`panel.textContent.includes('kostas')`))
   await j(`window.got=[];window.was=receive;receive=v=>{got.push(v);was(v)};send('reveal',{container:'default',row:1,test:false})`);await until('refused without confirmation',()=>j(`$('toast').textContent.includes('did not confirm')&&!JSON.stringify(got).includes('cret')`))
   await j(`send('reveal',{container:'default',row:1,test:true})`);await until('password copied once confirmed',()=>j(`$('toast').textContent==='Password copied'&&got.some(v=>v[0]==='copied'&&v[1]==='s3,cret-π')`))
   await j(`send('forget',{container:'default',row:1});send('logins',{container:'default'})`);await until('password removed',()=>j(`panel.textContent.includes('No saved passwords')`),120)
  }
  // Unused tabs sleep, except when they hold typed text
  await j(`open('${u}typed')`);await until('typed page',()=>j(`active().title==='/typed'&&!active().loading`))
  const form=await a.connect('native-default',t=>t.url.endsWith('/typed'))
  await form.js('a.focus()');await form.cdp('Input.insertText',{text:'half a letter'})
  await j(`window.typed=state.active;fresh('${u}plain')`);await until('plain page',()=>j(`active().title==='/plain'&&!active().loading`))
  await j(`window.plain=state.active;fresh('${u}last')`);await until('last page',()=>j(`active().title==='/last'&&!active().loading`))
  const asleep=n=>j(`!!state.tabs.find(t=>t.id===${n}).sleep`)
  await j('for(const t of state.tabs)if(t!==active())t.used=0;sleepUnused()')
  await until('plain tab sleeps',()=>asleep('plain'));await delay(300);ok('typed tab stays awake',!await asleep('typed'))
  // A hidden tab with typed text is paused, so it can only be emptied after it is shown again.
  await j(`window.last=state.active;select(typed)`);await until('typed text kept',async()=>await form.js('a.value')==='half a letter')
  await form.js(`a.value=''`);await j(`select(last);state.tabs.find(t=>t.id===typed).used=1;sleepUnused()`);await until('emptied tab sleeps',()=>asleep('typed'))
  // Restarted sessions keep the list
  await j('flush()');await delay(400)
 }finally{await a.stop()}
}
// A profile that used the extension moves to the built-in lists once, with its sign-ins, and can go back.
async function older(){
 const root=profileRoot('featureOlder');rmSync(root,{recursive:true,force:true});mkdirSync(root,{recursive:true});writeFileSync(join(root,'session.json'),'{"tabs":[],"extension":true}')
 const a=await start(exe,'featureOlder',{keep:true}),j=a.shell.js
 try{
  ok('older profile moves over',await j('!state.extension&&state.full&&state.site'),await j('JSON.stringify([state.extension,state.full,state.site])'))
  await j(`open('${u}moved')`);await until('page after the move',()=>j(`active().title==='/moved'&&!active().loading`));ok('sign-ins stay',!!await (await a.connect('site-default',t=>t.url.endsWith('/moved'))).js('document.title'))
  await j('protect(true)');await until('extension returns',()=>j(`state.extension&&active().ubo&&active().title==='/moved'`),200)
 }finally{await a.stop()}
}
async function ubo(){
 const a=await start(exe,'featureUbo',{args:['--ubo']}),j=x=>a.shell.js(x)
 try{
  await j(`open('${u}first')`);await until('uBlock page',()=>j(`active().title==='/first'&&active().ubo`),200)
  await j(`nav('ubo')`);await delay(1500)
  const page=await a.connect('site-default',t=>t.url.includes('dashboard.html'))
  // Only a finished wait applies this. A first run used to lose the wait when uBlock restarted itself.
  if(await page.js('chrome.extension.getBackgroundPage().µBlock.hiddenSettings.selfieDelayInSeconds')!==5)throw Error('uBlock was not awaited on its first run')
  const rules='/only-ubo.jpg$image\n127.0.0.1##.zap\n127.0.0.1##+js(set-constant, probe, true)'
  await page.js(`(async()=>{const s=m=>vAPI.messaging.send('dashboard',m);await s({what:'writeUserFilters',content:${JSON.stringify(rules)},enabled:true,trusted:true});await s({what:'reloadAllFilters'})})()`)
  await until('uBlock filters',async()=>{hits.length=0;await j(`open('${u}ubo')`);await delay(900);return hits.includes('/normal.jpg')&&!hits.includes('/only-ubo.jpg')&&await page.js(`window.probe===true&&getComputedStyle(document.querySelector('.zap')).display==='none'`)},20)
 }finally{await a.stop()}
}
try{await main();await older();await ubo()}catch(e){failed=true;console.error(e)}
server.close();server.closeAllConnections();rmSync(dir,{recursive:true,force:true})
const home=join(process.env.USERPROFILE,'Downloads');for(const n of names)for(const f of [n,n+'.crdownload'])rmSync(join(home,f),{force:true})
if(failed)process.exit(1)
console.log('Feature test passed');process.exit()
