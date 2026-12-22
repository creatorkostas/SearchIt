import {spawn} from 'node:child_process'
import {createServer} from 'node:http'
import {createInterface} from 'node:readline'
import assert from 'node:assert/strict'

const server = createServer((_,res)=>{
  res.setHeader('content-type','text/html')
  res.end(`<title>Test</title><p>Hello world</p><input placeholder="Name"><button onclick="document.querySelector('p').textContent=document.querySelector('input').value">Apply</button>`)
})
await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve))
const child=spawn(process.argv[2] || 'target/debug/searchit.exe',['--mcp',...process.argv.slice(3)],{stdio:['pipe','pipe','inherit']})
const lines=createInterface({input:child.stdout})[Symbol.asyncIterator]()
let id=0
async function rpc(method,params){
  child.stdin.write(JSON.stringify({jsonrpc:'2.0',id:++id,method,params})+'\n')
  const reply=JSON.parse((await lines.next()).value)
  assert.equal(reply.id,id)
  return reply.result
}
async function browse(action,params={}){
  const result=await rpc('tools/call',{name:'browse',arguments:{action,...params}})
  const text=result.content[0].text
  assert(!result.isError,text)
  return text
}
const timeout=setTimeout(()=>child.kill(),30000)
try {
  assert((await rpc('initialize',{protocolVersion:'2025-06-18'})).capabilities.tools)
  assert.equal((await rpc('tools/list',{})).tools[0].name,'browse')
  const url='http://127.0.0.1:'+server.address().port+'/'
  assert.equal(await browse('open',{url}),url)
  assert.match(await browse('snapshot'),/0 text Name.*1 submit Apply/s)
  assert.equal(await browse('read',{limit:5}),'Hello')
  await browse('fill',{ref:0,text:'Updated'})
  // A submitted value and the element reference must survive a full idle cycle.
  if(process.argv.includes('--sleep-idle'))await new Promise(resolve=>setTimeout(resolve,9000))
  await browse('click',{ref:1})
  assert.match(await browse('read'),/^Updated/)
  console.log('MCP smoke test passed')
} finally {
  clearTimeout(timeout)
  child.stdin.end()
  server.close()
}

