import {start,profileRoot} from './ui.mjs'
import {createServer} from 'node:http'
import {once} from 'node:events'
import {resolve,join} from 'node:path'
import {DatabaseSync} from 'node:sqlite'
import {setTimeout as delay} from 'node:timers/promises'
import assert from 'node:assert/strict'

// Fresh profile. More than one ordinary page's worth of large, cacheable
// responses, but small enough to fit in the default persistent cache.
const profile='cache-test-'+process.pid
const count=32, requests=new Map()
let result='',persisted
const server=createServer((req,res)=>{
 const url=new URL(req.url,'http://localhost')
 if(url.pathname==='/report'){
  result=url.searchParams.get('result')
  res.end()
 }else if(url.pathname==='/persisted'){
  persisted=res
 }else if(url.pathname==='/asset'){
  const i=Number(url.searchParams.get('i'))
  requests.set(i,(requests.get(i)||0)+1)
  res.writeHead(200,{'Cache-Control':'public, max-age=3600','Content-Type':'application/octet-stream'})
  res.end(Buffer.alloc(1024*1024,i))
 }else{
  res.setHeader('content-type','text/html')
  res.end(`<!doctype html><title>Cache test</title><script>
  (async()=>{
   for(let pass=0;pass<2;pass++){
    for(let i=0;i<${count};i++){
     const bytes=new Uint8Array(await (await fetch('/asset?i='+i)).arrayBuffer())
     if(bytes.length!==1048576||bytes[0]!==i||bytes[1048575]!==i)throw Error('wrong bytes at '+i)
    }
    if(pass===0)await fetch('/persisted')
   }
   await fetch('/report?result=ok')
  })().catch(e=>fetch('/report?result='+encodeURIComponent(String(e))))
  </script>`)
 }
}).listen(0,'127.0.0.1')
await once(server,'listening')
const {shell,stop}=await start(resolve(process.argv[2]||'target/debug/searchit.exe'),profile)
try{
 await shell.js("chooseEngine('servo')")
 await delay(1200)
 await shell.js("fresh('http://127.0.0.1:"+server.address().port+"/')")
 // Writes are asynchronous. Verify committed rows before replay, since the WAL
 // can contain multiple copies of a page and a slow disk can still be writing.
 for(let i=0;i<500&&!persisted&&!result;i++)await delay(100)
 assert(persisted,result||'First pass did not finish')
 const db=new DatabaseSync(join(profileRoot(profile),'servo-default','http-cache.sqlite3'),{readOnly:true})
 try{
  const saved=db.prepare('SELECT count(*) AS n FROM disk_cache WHERE length(data)>=1048576')
  for(let i=0;i<300&&saved.get().n<count;i++)await delay(100)
  assert.equal(saved.get().n,count,'Missing committed cache entries')
 }finally{db.close()}
 persisted.end()
 for(let i=0;i<500&&!result;i++)await delay(100)
 assert.equal(result,'ok')
 assert(await shell.js('!!active().servo && !active().crashed'))
 assert.equal(requests.size,count)
 for(const [id,n] of requests)assert.equal(n,1,'unexpected refetch of asset '+id)
 console.log('ok: large responses persisted, replayed and checked without refetching')
}finally{await stop();server.close();server.closeAllConnections()}
