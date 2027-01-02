// An extension popup must act on the page behind it, and go away when it closes itself.
import {createServer} from 'node:http';import {once} from 'node:events';import {cpSync,mkdtempSync,rmSync,writeFileSync} from 'node:fs';import {tmpdir} from 'node:os';import {join} from 'node:path'
import {createHash,generateKeyPairSync} from 'node:crypto';import {setTimeout as delay} from 'node:timers/promises'
import {start,profileRoot} from './ui.mjs'
const key=generateKeyPairSync('rsa',{modulusLength:2048}).publicKey.export({type:'spki',format:'der'})
const id=createHash('sha256').update(key).digest('hex').slice(0,32).replace(/./g,c=>String.fromCharCode(97+parseInt(c,16)))
const ext=mkdtempSync(join(tmpdir(),'searchit-popup-'))
writeFileSync(join(ext,'manifest.json'),JSON.stringify({manifest_version:3,name:'Popup test',version:'1',key:key.toString('base64'),permissions:['tabs','scripting'],host_permissions:['<all_urls>'],action:{default_popup:'popup.html'}}))
writeFileSync(join(ext,'popup.html'),'<title>Popup</title>')
const server=createServer((q,r)=>{r.setHeader('content-type','text/html');r.end(`<title>${q.url}</title><input id=a>`)}).listen(0,'127.0.0.1');await once(server,'listening')
const u=`http://127.0.0.1:${server.address().port}/`
let failed=false
const ok=(n,v,extra='')=>{if(!v){failed=true;console.error('FAIL',n,extra)}}
const a=await start(process.argv[2]||'target/debug/searchit.exe','extensionPopup',{args:['--no-ubo'],flags:`--load-extension="${ext}" --disable-features=DisableLoadExtensionCommandLineSwitch,msWebOOUI,msPdfOOUI`}),j=x=>a.shell.js(x)
const until=async(name,f)=>{for(let i=0;i<80;i++){if(await f())return;await delay(100)}ok(name,false)}
const popup=async()=>{
 await j(`glance('chrome-extension://${id}/popup.html',true)`)
 const p=await a.connect('native-default',t=>t.url.startsWith(`chrome-extension://${id}/`))
 await until('popup ready',()=>p.js(`document.readyState==='complete'&&!!chrome.tabs`));return p
}
const tabs=p=>p.js(`Promise.all([chrome.tabs.query({active:true,currentWindow:true}),new Promise(r=>chrome.tabs.query({active:true,windowId:chrome.windows.WINDOW_ID_CURRENT},r)),chrome.tabs.query({active:true,lastFocusedWindow:true})]).then(a=>a.map(t=>t.map(t=>new URL(t.url).pathname+new URL(t.url).hash).join()).join(' '))`)
const close=async p=>{p.js('window.close()');await until('popup closes itself',()=>j('!peek'))}
try{
 cpSync(ext,join(profileRoot('extensionPopup'),'native-default','store-extensions',id),{recursive:true})
 await j(`open('${u}same')`);await until('first page',()=>j(`active().title==='/same'`));const first=await j('active().id')
 for(const path of ['same','other']){await j(`fresh('${u}${path}')`);await until(path,()=>j(`active().title==='/${path}'&&!active().loading`))}
 const other=await j('active().id')
 let p=await popup();ok('current page',await tabs(p)==='/other /other /other',await tabs(p))
 await p.js(`chrome.tabs.query({active:true,currentWindow:true}).then(([t])=>chrome.scripting.executeScript({target:{tabId:t.id},func:()=>{document.querySelector('#a').value='filled';document.title='filled'}}))`)
 await until('fills the page behind',()=>j(`tabById(${other}).title==='filled'`))
 ok('every active page is still listed',await p.js(`chrome.tabs.query({active:true}).then(t=>t.length)`)>1)
 await close(p)
 // Two tabs share this address. Only the one in view may be filled.
 await j(`select(${first})`);await delay(300)
 p=await popup();await p.js(`chrome.tabs.query({active:true,currentWindow:true}).then(([t])=>chrome.scripting.executeScript({target:{tabId:t.id},func:()=>{document.title='first'}}))`)
 await until('same address, right tab',()=>j(`tabById(${first}).title==='first'`))
 await close(p)
}catch(e){failed=true;console.error(e)}finally{await a.stop();server.close();rmSync(ext,{recursive:true,force:true})}
if(failed)process.exit(1)
console.log('Extension popups act on the page behind them')
