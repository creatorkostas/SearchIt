import {spawn} from 'node:child_process'
import {createServer} from 'node:http'
import {once} from 'node:events'
import {createInterface} from 'node:readline'
import assert from 'node:assert/strict'
import {setTimeout as delay} from 'node:timers/promises'

const server=createServer(async(req,res)=>{
  res.setHeader('Cache-Control','no-store')
  if(req.url.startsWith('/image')){
    if(req.url.includes('slow'))await delay(1200)
    res.setHeader('Content-Type','image/png')
    return res.end(Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==','base64'))
  }
  res.setHeader('Content-Type','text/html')
  const count=req.url.includes('slow')?1:req.url.startsWith('/many')?160:0
  res.end('<main>Ready '+req.url+'</main>'+Array.from({length:count},(_,i)=>'<img src="/image'+req.url+'?i='+i+'">').join(''))
})
server.listen(0,'127.0.0.1')
await once(server,'listening')
const origin='http://127.0.0.1:'+server.address().port
async function benchmark(exe,early,fast=false){
  const child=spawn(exe,fast?['--mcp','--fast']:['--mcp'],{stdio:['pipe','pipe','inherit']})
  const lines=createInterface({input:child.stdout})[Symbol.asyncIterator]()
  let id=0
  async function call(action,args={}){
    child.stdin.write(JSON.stringify({jsonrpc:'2.0',id:++id,method:'tools/call',params:{name:'browse',arguments:{action,...args}}})+'\n')
    const {result}=JSON.parse((await lines.next()).value)
    assert(!result.isError,result.content[0].text)
    return result.content[0].text
  }
  try{
    await call('open',{url:origin+'/warm'})
    const samples=[]
    for(let i=0;i<5;i++){
      const start=performance.now()
      await call('open',{url:origin+'/many'+i})
      const timing=JSON.parse(await call('timing'))
      if(!fast)assert(timing.resources>=160) // The runtime may request a favicon.
      samples.push(Math.round(performance.now()-start))
    }
    console.log(exe,fast?'fast':'normal',samples,'median',samples.toSorted((a,b)=>a-b)[2])
    if(early){
      for(const waitUntil of ['load','dom']){
        const start=performance.now()
        await call('open',{url:origin+'/slow'+waitUntil,waitUntil})
        const text=await call('read')
        assert.match(text,new RegExp('Ready /slow'+waitUntil))
        const timing=JSON.parse(await call('timing'))
        console.log(waitUntil,Math.round(performance.now()-start),timing.ready)
        assert.equal(timing.ready,waitUntil==='dom'?'interactive':'complete')
      }
      await call('open',{url:origin+'/next'})
      assert.match(await call('read'),/Ready \/next/)
    }
  }finally{child.stdin.end();await once(child,'exit')}
}
try {
  if(process.argv[3])await benchmark(process.argv[3],false)
  await benchmark(process.argv[2]||'target/debug/searchit.exe',true)
  await benchmark(process.argv[2]||'target/debug/searchit.exe',false,true)
}finally{server.close()}



