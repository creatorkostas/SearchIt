import {start} from './ui.mjs'
import {createServer} from 'node:http'
import {once} from 'node:events'
import {setTimeout as delay} from 'node:timers/promises'
import {resolve} from 'node:path'
import assert from 'node:assert/strict'

// Staggered writes give the reader a chance to wait for a native chunk.
// Eager writes exercise data queued before consumption and the tee paths.
let result
const payload=Buffer.alloc(1024*1024)
for(let i=0;i<payload.length;i++)payload[i]=i%251
const server=createServer((req,res)=>{
 res.setHeader('Cache-Control','no-store')
 if(req.url.startsWith('/done?')){
  result=JSON.parse(decodeURIComponent(req.url.slice(6)))
  return res.end()
 }
 if(req.url==='/utf8'){
  res.write(Buffer.from([239,187]))
  return setTimeout(()=>res.end(Buffer.from([191,65,255,66])),10)
 }
 if(req.url==='/chunks'){
  res.writeHead(200,{'Content-Length':payload.length,'Content-Type':'application/octet-stream'})
  res.flushHeaders()
  let at=0
  const send=()=>{
   if(res.destroyed)return
   if(at===payload.length)return res.end()
   res.write(payload.subarray(at,at+65536))
   at+=65536
   setTimeout(send,6)
  }
  return setTimeout(send,30)
 }
 if(req.url==='/bulk')return res.end(payload)
 res.setHeader('Content-Type','text/html;charset=utf-8')
 res.end(`<!doctype html><title>Fetch streams</title><body>Reading data<script>
 const check=(ok,name)=>{if(!ok)throw Error(name)}
 const verify=(array,offset=0)=>{
  for(let i=0;i<array.length;i++)if(array[i]!==((i+offset)%251))throw Error('wrong byte at '+(i+offset))
 }
 const read=async(r,byob)=>{
  const reader=byob?r.body.getReader({mode:'byob'}):r.body.getReader()
  let n=0
  for(;;){
   const {done,value}=await (byob?reader.read(new Uint8Array(17777)):reader.read())
   if(done)break
   verify(value,n);n+=value.byteLength
  }
  check(n===1048576,'read length '+n)
 }
 async function run(){
  const r=await fetch('/chunks')
  const data=r.arrayBuffer()
  check(r.bodyUsed&&r.body.locked,'read did not lock')
  const a=new Uint8Array(await data)
  check(a.length===1048576,'length')
  verify(a)
  check(await r.text().then(()=>false,e=>e.name==='TypeError'),'second use')
  check(await (await fetch('/utf8')).text()==='A�B','BOM and invalid UTF-8')
  const blob=await (await fetch('/chunks')).blob()
  check(blob.type==='application/octet-stream'&&blob.size===1048576,'blob')
  verify(new Uint8Array(await blob.arrayBuffer()))
  const original=await fetch('/chunks'),copy=original.clone()
  await Promise.all([read(original,false),copy.arrayBuffer().then(b=>{
   check(b.byteLength===1048576,'clone length');verify(new Uint8Array(b))
  })])
  await read(await fetch('/chunks'),true)
  const delayed=await fetch('/bulk')
  await new Promise(ok=>setTimeout(ok,100))
  verify(new Uint8Array(await delayed.arrayBuffer()))
  const abort=new AbortController()
  const interrupted=await fetch('/chunks',{signal:abort.signal})
  const waiting=interrupted.arrayBuffer()
  setTimeout(()=>abort.abort(),55)
  check(await waiting.then(()=>false,e=>e.name==='AbortError'),'cancel during read')
  const times=[]
  for(let pass=0;pass<4;pass++){
   const start=performance.now()
   for(let i=0;i<16;i++){
    const b=new Uint8Array(await (await fetch('/bulk')).arrayBuffer())
    check(b.length===1048576&&b[99999]===99999%251,'bulk')
   }
   times.push(Math.round(performance.now()-start))
  }
  return {times}
 }
 run().catch(e=>({error:String(e),stack:e.stack})).then(x=>fetch('/done?'+encodeURIComponent(JSON.stringify(x))))
 </script>`)
}).listen(0,'127.0.0.1')
await once(server,'listening')
const {child,shell,stop}=await start(resolve(process.argv[2]||'target/debug/searchit.exe'),'fetch-'+process.pid)
try{
 await shell.js("chooseEngine('servo')")
 await delay(1200)
 await shell.js("open('http://127.0.0.1:"+server.address().port+"/')")
 for(let i=0;i<400&&!result;i++)await delay(100)
 assert(await shell.js('!!active().servo&&!active().crashed'))
 assert(result,'timed out waiting for fetch results')
 assert(!result.error,JSON.stringify(result))
 console.log('ok: response bytes, text, Blob, tee, BYOB, abort. Four 16 MiB batches in ms',result.times)
}finally{
 server.close();server.closeAllConnections()
 if(child.exitCode===null&&child.signalCode===null)await stop()
}
