import {start} from './ui.mjs'
import {createServer} from 'node:http'
import {once} from 'node:events'
import {resolve} from 'node:path'
import {setTimeout as delay} from 'node:timers/promises'
import assert from 'node:assert/strict'

// Remove frames before response headers and while the parser is active.
// The next navigation must still finish after late responses arrive.
let done=false
const unfinished=new Set(),requests=new Set()
function finishLateResponses(res){
 setTimeout(()=>{
  for(const pending of unfinished)pending.end('<p>late response</p>')
  res.end()
 },100)
}
const server=createServer((req,res)=>{
 res.setHeader('content-type','text/html; charset=utf-8')
 res.setHeader('cache-control','no-store')
 if(req.url==='/done'){done=true;return res.end()}
 if(req.url.startsWith('/slow/')){
  requests.add(req.url)
  unfinished.add(res)
  res.on('close',()=>unfinished.delete(res))
  if(req.url.startsWith('/slow/body/')){
   res.write('<!doctype html><meta charset="utf-8"><body><script>parent.postMessage("started",location.origin)</script>'+' '.repeat(8192))
  }
  return
 }
 if(req.url.startsWith('/check/')){
  const id=req.url.slice(7)
  return res.end(requests.has('/slow/headers/'+id)?'yes':'no')
 }
 if(req.url==='/release'){
  finishLateResponses(res)
  return
 }
 if(req.url==='/finish'){
  for(const pending of unfinished)pending.end('<p>late response</p>')
  return res.end('<!doctype html><title>Finished</title><script>fetch("/done")</script>')
 }
 res.end(`<!doctype html><body><script>
 (async()=>{
  for(let id=0;id<5;id++){
   const pending=document.createElement('iframe')
   pending.src='/slow/headers/'+id
   document.body.append(pending)
   while(await (await fetch('/check/'+id)).text()!=='yes'){
    await new Promise(resolve=>setTimeout(resolve,30))
   }
   pending.remove()
   await fetch('/release')
   const frame=document.createElement('iframe')
   const ready=new Promise(resolve=>{
    window.onmessage=e=>{if(e.source===frame.contentWindow&&e.data==='started')resolve()}
   })
   frame.src='/slow/body/'+id
   document.body.append(frame)
   await ready
   frame.remove()
   await fetch('/release')
  }
  location.replace('/finish')
 })()
 </script>`)
}).listen(0,'127.0.0.1')
await once(server,'listening')
const {child,shell,stop}=await start(resolve(process.argv[2]||'target/debug/searchit.exe'),'servo-interrupt-'+process.pid)
try{
 await shell.js("chooseEngine('servo')")
 await delay(1200)
 await shell.js("fresh('http://127.0.0.1:"+server.address().port+"/')")
 for(let i=0;i<250&&!done;i++)await delay(100)
 assert(done,'Navigation did not finish after '+requests.size+' interrupted loads')
 assert.equal(requests.size,10)
 await delay(800)
 assert(await shell.js('!!active().servo && !active().crashed && active().title==="Finished"'))
 console.log('ok: interrupted navigation')
}finally{
 server.close()
 server.closeAllConnections()
 if(child.exitCode===null&&child.signalCode===null)await stop()
}
