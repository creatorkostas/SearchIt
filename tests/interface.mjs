// Drives the real interface with mouse and keyboard input through DevTools. Opens visible windows.
import {createServer} from 'node:http'
import {spawn} from 'node:child_process';import {setTimeout as delay} from 'node:timers/promises'
import {start} from './ui.mjs'
const exe=process.argv[2]||'target/debug/searchit.exe'
const srv=createServer((q,r)=>{r.setHeader('content-type','text/html');r.end(`<title>${q.url}</title><style>:root{color-scheme:light dark}</style><h1 id=h>${q.url}</h1><button onclick="document.documentElement.requestFullscreen()" style="position:absolute;left:0;top:100px;width:200px;height:60px">full</button><button onclick="window.w=open('/pop','x','width=400,height=300')" style="position:absolute;left:0;top:200px;width:200px;height:60px">pop</button>`)}).listen(0)
const u='http://127.0.0.1:'+srv.address().port
let failed=false
const a=await start(exe,'uiTest',{args:['--no-ubo']}),j=x=>a.shell.js(x),c=a.shell.cdp
const ok=(n,v)=>{if(!v){failed=true;console.error('FAIL',n)}}
const until=async(n,x,read=j)=>{for(let i=0;i<80;i++){if(await read(x))return;await delay(100)}ok(n,false)}
const key=async(k,code,vk,mod=0)=>{await c('Input.dispatchKeyEvent',{type:'rawKeyDown',key:k,code,windowsVirtualKeyCode:vk,modifiers:mod});await c('Input.dispatchKeyEvent',{type:'keyUp',key:k,code,windowsVirtualKeyCode:vk,modifiers:mod})}
const click=async(x,y,p=c,o={})=>{for(const type of ['mouseMoved','mousePressed','mouseReleased'])await p('Input.dispatchMouseEvent',{type,x,y,button:type==='mouseMoved'?'none':'left',clickCount:1,...o});await delay(250)}
const at=async(sel,...m)=>{const [x,y]=await j(`(()=>{const r=document.querySelector(${JSON.stringify(sel)}).getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`);await click(x,y)}
let b
try{
await at('#address');await c('Input.insertText',{text:u+'/one'});await delay(300);ok('suggest opens',await j(`suggesting()&&address.value.endsWith('/one')`))
const startTime=performance.now()
await key('Enter','Enter',13)
// The first native view may still be starting. Opening another tab before the
// first load completes also races the history entry used by the next step.
await until('navigated + docked',`active().title==='/one'&&!active().loading&&pill.offsetTop===7&&state.history[0]?.[1]===active().url`)
console.log('First navigation and history ready in ms',Math.round(performance.now()-startTime))
await at('#new');await c('Input.insertText',{text:'on'});await delay(300);ok('history suggestion',await j(`panel.querySelectorAll('.suggestion').length===1`))
await key('ArrowDown','ArrowDown',40);await key('Enter','Enter',13);await until('suggestion opened',`active().title==='/one'&&!active().loading&&local().length===2`)
await at('#menu');ok('menu',await j(`!panel.hidden`));await key('ArrowDown','ArrowDown',40);ok('menu keyboard',await j(`document.activeElement.innerText.startsWith('Command bar')`));await key('Escape','Escape',27);ok('esc closes',await j(`panel.hidden`))
await c('Emulation.setFocusEmulationEnabled',{enabled:true});await j(`window.asked=0;window.post=chrome.webview.postMessage.bind(chrome.webview);chrome.webview.postMessage=m=>{asked+=m.includes('"focus"');post(m)};0`);await at('#menu');ok('menu keeps the focus it has',await j(`!panel.hidden&&!asked`));await key('Escape','Escape',27);await c('Emulation.setFocusEmulationEnabled',{enabled:false})
await at('#star');ok('bookmark+toast',await j(`state.bookmarks.length===1&&!$('toast').hidden`))
const page=await a.connect('native-default',t=>t.url.endsWith('/one'))
await j(`open('${u}/two')`);await until('back enabled',`active().title==='/two'&&active().back&&!$('back').disabled`);await at('#back');await until('went back',`active().title==='/one'&&active().forward`)
await j(`state.theme='light';render()`);await delay(300)
const pages=await a.connect('native-default',t=>t.url.endsWith('/one'))
ok('theme reaches pages',await pages.js(`matchMedia('(prefers-color-scheme: light)').matches`))
await j(`for(const t of local())if(t!==active())closeTab(t.id)`);await delay(300)
const live=await a.connect('native-default',t=>t.url.endsWith('/one'))
await click(50,130,live.cdp,{});await delay(1200);ok('video fullscreen',await j(`full`));await live.js('document.exitFullscreen()');await delay(700);ok('fullscreen exit',await j(`!full`))
await click(50,230,live.cdp);await delay(1500);ok('popup keeps opener',await live.js(`!!window.w&&!window.w.closed`))
await live.js('window.w&&w.close()')
await live.cdp('Page.navigate',{url:'chrome://crash'}).catch(()=>{});live.cdp('Page.crash');await until('crash shown',`!!active().crashed&&!$('crash').hidden`)
await at('#revive');await until('revived',`!active().crashed&&!active().loading&&living.has(state.active)&&active().title.startsWith('/')`)
await j(`state.theme='auto';space('Work');state.layout='compact';render()`);await delay(500)
await j(`open('${u}/three')`);await delay(900)
await c('Input.dispatchMouseEvent',{type:'mouseMoved',x:3,y:300});await delay(300);ok('sidebar reveals',await j(`!$('side').hidden`));
await j(`ask('New workspace',s=>space(s),'Name, such as Work','Create')`);await delay(200);await j('hide()')
// persistence
await j(`flush()`);await delay(500);await a.stop()
b=await start(exe,'uiTest',{keep:true,args:[u+'/fromcli']})
await until('session restored + url argument',`state.spaces.includes('Work')&&state.bookmarks.length===1&&active().title==='/fromcli'`,b.shell.js)
const second=spawn(exe,['--profile','uiTest',u+'/second']);const code=await new Promise(r=>second.on('exit',r))
ok('second launch exits cleanly',code===0)
await until('second launch hands over',`active().title==='/second'`,b.shell.js)
await b.shell.js(`send('maximize')`);await delay(900);ok('maximized',await b.shell.js(`$('max').title==='Restore'`))
}finally{
 for(const app of [a,b])if(app&&app.child.exitCode===null&&app.child.signalCode===null)await app.stop()
 srv.close()
}
if(failed)process.exit(1)
console.log('Interface test passed')
process.exit()
