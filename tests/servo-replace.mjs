import {start} from './ui.mjs'
import {resolve} from 'node:path'
import {createServer} from 'node:http'
import {once} from 'node:events'
import {execFileSync} from 'node:child_process'
import {setTimeout as delay} from 'node:timers/promises'
import assert from 'node:assert/strict'
// Keep a large parsed stylesheet and JS objects on each document. Replacing
// the page removes its history entry, so the old document can be collected.
const css=Array.from({length:20000},(_,i)=>'.item'+i+'>.title{color:#123abc;margin-left:'+i+'px;display:inline-block}').join('\n')
let seen=0,resume
const server=createServer((req,res)=>{
 if(req.url==='/large.css'){res.setHeader('content-type','text/css');return res.end(css)}
 if(req.url.startsWith('/next/')){seen=+req.url.split('/')[2];resume=res;return}
 const id=Number(req.url.slice(1))
 res.setHeader('content-type','text/html')
 res.end(`<!doctype html><link rel="stylesheet" href="/large.css"><title>watch ${id}</title><body>test<script>
  window.big=new Uint8Array(12*1024*1024).fill(1)
  window.items=Array.from({length:40000},(_,i)=>({key:i,text:'data'+i}))
  window.addEventListener('load',async()=>{if((await fetch('/next/${id}')).status===200)location.replace('/${id+1}')})
 </script>`)
}).listen(0,'127.0.0.1')
await once(server,'listening')
const {child,shell,stop}=await start(resolve(process.argv[2]||'target/debug/searchit.exe'),'servo-replace-'+process.pid)
try{
 await shell.js("chooseEngine('servo')")
 await delay(1200)
 await shell.js("fresh('http://127.0.0.1:"+server.address().port+"/1')")
 const samples=[]
 for(let id=1;id<=9;id++){
  for(let i=0;i<200&&seen!==id;i++)await delay(100)
  assert.equal(seen,id)
  await delay(id===9?10000:700)
  const mem=execFileSync('powershell',['-NoProfile','-Command',`$p=Get-CimInstance Win32_Process -Filter "Name='searchit.exe' AND CommandLine LIKE '%--servo-renderer %' and ParentProcessId=${child.pid}";(Get-Process -Id $p.ProcessId).PrivateMemorySize64`],{encoding:'utf8'})
  assert(Number(mem)>0,'Renderer unavailable')
  samples.push(Math.round(Number(mem)/2**20))
  resume.writeHead(id===9?204:200).end()
 }
 console.log('Servo private MiB after each replacement',samples)
 // Eight abandoned pages retain about 230 MiB on the affected build.
 // Allow for delayed GC, cache warming and allocator variation.
 assert(samples.at(-1)-samples[0]<150,'Replaced documents still retained')
}finally{
 server.close()
 server.closeAllConnections()
 if(child.exitCode===null&&child.signalCode===null)await stop()
}
