import {start,profileRoot} from './ui.mjs'
import {readFileSync} from 'node:fs'
import {createServer} from 'node:http'
import {once} from 'node:events'
import {promisify} from 'node:util'
import {execFile} from 'node:child_process'
import {setTimeout as delay} from 'node:timers/promises'
import {resolve} from 'node:path'
import assert from 'node:assert/strict'

// By default test a busy local feed. A URL also samples live video if it plays.
const exe=resolve(process.argv[2]||'target/debug/searchit.exe')
const external=process.argv[3]
const replies=[]
let ready=false
const server=createServer((req,res)=>{
 if(req.url==='/ready')ready=true
 else if(req.url.startsWith('/frame?'))replies.push(Number(req.url.slice(7)))
 else {
  res.setHeader('content-type','text/html')
  res.end(`<!doctype html><title>Feed</title><style>button{position:fixed;inset:0 auto auto 0;width:400px;height:300px}article{padding:10px}</style>
  <button>Play</button><main></main><script>
  const feed=document.querySelector('main'),button=document.querySelector('button')
  feed.innerHTML='<article><b>Title</b> <span>Details</span></article>'.repeat(1200)
  setInterval(()=>{feed.prepend(feed.lastChild);feed.firstChild.className='item'+(Date.now()%100)},40)
  button.onclick=()=>{button.textContent=button.textContent==='Play'?'Pause':'Play'
   requestAnimationFrame(()=>fetch('/frame?'+Date.now()))}
  fetch('/ready')
  </script>`)
  return
 }
 res.end()
}).listen(0,'127.0.0.1')
await once(server,'listening')
const profile='servo-perf-'+process.pid
const {child,shell,stop}=await start(exe,profile,{env:external?{SEARCHIT_VIDEO_BENCH:'1'}:{}})
const ps=async script=>(await promisify(execFile)('powershell',['-NoProfile','-Command',script],{encoding:'utf8'})).stdout.trim()
try{
 await shell.js("chooseEngine('servo')")
 await delay(1200)
 const url=external||'http://127.0.0.1:'+server.address().port+'/'
 await shell.js('fresh('+JSON.stringify(url)+')')
 if(!external){
  for(let i=0;i<200&&!ready;i++)await delay(100)
  assert(ready,'fixture failed to load')
  // Only post to the Servo child window of this test process.
  const sent=(await ps(`$ErrorActionPreference='Stop'
  Add-Type 'using System;using System.Runtime.InteropServices;public class W{
  public delegate bool F(IntPtr h,IntPtr l);
  [DllImport("user32.dll")]public static extern bool EnumChildWindows(IntPtr h,F f,IntPtr l);
  [DllImport("user32.dll")]public static extern uint GetWindowThreadProcessId(IntPtr h,out uint p);
  [DllImport("user32.dll")]public static extern bool PostMessage(IntPtr h,uint m,IntPtr w,IntPtr l);
  public static void Run(IntPtr top,uint want){EnumChildWindows(top,(h,l)=>{
   uint p;GetWindowThreadProcessId(h,out p);if(p!=want)return true;
   var xy=(IntPtr)((120<<16)|120);
   for(int i=0;i<32;i++){
    Console.WriteLine(DateTimeOffset.UtcNow.ToUnixTimeMilliseconds());
    PostMessage(h,512,IntPtr.Zero,xy);PostMessage(h,513,(IntPtr)1,xy);PostMessage(h,514,IntPtr.Zero,xy);
    System.Threading.Thread.Sleep(180);
   }return false;},IntPtr.Zero);}}'
  $renderer=Get-CimInstance Win32_Process -Filter "Name='searchit.exe' AND CommandLine LIKE '%--servo-renderer %' and ParentProcessId=${child.pid}"
  [W]::Run((Get-Process -Id ${child.pid}).MainWindowHandle,$renderer.ProcessId)`)).split(/\s+/).map(Number)
  for(let i=0;i<60&&replies.length<32;i++)await delay(100)
  assert.equal(sent.length,32)
  assert.equal(replies.length,sent.length,'missed clicks')
  const times=replies.map((t,i)=>t-sent[i]).sort((a,b)=>a-b)
  console.log('Click to animation callback in ms',{median:times[15],p95:times[30],max:times[31]})
 }
 for(let i=0;i<(external?8:1);i++){
  await delay(4500)
  assert(await shell.js('!!active().servo && !active().crashed'),'Servo unavailable')
  console.log(await ps(`$all=Get-CimInstance Win32_Process
  $ids=@(${child.pid})
  do {$next=@($all|Where-Object {$_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids}|ForEach-Object ProcessId);$ids+=$next}while($next.Count)
  $ps=Get-Process -Id $ids -ErrorAction Ignore
  $renderer=$ps|Where-Object { $_.Id -ne $ids[0] -and $_.Name -eq "searchit" }
  if(!$renderer){throw 'Missing renderer'}
  "Private MiB  Servo $([int](($renderer|Measure-Object PM -Sum).Sum/1MB))  tree $([int](($ps|Measure-Object PM -Sum).Sum/1MB))"`))
 }
 if(external){
  console.log('Final page',await shell.js('({title:active().title,loading:active().loading})'))
  const entries=readFileSync(resolve(profileRoot(profile),'debug.log'),'utf8').trim().split(/\r?\n/).flatMap(line=>{
   try{return [JSON.parse(line).servo].filter(Boolean)}catch{return []}
  })
  const failures=entries.filter(e=>e.error).length
  const frames=entries.map(e=>e.video).filter(v=>v?.frames>0&&!v.hidden&&!v.error)
  const advancing=frames.filter((v,i)=>i>0&&v.at>frames[i-1].at&&v.frames>frames[i-1].frames)
  console.log('Page errors logged',failures,'Visible video samples',frames)
  if(advancing.length){
   const memory=advancing.map(v=>v.process?.mb).filter(m=>m>0)
   if(memory.length)console.log('Servo private MiB while advancing',memory)
  }else console.log('No advancing video confirmed. Memory alone does not establish successful playback.')
 }
}finally{
 server.close()
 // The window can have exited already if a benchmark was interrupted.
 if(child.exitCode===null&&child.signalCode===null)await stop()
}
