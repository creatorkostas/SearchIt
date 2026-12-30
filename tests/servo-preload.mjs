import {start} from './ui.mjs'
import {createServer} from 'node:http'
import {execFile} from 'node:child_process'
import {promisify} from 'node:util'
import {once} from 'node:events'
import {setTimeout as delay} from 'node:timers/promises'
import {resolve} from 'node:path'
import assert from 'node:assert/strict'

// Each discarded frame leaves 24 MiB of unused, uncacheable preloads.
const payload='/*'+'x'.repeat(2**20-4)+'*/'
const hits=new Map()
let completed=-1,ready
const server=createServer((req,res)=>{
 res.setHeader('Cache-Control','no-store')
 if(req.url.startsWith('/asset/')){
  hits.set(req.url,(hits.get(req.url)||0)+1)
  res.setHeader('Content-Type','application/javascript')
  return res.end(req.url.endsWith('/run')?'window.executed=true':payload)
 }
 if(req.url.startsWith('/done/')){
  completed=Number(req.url.split('/').pop())
  ready=res
  return
 }
 res.setHeader('Content-Type','text/html')
 if(req.url.startsWith('/frame/')){
  const id=Number(req.url.split('/').pop())
  return res.end(`<!doctype html><script>
   async function load(key){
    const link=document.createElement('link')
    link.rel='preload';link.as='script';link.href='/asset/${id}/'+key
    await new Promise((ok,fail)=>{link.onload=ok;link.onerror=fail;document.head.append(link)})
    return link.href
   }
   (async()=>{
    const script=document.createElement('script')
    script.src=await load('run')
    await new Promise((ok,fail)=>{script.onload=ok;script.onerror=fail;document.head.append(script)})
    if(!window.executed)throw Error('Missing script')
    await Promise.all(Array.from({length:24},(_,i)=>load(i)))
    parent.postMessage(${id},location.origin)
   })()
  </script>`)
 }
 res.end(`<!doctype html><body><script>
  window.run=id=>{
   const frame=document.createElement('iframe')
   frame.src='/frame/'+id
   window.onmessage=e=>{
    if(e.source!==frame.contentWindow||e.data!==id)return
    frame.remove()
    advance(id)
   }
   document.body.append(frame)
  }
  async function advance(id){
   const response=await fetch('/done/'+id)
   if(response.status===200)run(Number(await response.text()))
  }
  advance(0)
 </script>`)
})
server.listen(0,'127.0.0.1')
await once(server,'listening')
const {child,shell,stop}=await start(resolve(process.argv[2]||'target/debug/searchit.exe'),'servo-preload-'+process.pid)
try{
 await shell.js("chooseEngine('servo')")
 await delay(1200)
 await shell.js("fresh('http://127.0.0.1:"+server.address().port+"/')")
 const samples=[]
 for(let id=0;id<=5;id++){
  for(let i=0;i<200&&completed!==id;i++)await delay(100)
  assert.equal(completed,id,'frame did not finish, requests '+hits.size)
  await delay(1500)
  const {stdout}=await promisify(execFile)('powershell',['-NoProfile','-Command',
   `$p=Get-CimInstance Win32_Process -Filter "Name='searchit.exe' AND CommandLine LIKE '%--servo-renderer %' and ParentProcessId=${child.pid}";(Get-Process -Id $p.ProcessId).PrivateMemorySize64`])
  samples.push(Math.round(Number(stdout)/2**20))
  assert(samples.at(-1)>0,'Missing renderer memory sample')
  console.log('Discarded frames',id,'Servo private MiB',samples.at(-1))
  if(id<5)ready.end(String(id+1))
  else ready.writeHead(204).end()
 }
 assert.equal(hits.size,125)
 for(const [url,count] of hits)assert.equal(count,1,'Duplicate download '+url)
 assert(samples[5]-samples[1]<48,'Unused preloads retained after frame teardown')
}finally{
 server.close()
 server.closeAllConnections()
 if(child.exitCode===null&&child.signalCode===null)await stop()
}
