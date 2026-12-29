// Only unused warm-ups may exit. Once a container has loaded a page,
// closing its last tab must preserve session cookies across idle periods.
import assert from 'node:assert/strict'
import {execFileSync} from 'node:child_process'
import {once} from 'node:events'
import {createServer} from 'node:http'
import {setTimeout as delay} from 'node:timers/promises'
import {start} from './ui.mjs'

const server=createServer((req,res)=>{
 res.setHeader('content-type','text/html')
 res.setHeader('cache-control','no-store')
 if(req.url==='/first')res.setHeader('set-cookie','visit=here; Path=/; HttpOnly')
 res.end('<title>'+req.url+(req.headers.cookie==='visit=here'?' remembered':'')+'</title><h1>Ready</h1>')
}).listen(0,'127.0.0.1')
await once(server,'listening')
const origin='http://127.0.0.1:'+server.address().port
let app
try{
 app=await start(process.argv[2]||'target/debug/searchit.exe','standby-'+process.pid,{args:['--no-ubo']})
 const {js}=app.shell
 const until=async expr=>{
  for(let i=0;i<150;i++){if(await js(expr))return;await delay(100)}
  assert.fail('Timed out waiting for '+expr)
 }
 const helper=()=>execFileSync('powershell',['-NoProfile','-Command',
  `(Get-CimInstance Win32_Process -Filter "Name='searchit-servo.exe' and ParentProcessId=${app.child.pid}").ProcessId -join ' '`
 ],{encoding:'utf8'}).trim()
 await until('warmId===active().id')
 await until('warmId==null')
 await js(`open('${origin}/web')`)
 await until('active().title==="/web"&&!active().servo&&!active().loading')
 await js("closeTab(active().id);chooseEngine('servo')")
 await delay(1500)
 assert.match(helper(),/^\d+$/)
 await delay(9000)
 assert.equal(helper(),'','a speculative helper should exit')
 await js(`fresh('${origin}/first')`)
 await until('active().title==="/first"&&active().servo&&!active().loading')
 const pid=helper()
 assert.match(pid,/^\d+$/)
 for(let i=0;i<2;i++){
  await js('closeTab(active().id)')
  await delay(9500)
  assert.equal(helper(),pid)
  if(i===1){
   await js('focusAddress()')
   await delay(450)
  }
  await js(`fresh('${origin}/again${i}')`)
  await until(`active().title==="/again${i} remembered"&&active().servo&&!active().loading`)
 }
 console.log('Warm-up expiry, WebView2 navigation and Servo session reuse passed')
}finally{
 await app?.stop()
 server.close()
}
