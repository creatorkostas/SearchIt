import {spawn} from 'node:child_process'
import {createServer} from 'node:http'
import {once} from 'node:events'
import assert from 'node:assert/strict'
let firstRequest
const server=createServer((req,res)=>{
 firstRequest??=Date.now()
 res.setHeader('content-type','text/html')
 res.end('<title>Local fixture</title><p>Fixture</p>')
})
server.listen(0,'127.0.0.1')
await once(server,'listening')
try{
 const child=spawn(process.argv[2]||'target/debug/searchit.exe',['--test-ui',String(server.address().port),'--profile','desktopTest'],{stdio:['ignore','pipe','inherit']})
 let out=''
 child.stdout.on('data',s=>out+=s)
 const timer=setTimeout(()=>child.kill(),35000)
 const [code]=await once(child,'exit')
 clearTimeout(timer)
 assert.equal(code,0)
 assert.match(out.trim(),/^\{/)
 const metrics=JSON.parse(out)
 if(metrics.enterAt){
   assert(firstRequest>=metrics.enterAt-2,"Navigation before Enter")
   metrics.enterToRequest=Math.round(firstRequest-metrics.enterAt)
   delete metrics.enterAt
 }
 console.log(metrics)
 console.log('Desktop WebView2 test passed')
}finally{server.close()}



