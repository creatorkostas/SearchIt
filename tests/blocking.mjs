import {spawn} from 'node:child_process'
import {createServer} from 'node:http'
import {once} from 'node:events'
import {createInterface} from 'node:readline'
import assert from 'node:assert/strict'
let ad=0,clean=0
const server=createServer((req,res)=>{
 if(req.url.startsWith('/ads/banners/'))ad++
 if(req.url.startsWith('/normal/'))clean++
 res.setHeader('content-type','text/html')
 res.end('<title>Test</title><p>Content</p><img src="/ads/banners/banner.jpg"><img src="/normal/banner.jpg">')
})
server.listen(0,'127.0.0.1')
await once(server,'listening')
const url='http://127.0.0.1:'+server.address().port+'/'
try{
 for(const profile of [[],['--profile','uboTest'],['--fast']]){
  const p=spawn(process.argv[2]||'target/debug/searchit.exe',['--mcp',...profile],{stdio:['pipe','pipe','inherit']})
  const lines=createInterface({input:p.stdout})[Symbol.asyncIterator]()
  const rpc=async id=>{
   p.stdin.write(JSON.stringify({jsonrpc:'2.0',id,method:'tools/call',params:{name:'browse',arguments:{action:'open',url:url+'?'+id}}})+'\n')
   const result=JSON.parse((await lines.next()).value).result
   assert.equal(result.isError,false)
  }
  try{
   await rpc(1)
   await new Promise(r=>setTimeout(r,2000))
   ad=clean=0
   await rpc(2)
   const fast=profile.includes('--fast')
   console.log(fast?'Fast':profile.length?'Persistent':'Private',{ad,clean})
   if(ad||(fast?clean!==0:!clean))process.exitCode=1
  }finally{p.stdin.end();await once(p,'exit')}
 }
}finally{server.close()}

