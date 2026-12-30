// Run against a debug desktop build with the matching Servo helper.
import assert from 'node:assert/strict'
import {once} from 'node:events'
import {readFileSync,mkdtempSync,rmSync} from 'node:fs'
import {tmpdir} from 'node:os'
import {join} from 'node:path'
import {createServer} from 'node:http'
import {setTimeout as delay} from 'node:timers/promises'
import {start} from './ui.mjs'
import {inspectWindow} from './servo-window.mjs'

const movie=readFileSync(new URL('./media/plain.mp4',import.meta.url))
const root=mkdtempSync(join(tmpdir(),'searchit-tools-'))
process.env.LOCALAPPDATA=root
const pages=[]
let clicked=false
const server=createServer((req,res)=>{
 if(req.url==='/clicked'){clicked=true;return res.end()}
 if(req.url==='/film.mp4'){
  const start=+(req.headers.range?.match(/bytes=(\d+)/)?.[1]||0)
  res.writeHead(req.headers.range?206:200,{'content-type':'video/mp4','accept-ranges':'bytes',
   ...(req.headers.range?{'content-range':'bytes '+start+'-'+(movie.length-1)+'/'+movie.length}:{})})
  return res.end(movie.subarray(start))
 }
 if(req.url==='/favicon.ico')return res.end()
 pages.push([req.url,req.headers['user-agent']])
 res.setHeader('content-type','text/html;charset=utf-8')
 if(req.url==='/prompt')return res.end(`<!doctype html><title>Prompt</title>
 <p>Asking a question from the page</p><script>document.title=prompt('Your answer','initial')||'Cancelled'</script>`)
 if(req.url==='/form')return res.end(`<!doctype html><title>Recording</title>
 <style>body{margin:0}input,button{display:block;width:240px;height:80px;box-sizing:border-box}</style>
 <input aria-label="Dish"><input type=password aria-label="Password"><button>Order</button>
 <script>setInterval(()=>{document.querySelector('button').click();console.debug('searchit:record {"action":"open"}')},300)</script>`)
 if(req.url==='/movie')return res.end(`<!doctype html><title>Film</title><video src="/film.mp4" loop width=320></video>
 <script>const v=document.querySelector('video');v.volume=.01;v.play().catch(()=>{});v.onratechange=()=>document.title='Speed '+v.playbackRate</script>`)
 res.end(`<!doctype html><title>Tools</title><style>body{margin:0}#banner{display:block;width:240px;height:120px}</style>
 <button id="banner" onclick="fetch('/clicked')">Remove me</button>
 <article><h1>Test article</h1><p>Needle one, then needle two.</p><p hidden>needle</p>
 ${'<p>A long passage describes a winter walk on the hill above the harbour and the waves breaking over the pier.</p>'.repeat(7)}
 </article><script>
 console.debug('searchit:zap 1 "#banner"')
 console.log('fixture message')
 setInterval(()=>{
   const reader=document[Symbol.for('searchit.reader')]
   document.title=reader?'Reader '+reader.text.innerText.length:window.__searchitZap?'Picking':document.querySelector('#banner').offsetHeight?'Tools':'Hidden'
 },100)
 </script>`)
}).listen(0,'127.0.0.1')
await once(server,'listening')
const origin='http://127.0.0.1:'+server.address().port
let app
try{
 app=await start(process.argv[2]||'target/debug/searchit.exe','servo-tools-'+process.pid,{args:['--no-ubo']})
 const {js}=app.shell
 const until=async expr=>{
  for(let n=0;n<100;n++){if(await js(expr))return;await delay(80)}
  throw Error('Timed out waiting for '+expr+' '+JSON.stringify(await js(`[active(),state.hidden,$('toast').textContent,panel.textContent.slice(0,200)]`)))
 }
 const open=async(path='/')=>{
  await js(`fresh('${origin}${path}')`)
  await until(`active().servo&&!active().loading&&!!active().title`)
 }
 await js(`chooseEngine('servo');state.paused=['127.0.0.1'];sendPaused()`)
 await open()
 await until("active().title==='Tools'")
 const first=await js('active().id')
 const click=()=>inspectWindow(app.child.pid,'[Motion]::Click($h,70,55); "true"')
 await js('zap()');await click()
 await until("active().title==='Hidden'")
 assert.equal(clicked,false)
 assert.deepEqual(await js('state.hidden'),{'127.0.0.1':['#banner']})
 await js("$('toast').querySelector('button').click()")
 await until("active().title==='Tools'")
 await js('zap()');await until("active().title==='Picking'")
 await inspectWindow(app.child.pid,`[void][Motion]::PostMessage($h,256,[IntPtr]27,[IntPtr]1)
 [void][Motion]::PostMessage($h,257,[IntPtr]27,[IntPtr]1); "true"`)
 await until("active().title==='Tools'")
 assert.deepEqual(await js('state.hidden'),{})
 await js('zap()');await click();await until("active().title==='Hidden'")
 await js("nav('reload')");await delay(600);await until("!active().loading&&active().title==='Hidden'")
 await open('/second');await until("active().title==='Hidden'")
 await js("$('site').click()")
 await until(`[...panel.querySelectorAll('button')].some(b=>b.textContent==='Show 1 again')`)
 await js(`[...panel.querySelectorAll('button')].find(b=>b.textContent==='Show 1 again').click();hide()`)
 await until("active().title==='Tools'")
 await js('select('+first+')');await until("active().title==='Tools'")
 console.log('Remove, undo, Escape, reload and restore across tabs passed')
 await js(`find();const q=panel.querySelector('input');q.value='needle';q.oninput()`)
 await until("panel.textContent.includes('1 of 2')")
 await js(`panel.querySelector('[title="Next match"]').click()`)
 await until("panel.textContent.includes('2 of 2')")
 await js(`panel.querySelector('[title="Next match"]').click()`)
 await until("panel.textContent.includes('1 of 2')")
 await js(`panel.querySelector('[title="Close find"]').click();reader()`)
 await until("/^Reader [5-9][0-9][0-9]/.test(active().title)")
 await js(`nav('tools')`);await until("panel.querySelector('pre').textContent.includes('Test article')")
 await js(`panel.querySelector('input').value="document[Symbol.for('searchit.reader')].close()";panel.querySelector('.soft').click()`)
 await until("active().title==='Tools'")
 await js(`hide();window.print=()=>{window.printed=$('printPage').innerText;window.dispatchEvent(new Event('afterprint'))};print()`)
 await until("window.printed?.includes('Test article')")
 assert.equal(await js("!!$('printPage')"),false)
 console.log('Find, reader, inspector and print snapshot passed')
 await js("window.prompt=(question,initial)=>question.endsWith('Your answer')&&initial==='initial'?'Answered':null")
 await open('/prompt');await until("active().title==='Answered'")
 console.log('Page prompt and default value passed')
 await open('/movie')
 await js('rate(1.5)')
 await until("active().rate===1.5&&active().title==='Speed 1.5'")
 await until('active().audio')
 await js("nav('mute')");await until("active().muted&&!active().audio")
 await js("nav('mute')");await until("!active().muted&&active().audio")
 const picture=()=>inspectWindow(app.child.pid,`[bool]((Get-Process -Id $renderer.ProcessId).MainWindowTitle -like '*Picture in picture*') | ConvertTo-Json`)
 const film=await js('active().id')
 await js('select('+first+')');await delay(300);assert(await picture(),'automatic mini player')
 // Sample only the test player's own client area. The movie changes colour
 // once a second. A window with no frames must not pass this check.
 const colors=await inspectWindow(app.child.pid,`
 Add-Type 'using System;using System.Runtime.InteropServices;public class Film {
 [DllImport("user32.dll")]public static extern IntPtr GetDC(IntPtr h);
 [DllImport("user32.dll")]public static extern int ReleaseDC(IntPtr h,IntPtr dc);
 [DllImport("gdi32.dll")]public static extern uint GetPixel(IntPtr dc,int x,int y);}'
 $player=(Get-Process -Id $renderer.ProcessId).MainWindowHandle
 $r=New-Object Motion+Rect
 [void][Motion]::GetWindowRect($player,[ref]$r)
 $dc=[Film]::GetDC($player)
 try{
  $samples=for($n=0;$n -lt 12;$n++){
   [Film]::GetPixel($dc,($r.R-$r.L)/2,($r.B-$r.T)/2)
   Start-Sleep -Milliseconds 120
  }
  $samples | ConvertTo-Json -Compress
 }finally{[void][Film]::ReleaseDC($player,$dc)}`)
 assert(new Set(colors.map(c=>(c&128)+((c>>8)&64)+((c>>16)&32))).size>1,'moving picture '+colors)
 await js('select('+film+')');await delay(300);assert(!await picture(),'returned to tab')
 await js("nav('pip')");await delay(300);assert(await picture(),'picture window opened')
 await js("nav('pip')");await delay(300);assert(!await picture(),'picture window closed')
 console.log('Speed, audio, tab mute, picture in picture and mini player passed')
 await open('/form')
 await js('record()');await delay(650)
 assert.equal(await js('recording.steps'),1,'scripted clicks are ignored')
 const scale=await js('devicePixelRatio')
 const type=(y,key)=>inspectWindow(app.child.pid,`
 [Motion]::Click($h,50,${Math.round(y*scale)})
 Start-Sleep -Milliseconds 100
 [void][Motion]::PostMessage($h,256,[IntPtr]${key},[IntPtr]1)
 [void][Motion]::PostMessage($h,258,[IntPtr]${key+32},[IntPtr]1)
 [void][Motion]::PostMessage($h,257,[IntPtr]${key},[IntPtr]1)
 "true"`)
 await type(40,65);await until('recording.steps===2')
 await type(120,66);await until("recording.steps===3&&$('toast').textContent.startsWith('Passwords')")
 await inspectWindow(app.child.pid,`[Motion]::Click($h,50,${Math.round(200*scale)}); "true"`)
 await until("recording.steps===4")
 await js("send('record-save',{name:'Local recording'})")
 await until("!recording&&tasks.some(t=>t.name==='Local recording')")
 const steps=await js("tasks.find(t=>t.name==='Local recording').steps")
 assert.deepEqual(steps.map(s=>[s.action,s.name||'',s.text||'']),[['open','',''],['fill','Dish','a'],['fill','Password',''],['click','Order','']])
 assert(steps[2].secret)
 assert(pages.every(([,ua])=>ua.includes('Servo')),JSON.stringify(pages))
 console.log('Trusted task recording and password omission passed')
 await js(`select(${first});state.hidden['127.0.0.1']=['#banner'];sendHidden()`)
 await until("active().title==='Hidden'")
 await js("useWeb(active(),active().url,false)")
 await until("!active().servo&&!active().loading")
 const web=await app.connect('native-default',t=>t.url===origin+'/')
 for(let n=0;n<100&&!await web.js("document.readyState==='complete'&&document.title==='Hidden'");n++)await delay(80)
 assert.equal(await web.js("document.querySelector('#banner')?.offsetHeight"),0,await web.js("document.body?.innerText.slice(0,200)"))
 await js("delete state.hidden['127.0.0.1'];sendHidden()")
 await until("active().title==='Tools'")
 console.log('Shared removals across engine changes passed')
}finally{
 await app?.stop()
 server.close()
 rmSync(root,{recursive:true,force:true,maxRetries:10,retryDelay:250})
}
