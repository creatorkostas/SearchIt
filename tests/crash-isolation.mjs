// Fail only a browser process in this isolated test profile.
import assert from 'node:assert/strict'
import {execFileSync} from 'node:child_process'
import {once} from 'node:events'
import {createServer} from 'node:http'
import {setTimeout as delay} from 'node:timers/promises'
import {start,profileRoot} from './ui.mjs'
import {join} from 'node:path'

const hits=new Map()
const server=createServer((req,res)=>{
 hits.set(req.url,(hits.get(req.url)||0)+1)
 res.writeHead(200,{'content-type':'text/html','cache-control':'no-store'})
 res.end('<title>'+req.url+'</title><input>')
}).listen(0,'127.0.0.1')
await once(server,'listening')
const origin='http://127.0.0.1:'+server.address().port
const profile='crash-isolation-'+process.pid
const app=await start(process.argv[2]||'target/debug/searchit.exe',profile,{args:['--no-ubo']})
const {js}=app.shell
async function until(expr){
 for(let i=0;i<120;i++){if(await js(expr))return;await delay(100)}
 assert.fail(expr+' '+JSON.stringify(await js('state.tabs')))
}
async function page(path,container,servo=false){
 const url=(servo?origin.replace('127.0.0.1','localhost'):origin)+path
 await js(`fresh('${url}','${container}')`)
 await until(`active().title==='${path}'&&!active().loading&&!!active().servo===${servo}`)
 return await js('active().id')
}
try{
 await js("state.updates=false;state.webSites=['127.0.0.1'];chooseEngine('servo')")
 const first=await page('/first','test'),second=await page('/second','test')
 const kept=await page('/kept','other'),servo=await page('/servo','default',true)
 const other=await app.connect('native-other',t=>t.url===origin+'/kept')
 await other.js("document.querySelector('input').value='unfinished'")
 await js(`panes=[${first},${second},${kept},${servo}];render()`)
 const folder=join(profileRoot(profile),'native-test').replaceAll("'","''")
 const ids=execFileSync('powershell',['-NoProfile','-Command',`
  (Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe' AND ParentProcessId=${app.child.pid}" |
   Where-Object { $_.CommandLine.Contains('${folder}') -and !$_.CommandLine.Contains('--type=') }).ProcessId -join ' '`],{encoding:'utf8'}).trim()
 assert.match(ids,/^[1-9]\d+$/,'expected exactly one test-owned WebView2 browser')
 process.kill(Number(ids))
 await until(`tabById(${first}).crashed&&tabById(${second}).crashed`)
 assert.deepEqual(await js('state.tabs.filter(t=>t.crashed).map(t=>t.id)'),[first,second])
 assert.deepEqual(await js('shown().map(t=>t.id)'),[kept,servo])
 assert.equal(await other.js("document.querySelector('input').value"),'unfinished')
 await js(`select(${first});$('revive').click()`)
 await until(`!active().crashed&&!active().loading&&living.has(${first})`)
 for(let n=0;n<80&&hits.get('/first')<2;n++)await delay(100)
 assert.equal(hits.get('/first'),2)
 assert.equal(hits.get('/kept'),1)
 assert.equal(hits.get('/servo'),1)
 assert.equal(await other.js("document.querySelector('input').value"),'unfinished')
 console.log('WebView2 failure isolated to its container, unaffected split panes kept their state')
 // Both Servo pages must leave the layout together. Rendering between individual
 // notifications would recreate a sibling before its failure was processed.
 const sibling=await page('/sibling','default',true)
 await js(`panes=[${servo},${kept},${sibling}];select(${kept})`)
 const helper=execFileSync('powershell',['-NoProfile','-Command',`
  (Get-CimInstance Win32_Process -Filter "Name='searchit.exe' AND CommandLine LIKE '%--servo-renderer %' AND ParentProcessId=${app.child.pid}" |
   Where-Object { $_.CommandLine.Contains('${join(profileRoot(profile),'servo-default').replaceAll("'","''")}') }).ProcessId -join ' '`],{encoding:'utf8'}).trim()
 assert.match(helper,/^[1-9]\d+$/,'expected one test-owned Servo helper')
 process.kill(Number(helper))
 await until(`tabById(${servo}).crashed&&tabById(${sibling}).crashed`)
 assert.deepEqual(await js('shown().map(t=>t.id)'),[kept])
 await delay(800)
 assert.equal(hits.get('/servo'),1)
 assert.equal(hits.get('/sibling'),1)
 assert.equal(await other.js("document.querySelector('input').value"),'unfinished')
 await js(`select(${servo});$('revive').click()`)
 await until(`!active().crashed&&!active().loading&&living.has(${servo})`)
 for(let n=0;n<80&&hits.get('/servo')<2;n++)await delay(100)
 assert.equal(hits.get('/servo'),2)
 assert.equal(hits.get('/sibling'),1)
 console.log('Servo split panes failed together and only the requested page reloaded')
}finally{await app.stop();server.close();server.closeAllConnections()}
