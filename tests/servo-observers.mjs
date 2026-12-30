import {start} from './ui.mjs'
import {createServer} from 'node:http'
import {once} from 'node:events'
import {execFileSync} from 'node:child_process'
import {resolve} from 'node:path'
import {setTimeout as delay} from 'node:timers/promises'
import assert from 'node:assert/strict'

// Keep one observer alive across collection of its temporary targets.
let checkpoint,reply,result
const server=createServer((req,res)=>{
 if(req.url.startsWith('/result?')){
  result=JSON.parse(decodeURIComponent(req.url.slice(8)))
  return res.end()
 }
 if(req.url.startsWith('/wait/')){
  checkpoint=req.url.slice(6)
  reply=res
  return
 }
 res.setHeader('content-type','text/html')
 res.end(`<!doctype html><title>Observer lifetime</title><body><script>
 (async()=>{
  const results=[]
  const target=document.createElement('div')
  const observer=new MutationObserver(records=>results.push(records.length))
  observer.observe(target,{attributes:true})
  observer.observe(target,{attributes:true,attributeOldValue:true})
  target.title='one'
  target.title='two'
  results.push(observer.takeRecords().map(r=>r.oldValue))
  await fetch('/wait/ready')
  for(let i=0;i<640;i++){
   const node=document.createElement('div')
   node.payload=new Uint8Array(192*1024).fill(1)
   observer.observe(node,{childList:true})
  }
  await fetch('/wait/allocated')
  target.title='three'
  await Promise.resolve()
  observer.disconnect()
  target.title='four'
  await Promise.resolve()

  // One observer can match both a target and an ancestor. The merged
  // record must honor oldValue even if the nearer registration omits it.
  const parentNode=document.createElement('main')
  parentNode.append(target)
  observer.observe(target,{attributes:true})
  observer.observe(parentNode,{attributes:true,subtree:true,attributeOldValue:true})
  const peer=new MutationObserver(records=>results.push('peer'+records.length))
  peer.observe(target,{attributes:true})
  target.title='five'
  results.push(observer.takeRecords().map(r=>r.oldValue))
  await Promise.resolve()
  observer.disconnect()
  peer.disconnect()

  // Notification order follows the first matching mutation. A callback
  // changing its own target must be delivered in the next microtask.
  const a=document.createElement('div'),b=document.createElement('div')
  const first=new MutationObserver(()=>results.push('a'))
  const second=new MutationObserver(records=>{
   results.push('b'+records.length)
   if(b.title==='two')b.title='three'
  })
  first.observe(a,{attributes:true})
  second.observe(b,{attributes:true})
  b.title='one'
  b.title='two'
  a.title='one'
  await Promise.resolve()
  results.push('checkpoint')
  await Promise.resolve()
  fetch('/result?'+encodeURIComponent(JSON.stringify(results)))
 })()
 </script>`)
}).listen(0,'127.0.0.1')
await once(server,'listening')
const {child,shell,stop}=await start(resolve(process.argv[2]||'target/debug/searchit.exe'),'servo-observers-'+process.pid)
const memory=()=>{
 const output=execFileSync('powershell',['-NoProfile','-Command',
  `$p=Get-CimInstance Win32_Process -Filter "Name='searchit.exe' AND CommandLine LIKE '%--servo-renderer %' and ParentProcessId=${child.pid}";(Get-Process -Id $p.ProcessId).PrivateMemorySize64`],{encoding:'utf8'})
 assert(Number(output)>0,'Renderer unavailable')
 return Math.round(Number(output)/2**20)
}
async function waitFor(test){
 for(let i=0;i<200&&!test();i++)await delay(100)
 assert(test(),'Test page did not reach the next checkpoint')
}
try{
 await shell.js("chooseEngine('servo')")
 await delay(1200)
 await shell.js("fresh('http://127.0.0.1:"+server.address().port+"/')")
 await waitFor(()=>checkpoint==='ready')
 await delay(1200)
 const before=memory()
 reply.end()
 await waitFor(()=>checkpoint==='allocated')
 const allocated=memory()
 const id=await shell.js('active().id')
 await shell.js('fresh()')
 // Servo collects hidden documents after five seconds.
 await delay(8200)
 await shell.js('select('+id+')')
 await delay(1200)
 const resumed=memory()
 reply.end()
 await waitFor(()=>result)
 console.log('Servo private MiB',{before,allocated,resumed},'observer deliveries',result)
 assert.deepEqual(result,[[null,'one'],1,['four'],'peer1','b2','a','checkpoint','b1'])
 assert(resumed-before<60,'Detached observation targets still retained')
}finally{
 server.close()
 server.closeAllConnections()
 if(child.exitCode===null&&child.signalCode===null)await stop()
}
