// Command bar, tab groups, archive, removed elements and video controls in the desktop window.
import {createServer} from 'node:http';import {once} from 'node:events';import {setTimeout as delay} from 'node:timers/promises'
import {start} from './ui.mjs'
const exe=process.argv[2]||'target/debug/searchit.exe'
let failed=false
const ok=(n,v,extra='')=>{if(!v){failed=true;console.error('FAIL',n,extra)}}
// The video is drawn by the page, so the test needs no media file.
const video=`<canvas width=320 height=180></canvas><video autoplay style="width:320px"></video><audio src="/a.wav"></audio><script>const c=document.querySelector('canvas'),x=c.getContext('2d');setInterval(()=>{x.fillStyle='hsl('+Date.now()/20%360+' 80% 50%)';x.fillRect(0,0,320,180)},40);const v=document.querySelector('video');v.srcObject=c.captureStream(25)</script>`
// Live streams have no speed, so that part uses ten seconds of silence.
const wav=Buffer.alloc(80044,128);wav.write('RIFF',0);wav.writeUInt32LE(80036,4);wav.write('WAVEfmt ',8);[[16,16,4],[1,20,2],[1,22,2],[8000,24,4],[8000,28,4],[1,32,2],[8,34,2],[80000,40,4]].forEach(([v,at,n])=>wav.writeUIntLE(v,at,n));wav.write('data',36)
const server=createServer((q,r)=>{if(q.url==='/a.wav'){r.setHeader('content-type','audio/wav');return r.end(wav)}r.setHeader('content-type','text/html');if(q.url==='/strict')r.setHeader('content-security-policy',"style-src 'none'");r.end(`<title>${q.url}</title><div id=top>Top</div><div class="ad big">Banner</div><p class=text>Text</p>${q.url==='/video'?video:''}`)}).listen(0,'127.0.0.1')
await once(server,'listening');const u=`http://127.0.0.1:${server.address().port}`
let a=await start(exe,'organizeTest',{args:['--no-ubo']}),j=a.shell.js
const until=async(n,x)=>{for(let i=0;i<80;i++){if(await j(x))return true;await delay(100)}ok(n,false,x);return false}
const key=async(p,k,code,vk,mod=0)=>{for(const type of ['rawKeyDown','keyUp'])await p.cdp('Input.dispatchKeyEvent',{type,key:k,code,windowsVirtualKeyCode:vk,modifiers:mod})}
const page=path=>a.connect('native-default',t=>t.url===u+path)
const load=async(path,how='fresh')=>{await j(`${how}('${u}${path}')`);await until('load '+path,`active().title==='${path}'&&!active().loading`)}
try{
 await load('/one','open');await load('/two');await load('/three')
 // Command bar
 await j(`receive(['key','K'])`);ok('command bar opens',await j(`!panel.hidden&&document.activeElement.placeholder.startsWith('Search tabs')`))
 await a.shell.cdp('Input.insertText',{text:'/one'});ok('finds a tab',await j(`panel.querySelector('.primary').textContent.includes('/one')`))
 await key(a.shell,'Enter','Enter',13);await until('goes to the tab',`active().title==='/one'&&local().length===3&&panel.hidden`)
 await j(`commandBar()`);await a.shell.cdp('Input.insertText',{text:'saved pass'});await key(a.shell,'Enter','Enter',13);ok('runs a command',await j(`panel.dataset.view==='logins'`));await j('hide()')
 await j(`commandBar()`);await a.shell.cdp('Input.insertText',{text:'zzqq'});ok('falls back to search',await j(`panel.querySelectorAll('.bar-list button').length===1&&panel.textContent.includes('Search')`))
 await key(a.shell,'Escape','Escape',27);ok('closes',await j(`panel.hidden`))
 // Groups
 await j(`join(local()[2],'Trip');join(local()[0],'Trip')`)
 const shape=()=>j(`[...$('tabs').children].map(r=>r.classList.contains('group')?'#'+r.innerText.replace(/\\s+/g,' ').trim():r.querySelector('.label').textContent).join()`)
 ok('grouped',await shape()==='/two,#Trip 2,/three,/one',await shape())
 await j(`document.querySelector('.group button').click()`);ok('folded keeps the open tab',await shape()==='/two,#Trip 2,/one',await shape())
 await j(`document.querySelector('.group button').click();state.layout='horizontal';render()`);ok('groups along the top',await j(`$('strip').children.length===4`));await j(`state.layout='vertical';render()`)
 // Archive: only sleeping tabs that are old and not pinned
 await j(`for(const t of local())if(t!==active())t.used=Date.now()-8*864e5;archiveUnused()`);ok('loaded tabs stay',await j(`local().length===3`))
 await j(`for(const t of local())if(t!==active())hibernate(t);local().find(t=>t.title==='/two').pin=true`)
 await until('sleep checks completed',`local().every(t=>t===active()||t.sleep)`)
 await j('archiveUnused()')
 ok('old tab archived',await j(`local().length===2&&state.archive.length===1&&state.archive[0][0]==='/three'`))
 await j(`library('archive')`);await j(`panel.querySelector('.entry button').click()`);await until('comes back in its group',`active().title==='/three'&&active().group==='Trip'&&!state.archive.length`)
 // Removing an element, also where the page forbids inline styles, and again after a reload
 for(const path of ['/one','/strict']){
  await load(path,'open');const p=await page(path);await j('zap()');await delay(400)
  const [x,y]=await p.js(`(()=>{const r=document.querySelector('.ad').getBoundingClientRect();return [r.x+20,r.y+5]})()`)
  await p.cdp('Input.dispatchMouseEvent',{type:'mouseMoved',x,y});for(const type of ['mousePressed','mouseReleased'])await p.cdp('Input.dispatchMouseEvent',{type,x,y,button:'left',clickCount:1})
  await until('removed on '+path,`$('toast').textContent.startsWith('Removed')`)
  const look=`getComputedStyle(document.querySelector('.ad')).display+getComputedStyle(document.querySelector('.text')).display`
  await delay(200);ok('hidden on '+path,await p.js(look)==='noneblock',await p.js(look)+await j('JSON.stringify(state.hidden)'))
  await p.cdp('Page.reload');await delay(800);ok('still hidden on '+path,await p.js(look)==='noneblock',await p.js(look))
  await j(`$('toast').querySelector('button').click()`);await delay(300);ok('undo on '+path,await p.js(look)==='blockblock'&&await j(`!Object.keys(state.hidden).length`),await p.js(look))
 }
 // Video
 await j('rate(2)');await until('no video here',`$('toast').textContent.startsWith('No video')`)
 await load('/video','open');const v=await page('/video');await delay(500)
 await j('rate(1.5)');await until('speed',`active().rate===1.5`);ok('speed applied',await v.js(`document.querySelector('audio').playbackRate`)===1.5)
 ok('speed for later sound',await v.js(`(async()=>{const e=document.createElement('audio');e.src='/a.wav';e.muted=true;document.body.append(e);await e.play();await new Promise(r=>setTimeout(r,100));const n=e.playbackRate;e.remove();return n})()`)===1.5)
 await v.cdp('Runtime.evaluate',{expression:`document.querySelector('video').play()`,awaitPromise:true,userGesture:true})
 await j(`active().audio=true;window.video=state.active;select(state.tabs.find(t=>t.title==='/two').id)`);await delay(900)
 ok('mini player opens',await v.js(`!!document.pictureInPictureElement`))
 await j('select(video)');await delay(600);ok('mini player closes',!await v.js(`!!document.pictureInPictureElement`))
 // Everything survives a restart
 await j(`state.folded={x:true};flush()`);await delay(500);await a.stop();await delay(1500)
 a=await start(exe,'organizeTest',{keep:true,args:['--no-ubo']});j=a.shell.js;ok('group kept',await j(`state.tabs.some(t=>t.group==='Trip')`))
}catch(e){failed=true;console.error(e)}finally{await a.stop();server.close();server.closeAllConnections()}
console.log(failed?'Organize test failed':'Organize test passed');process.exit(failed?1:0)
