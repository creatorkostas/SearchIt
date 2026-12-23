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
const until=async(n,x)=>{for(let i=0;i<80;i++){if(await j(x))return;await delay(100)}ok(n,false)}
const key=async(k,code,vk,mod=0)=>{await c('Input.dispatchKeyEvent',{type:'rawKeyDown',key:k,code,windowsVirtualKeyCode:vk,modifiers:mod});await c('Input.dispatchKeyEvent',{type:'keyUp',key:k,code,windowsVirtualKeyCode:vk,modifiers:mod})}
const click=async(x,y,p=c,o={})=>{for(const type of ['mouseMoved','mousePressed','mouseReleased'])await p('Input.dispatchMouseEvent',{type,x,y,button:type==='mouseMoved'?'none':'left',clickCount:1,...o});await delay(250)}
const at=async(sel,...m)=>{const [x,y]=await j(`(()=>{const r=document.querySelector(${JSON.stringify(sel)}).getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`);await click(x,y)}
await at('#address');await c('Input.insertText',{text:u+'/one'});await delay(300);ok('suggest opens',await j(`suggesting()&&address.value.endsWith('/one')`));await key('Enter','Enter',13);await delay(1500)
ok('navigated + docked',await j(`active().title==='/one'&&pill.offsetTop===7`))
await at('#new');await c('Input.insertText',{text:'on'});await delay(300);ok('history suggestion',await j(`panel.querySelectorAll('.suggestion').length===1`))
await key('ArrowDown','ArrowDown',40);await key('Enter','Enter',13);await delay(1200);ok('suggestion opened',await j(`active().title==='/one'&&local().length===2`))
await at('#menu');ok('menu',await j(`!panel.hidden`));await key('ArrowDown','ArrowDown',40);ok('menu keyboard',await j(`document.activeElement.innerText.startsWith('Command bar')`));await key('Escape','Escape',27);ok('esc closes',await j(`panel.hidden`))
await c('Emulation.setFocusEmulationEnabled',{enabled:true});await j(`window.asked=0;window.post=chrome.webview.postMessage.bind(chrome.webview);chrome.webview.postMessage=m=>{asked+=m.includes('"focus"');post(m)};0`);await at('#menu');ok('menu keeps the focus it has',await j(`!panel.hidden&&!asked`));await key('Escape','Escape',27);await c('Emulation.setFocusEmulationEnabled',{enabled:false})
await at('#star');ok('bookmark+toast',await j(`state.bookmarks.length===1&&!$('toast').hidden`))
const page=await a.connect('native-default',t=>t.url.endsWith('/one'))
await j(`open('${u}/two')`);await delay(900);ok('back enabled',await j(`active().back&&!$('back').disabled`));await at('#back');await delay(700);ok('went back',await j(`active().title==='/one'&&active().forward`))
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
const b=await start(exe,'uiTest',{keep:true,args:[u+'/fromcli']});await delay(1500)
ok('session restored + url argument',await b.shell.js(`state.spaces.includes('Work')&&state.bookmarks.length===1&&active().title==='/fromcli'`))
const second=spawn(exe,['--profile','uiTest',u+'/second']);const code=await new Promise(r=>second.on('exit',r));await delay(1500)
ok('second launch hands over',code===0&&await b.shell.js(`active().title==='/second'`))
await b.shell.js(`send('maximize')`);await delay(900);ok('maximized',await b.shell.js(`$('max').title==='Restore'`))
await b.stop();srv.close()
if(failed)process.exit(1)
console.log('Interface test passed')
process.exit()
