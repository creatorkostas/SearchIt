import {start} from './ui.mjs'
import {createServer} from 'node:http'
import {once} from 'node:events'
import {setTimeout as delay} from 'node:timers/promises'
import {resolve} from 'node:path'
import assert from 'node:assert/strict'

// Read the response before load and loadend, then reuse the same XHR. Releasing
// the incoming bytes must preserve both progress counts and objects held by JS.
let result
const server=createServer((req,res)=>{
 res.setHeader('Cache-Control','no-store')
 if(req.url.startsWith('/result?')){
  result=JSON.parse(decodeURIComponent(req.url.slice(8)))
  return res.end()
 }
 if(req.url.startsWith('/data/')){
  const body=req.url.endsWith('/1')?'[123]':'[45678]'
  res.writeHead(200,{'Content-Type':req.url.includes('/document/')?'text/html':'application/json','Content-Length':body.length})
  return res.end(body)
 }
 res.setHeader('Content-Type','text/html')
 res.end(`<!doctype html><title>XHR reuse</title><body>Testing responses<script>
 const failures=[]
 const check=(ok,message)=>{if(!ok)failures.push(message)}
 async function run(type){
  const x=new XMLHttpRequest()
  const read=async r=>type==='arraybuffer'?new TextDecoder().decode(r):type==='blob'?await r.text():
   type==='json'?JSON.stringify(r):type==='document'?r.body.textContent:String(r)
  let first
  for(const i of [1,2]){
   const expected=i===1?'[123]':'[45678]'
   x.open('GET','/data/'+type+'/'+i)
   x.responseType=type
   check(!x.responseURL && !x.getAllResponseHeaders(),type+' stale metadata')
   let value
   await new Promise((ok,fail)=>{
    x.onreadystatechange=()=>{if(x.readyState===4)value=x.response}
    x.onerror=()=>fail(Error('request failed'))
    x.onload=x.onloadend=e=>{
     check(e.loaded===expected.length && e.total===expected.length,type+' '+e.type+' length')
     check(value===x.response,type+' identity')
     if(e.type==='loadend')ok()
    }
    x.send()
   })
   if(i===1)first=value
   check(await read(value)===expected,type+' body '+i)
   check(await read(first)==='[123]',type+' first result changed')
  }
  x.abort()
  check(!x.responseURL && !x.getAllResponseHeaders(),type+' metadata after abort')
  check(await read(first)==='[123]',type+' retained result after abort')
  // Aborting from progress must discard partially received bytes. A subsequent
  // successful open must also clear the error state on this same request.
  x.open('GET','/data/'+type+'/2')
  x.responseType=type
  let aborted=false
  await new Promise((ok,fail)=>{
   x.onreadystatechange=null
   x.onprogress=()=>x.abort()
   x.onload=()=>fail(Error(type+' loaded after abort'))
   x.onabort=e=>{
    aborted=true
    check(e.loaded===0 && e.total===0,type+' abort length')
    check(x.status===0 && !x.responseURL && !x.getAllResponseHeaders(),type+' abort metadata')
    check(x.response===(type==='text'?'':null),type+' abort body')
   }
   x.onloadend=ok
   x.send()
  })
  check(aborted,type+' missing abort event')
  x.open('GET','/data/'+type+'/2')
  x.responseType=type
  await new Promise((ok,fail)=>{
   x.onprogress=x.onabort=x.onloadend=null
   x.onerror=()=>fail(Error(type+' failed after abort'))
   x.onload=ok
   x.send()
  })
  check(await read(x.response)==='[45678]',type+' reused after abort')
 }
 Promise.all(['arraybuffer','blob','json','document','text'].map(run)).catch(e=>failures.push(String(e)))
  .finally(()=>fetch('/result?'+encodeURIComponent(JSON.stringify(failures))))
 </script>`)
}).listen(0,'127.0.0.1')
await once(server,'listening')
const {shell,stop}=await start(resolve(process.argv[2]||'target/debug/searchit.exe'),'xhr-'+process.pid)
try{
 await shell.js("chooseEngine('servo')")
 await shell.js("fresh('http://127.0.0.1:"+server.address().port+"/')")
 for(let i=0;i<200&&!result;i++)await delay(100)
 assert(await shell.js('!!active().servo && !active().crashed'))
 assert.deepEqual(result,[])
 console.log('XHR reuse, response identity and progress passed')
}finally{server.close();await stop()}
