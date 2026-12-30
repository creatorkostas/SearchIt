// Servo as the main engine, with WebView2 for what it cannot do.
import http from 'node:http';import assert from 'node:assert/strict';import {execFileSync} from 'node:child_process';import {setTimeout as delay} from 'node:timers/promises';import {existsSync,readFileSync} from 'node:fs';import {dirname,join,resolve} from 'node:path'
import {start,profileRoot} from './ui.mjs'
import {mkdirSync,writeFileSync,rmSync} from 'node:fs'
const exe=resolve(process.argv[2])
const mediaCycles=Number(process.argv.find(arg=>arg.startsWith('--media-cycles='))?.split('=')[1]??1)
assert(Number.isInteger(mediaCycles)&&mediaCycles>=1&&mediaCycles<=30,'Expected 1 to 30 media cycles')
if(!existsSync(join(dirname(exe),'searchit_servo.dll'))){console.log('skipped: run scripts/build-servo.ps1 first');process.exit(0)}
const asked=[],clicks=[],told=[],pendingScripts=new Set()
// Pages with media tell what they saw. The films show red, green, blue and yellow, a second each.
const watch=`const v=document.querySelector('video'),say=(...a)=>fetch('/said?'+a.join('-')),on=(t,n)=>new Promise(r=>t.addEventListener(n,r,{once:true}))
const color=()=>{const c=document.createElement('canvas').getContext('2d');c.drawImage(v,0,0,8,8);const [r,g,b]=c.getImageData(4,4,1,1).data;return r>150?g>150?'yellow':'red':g>100?'green':b>150?'blue':'none'}
const show=async(t,c)=>{const sought=on(v,'seeked');v.currentTime=t;await sought;for(let i=0;i<30&&color()!==c;i++)await new Promise(r=>setTimeout(r,50));return color()}
const get=async u=>(await fetch(u)).arrayBuffer()
const check=async()=>{
 const report=setTimeout(()=>say('late',v.currentTime,v.duration,v.paused,v.ended,v.readyState,v.seeking,v.getVideoPlaybackQuality().totalVideoFrames),6000)
 await v.play();while(v.currentTime<.5)await on(v,'timeupdate')
 v.pause();const colors=say(await show(.5,'red'),await show(2.5,'blue'))
 const ended=on(v,'ended');await v.play();await Promise.all([ended,colors]);clearTimeout(report);say('ended')
}
`
const pages={
 '/plain':'<h1>A plain page with enough text to read</h1><a href="/next">next</a>',
 '/next':'<h1>The next page with enough text to read</h1>',
 '/abort':`<h1>Stop a document with outstanding script requests</h1>
 <script async src="/late.js?async"></script><script defer src="/late.js?defer"></script>
 <script>
 const ordered=document.createElement('script');ordered.async=false;ordered.src='/late.js?ordered';document.head.append(ordered)
 setTimeout(()=>{window.stop();document.title='stopped'},500)
 </script><script src="/late.js?blocking"></script>`,
 '/popup':'<h1>This page opens another one by itself</h1><script>onload=()=>{const a=document.createElement("a");a.href="/opened";a.target="_blank";document.body.append(a);a.click()}</script>',
 '/opened':'<h1>A page that was opened in its own tab</h1>',
 '/video':'<h1>A page with a video in the middle</h1><video width=640 height=360 controls src=/broken.mp4></video>',
 '/film':`<h1>A page with a film</h1><video width=640 height=360 muted src=/plain.mp4></video><script>${watch}check()</script>`,
 '/stream':`<h1>A page that streams a film</h1><video width=640 height=360 muted></video><script>${watch}(async()=>{
  const m=new MediaSource;v.src=URL.createObjectURL(m);await on(m,'sourceopen')
  const buffers=[m.addSourceBuffer('video/mp4; codecs="avc1.42E01E"'),m.addSourceBuffer('audio/mp4; codecs="mp4a.40.2"')]
  for(const [i,file] of ['/picture.mp4','/sound.mp4'].entries()){buffers[i].appendBuffer(await get(file));await on(buffers[i],'updateend')}
  m.endOfStream();check()})()</script>`,
 // The first part of a stream arrives and the rest never does.
 '/stalled':`<h1>A page whose film gets stuck</h1><video width=640 height=360 muted></video><script>${watch}(async()=>{
  const m=new MediaSource;v.src=URL.createObjectURL(m);await on(m,'sourceopen');const b=m.addSourceBuffer('video/mp4; codecs="avc1.42E01E"')
  b.appendBuffer(await get('/picture.mp4'));await on(b,'updateend');v.ontimeupdate=()=>{if(v.currentTime>1)say('stuck')};v.onseeking=()=>say('from',v.currentTime);await v.play()})()</script>`,
 '/seen':'<h1>A page that notes whether anybody sees it</h1><script>const say=()=>fetch("/said?"+document.visibilityState);say();document.onvisibilitychange=say</script>',
 '/login':'<h1>Please sign in to go on</h1><form action="/signed" method="post"><input type=password autocomplete=current-password><button>Continue</button></form><script>setTimeout(()=>document.querySelector("button").click(),1800)</script>',
 '/signed':'<h1>Signed in without changing engines</h1>',
 '/empty':'<img hidden><iframe hidden></iframe>',
 // A silent moving picture is no reason to leave Servo, a click on a player is.
 '/clip':'<h1>A page with a silent clip as decoration</h1><video width=640 height=360 muted autoplay></video>',
 '/player':'<h1>A page with a player further down</h1><div style="height:3000px"></div><video width=640 height=360 muted src=/plain.mp4></video><script>const v=document.querySelector("video");addEventListener("click",()=>v.play());v.onended=()=>fetch("/said?clicked")</script>',
 '/failing':'<h1>A page with a broken player further down</h1><div style="height:3000px"></div><video width=640 height=360></video><script>addEventListener("click",()=>{const v=document.querySelector("video");v.src="/broken.mp4";v.play().catch(()=>{})})</script>',
 '/half':'<body style="margin:0;height:3000px" onclick="fetch(\'/clicked?\'+location.search.slice(1)+\'-\'+event.clientX+\'-\'+event.clientY+\'-\'+innerWidth)"><h1>One half of a split window</h1>',
}
const server=http.createServer((q,r)=>{
 const path=q.url.split('?')[0];asked.push([path,/Servo/.test(q.headers['user-agent'])?'servo':'web',q.headers.cookie||''])
 if(path==='/clicked')clicks.push(q.url.split('?')[1])
 if(path==='/said')told.push(q.url.split('?')[1])
 if(path==='/late.js'){
  pendingScripts.add(q.url.split('?')[1]) // The speculative parser can request a script twice.
  r.setHeader('content-type','text/javascript')
  setTimeout(()=>r.end("fetch('/said?discarded')"),1100);return
 }
 if(path==='/broken.mp4'){r.setHeader('content-type','video/mp4');r.end('This is not a film. '.repeat(500));return}
 if(path.endsWith('.mp4')){
  const film=readFileSync(join(import.meta.dirname,'media',path)),from=+/bytes=(\d+)-/.exec(q.headers.range)?.[1]||0
  r.setHeader('content-type','video/mp4');if(q.headers.range){r.statusCode=206;r.setHeader('content-range',`bytes ${from}-${film.length-1}/${film.length}`)}
  r.end(film.subarray(from));return
 }
 if(!(path in pages)){r.statusCode=404;r.end();return}
 r.setHeader('content-type','text/html;charset=utf-8');r.setHeader('set-cookie','seen=1;max-age=9999');r.end(`<!doctype html><title>${path.slice(1)}</title>${pages[path]}`)
}).listen(0)
const port=server.address().port
// Each case has its own host, because SearchIt remembers sites that need WebView2.
const at=(path,host='127.0.0.1')=>`http://${host}:${port}${path}`
const until=async(what,test)=>{for(let i=0;i<150;i++){if(await test())return;await delay(100)}throw Error('Timed out: '+what)}
const by=(path,engine)=>asked.some(a=>a[0]===path&&a[1]===engine)
const profile='servo-test-'+process.pid
rmSync(profileRoot(profile),{recursive:true,force:true})
mkdirSync(profileRoot(profile),{recursive:true})
writeFileSync(join(profileRoot(profile),'session.json'),JSON.stringify({
 webSites:['accounts.google.com','youtube.com','music.youtube.com','notyoutube.com']
}))
const {shell,child,stop}=await start(exe,profile,{keep:true})
const open=url=>shell.js(`fresh(${JSON.stringify(url)})`)
const tab=()=>shell.js('({url:active().url,title:active().title,servo:!!active().servo,back:!!active().back,loading:!!active().loading,n:state.tabs.length})')
const forget=()=>shell.js('state.webSites=[];0')
const acceptSwitch=async()=>{
 await until('an optional WebView2 offer',()=>shell.js("!$('toast').hidden&&$('toast').querySelector('button')?.textContent==='Open in WebView2'"))
 assert((await tab()).servo,'no automatic switch')
 await shell.js("$('toast').querySelector('button').click()")
}
const helpers=()=>execFileSync('powershell',['-NoProfile','-Command',`(Get-CimInstance Win32_Process -Filter "Name='searchit.exe' AND CommandLine LIKE '%--servo-renderer %' and ParentProcessId=${child.pid}").ProcessId -join ' '`],{encoding:'utf8'}).trim().split(' ').filter(Boolean)
// Clicks inside the window of Servo without moving the user's mouse. x counts from its left side.
const click=(x,y)=>execFileSync('powershell',['-NoProfile','-Command',`Add-Type 'using System;using System.Text;using System.Runtime.InteropServices;public class W{
public delegate bool F(IntPtr h,IntPtr l);[DllImport("user32.dll")]public static extern bool EnumChildWindows(IntPtr h,F f,IntPtr l);[DllImport("user32.dll")]public static extern uint GetWindowThreadProcessId(IntPtr h,out uint p);[DllImport("user32.dll")]public static extern bool PostMessage(IntPtr h,uint m,IntPtr w,IntPtr l);
public static void Click(IntPtr top,uint want,int x,int y){EnumChildWindows(top,(h,l)=>{uint p;GetWindowThreadProcessId(h,out p);if(p==want){var at=(IntPtr)(y<<16|x);PostMessage(h,0x200,IntPtr.Zero,at);PostMessage(h,0x201,(IntPtr)1,at);PostMessage(h,0x202,IntPtr.Zero,at);return false;}return true;},IntPtr.Zero);}}'
[W]::Click((Get-Process -Id ${child.pid}).MainWindowHandle,${helpers()[0]},${x},${y})`])
try{
 // WebView2 stays the engine until the user chooses.
 await open(at('/plain'));await until('the first page',()=>by('/plain','web'));assert(!by('/plain','servo'));assert.equal(helpers().length,0)
 // An empty tab gets Servo ready where nobody sees it, and WebView2 ends it again.
 const seen=()=>execFileSync('powershell',['-NoProfile','-Command',`Add-Type 'using System;using System.Runtime.InteropServices;public class S{public delegate bool F(IntPtr h,IntPtr l);[DllImport("user32.dll")]public static extern bool EnumChildWindows(IntPtr h,F f,IntPtr l);[DllImport("user32.dll")]public static extern uint GetWindowThreadProcessId(IntPtr h,out uint p);[DllImport("user32.dll")]public static extern bool IsWindowVisible(IntPtr h);
public static string Look(IntPtr top,uint want){int all=0,shown=0;EnumChildWindows(top,(h,l)=>{uint p;GetWindowThreadProcessId(h,out p);if(p==want){all++;if(IsWindowVisible(h))shown++;}return true;},IntPtr.Zero);return all+" "+shown;}}'
[S]::Look((Get-Process -Id ${child.pid}).MainWindowHandle,${helpers()[0]})`],{encoding:'utf8'}).trim().split(' ').map(Number)
 await shell.js('fresh()');await delay(500);assert.equal(helpers().length,0,'no Servo for WebView2')
 await shell.js(`chooseEngine('servo')`);await until('Servo to get ready',()=>helpers().length===1);await delay(1500)
 for(const [url,servo] of [
  ['https://accounts.google.com/v3/signin/identifier',true],
  ['https://ACCOUNTS.GOOGLE.COM./ServiceLogin',true],
  ['https://accounts.google.com.example.org/',true],
  ['https://www.youtube.com/signin?next=%2F',true],
  ['https://studio.youtube.com/',true],
  ['https://www.youtube.com/watch?v=abc',true],
  ['https://music.youtube.com/signin',true],
  ['https://notyoutube.com/signin',false]
 ])assert.equal(await shell.js(`wantsServo({url:${JSON.stringify(url)}})`),servo,url)
 assert.deepEqual(await shell.js('state.webSites'),['notyoutube.com'])
 await forget()
 const [all,shown]=seen();assert(all>=1,'its window is there');assert.equal(shown,0,'nobody sees it')
 await shell.js(`chooseEngine('web')`);await until('Servo to end',()=>helpers().length===0)
 // A program that dies while it waits does no harm.
 await shell.js(`chooseEngine('servo')`);await until('Servo once more',()=>helpers().length===1);await delay(800);process.kill(+helpers()[0]);await until('its end',()=>helpers().length===0)
 await shell.js(`select(state.tabs.find(t=>t.url).id)`)
 await until('Servo to load the page',()=>by('/plain','servo'))
 await until('its title',async()=>{const t=await tab();return t.title==='plain'&&t.servo&&!t.loading})
 await shell.js(`open(${JSON.stringify(at('/next'))})`)
 await until('back to work',async()=>{const t=await tab();return t.title==='next'&&t.back})
 await shell.js(`nav('back')`);await until('the page before',async()=>(await tab()).title==='plain')
 await open(at('/abort'));await until('four pending scripts',()=>pendingScripts.size===4)
 await until('the stopped document',async()=>(await tab()).title==='stopped')
 await delay(900);assert(!told.includes('discarded'));assert((await tab()).servo)
 await shell.js(`open(${JSON.stringify(at('/next'))})`)
 await until('navigation after cancellation',async()=>{const t=await tab();return t.title==='next'&&t.servo})
 const n=(await tab()).n
 await open(at('/popup'));await until('a new tab',async()=>{const t=await tab();return t.title==='opened'&&t.servo&&t.n===n+2})
 assert(!by('/opened','web'))
 await open(at('/login'));await until('a form submission in Servo',()=>by('/signed','servo'))
 assert(!by('/login','web')&&!by('/signed','web'));assert((await tab()).servo)
 for(const [path,why] of [['/video','video'],['/empty','blank']]){
  await forget();await open(at(path));await acceptSwitch();await until('WebView2 for '+why,()=>by(path,'web'));assert(by(path,'servo'))
  await until('its tab',async()=>!(await tab()).servo)
  assert.deepEqual(await shell.js('state.webSites'),[],why)
 }
 await forget();await open(at('/clip'));await until('the clip page',()=>by('/clip','servo'));await delay(2500);assert((await tab()).servo,'a silent clip stays')
 await open(at('/player'));await until('the player page',async()=>(await tab()).title==='player'&&!(await tab()).loading);await delay(1500);assert((await tab()).servo,'a player further down stays')
 click(200,200);await until('the player to play',()=>told.includes('clicked'));assert(!by('/player','web'))
 await open(at('/failing'));await until('the broken player',async()=>(await tab()).title==='failing'&&!(await tab()).loading);await delay(1500);assert((await tab()).servo)
 click(200,200);await acceptSwitch();await until('WebView2 for a broken film',()=>by('/failing','web'))
 // A film that gets stuck goes on in WebView2, for this tab only.
 await forget();await open(at('/stalled'));await until('the film to run out',()=>told.includes('stuck'));assert(!by('/stalled','web'))
 await acceptSwitch();for(let i=0;i<20&&!by('/stalled','web');i++)await delay(1000);assert(by('/stalled','web'));assert.deepEqual(await shell.js('state.webSites'),[])
 await until('the film to go on from there',()=>told.some(t=>t.startsWith('from-')&&+t.slice(5)>1))
 // Servo plays files and streams, and can seek in them.
 for(let cycle=1;cycle<=mediaCycles;cycle++){
  for(const path of ['/film','/stream']){
   await forget();told.length=0;await open(at(path))
   try{await until(path+' to end',()=>told.includes('ended'))}
   catch(error){console.error({cycle,path,tab:await tab(),events:told});throw error}
   assert(told.includes('red-blue'),path+told);assert(!by(path,'web'))
  }
 }
 // A page knows whether its tab is in front.
 await forget();told.length=0;await open(at('/seen'));await until('a page in front',()=>told.join()==='visible');const watched=await shell.js('active().id')
 await open(at('/plain'));await until('a page behind',()=>told.join()==='visible,hidden')
 await shell.js(`select(${watched})`);await until('the page in front again',()=>told.join()==='visible,hidden,visible')
 // Two pages of one program side by side, each with its own size and its own clicks.
 await forget();await open(at('/half?left'));await until('left',async()=>(await tab()).title==='half');const left=await shell.js('active().id')
 await open(at('/half?right'));await until('right',async()=>{const t=await tab();return t.title==='half'&&t.url.includes('right')})
 await shell.js(`addPane(state.tabs.find(t=>t.id===${left}))`);await delay(1200)
 const scale=await shell.js('devicePixelRatio')
 click(60,300);await until('the first click',()=>clicks.length===1);click(Math.round(await shell.js('innerWidth')*.6*scale),300);await until('the second click',()=>clicks.length===2)
 const [one,two]=clicks.map(c=>c.split('-'));assert.notEqual(one[0],two[0]);assert.equal(one[3],two[3],'halves have one size')
 assert(Math.abs(one[1]*scale-60)<2&&+two[1]<+two[3],clicks.join(' '))
 await shell.js('split()')
 // A remembered site skips Servo, until the user wants it back.
 asked.length=0;await shell.js("state.webSites=['127.0.0.1'];0");await open(at('/next'));await until('WebView2 again',()=>by('/next','web'));assert(!by('/next','servo'))
 await shell.js('useServo(active())');await until('Servo again',()=>by('/next','servo'))
 // Clearing the cookies reaches Servo too.
 await shell.js(`nav('reload')`);await until('a cookie',()=>asked.some(a=>a[1]==='servo'&&a[2]))
 await shell.js('clearData(0,{history:false,cache:true,cookies:true})');await delay(1500);asked.length=0
 await shell.js(`nav('reload')`);await until('a reload',()=>by('/next','servo'));assert.equal(asked.find(a=>a[0]==='/next')[2],'')
 // SearchIt survives the end of the Servo program.
 const [pid]=helpers();assert(pid);process.kill(+pid);await until('a crash with a reload option',()=>shell.js('active().crashed'))
 assert(!by('/next','web'));asked.length=0;await shell.js("$('revive').click()");await until('reload in Servo',()=>by('/next','servo'))
 assert.equal((await tab()).title,'next')
 await forget();await open(at('/plain'));await until('a new Servo',async()=>helpers().length===1)
 // Closing every page keeps Servo ready, and the next page has the size of its place.
 await shell.js('for(const t of [...state.tabs])closeTab(t.id);0');await delay(1200);assert.equal(helpers().length,1)
 clicks.length=0;await open(at('/half?after'));await until('a page after all closed',async()=>(await tab()).title==='half');await delay(800);click(50,250)
 await until('its click',()=>clicks.length===1);const width=await shell.js('innerWidth-(mode()==="vertical"?248:16)');assert(Math.abs(+clicks[0].split('-')[3]-width)<20,clicks[0]+' in '+width)
 console.log('ok: servo')
}finally{await stop();server.close()}
await delay(3000);const left=execFileSync('powershell',['-NoProfile','-Command',`@(Get-CimInstance Win32_Process -Filter "Name='searchit.exe' AND CommandLine LIKE '%--servo-renderer %' AND ParentProcessId=${child.pid}").Count`],{encoding:'utf8'}).trim()
if(left!=='0'&&left!=='')console.log('note: Servo programs still running:',left)
process.exit()
