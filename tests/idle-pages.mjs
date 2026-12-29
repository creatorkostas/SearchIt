// A stale idle reply must never discard a page that has just been selected.
import assert from 'node:assert/strict'
import {once} from 'node:events'
import {createServer} from 'node:http'
import {setTimeout as delay} from 'node:timers/promises'
import {start} from './ui.mjs'

const server=createServer((q,r)=>{
 r.setHeader('content-type','text/html')
 r.end('<title>'+q.url+'</title><h1>Active page</h1><input>')
}).listen(0,'127.0.0.1')
await once(server,'listening')
const origin='http://127.0.0.1:'+server.address().port
const app=await start(process.argv[2]||'target/debug/searchit.exe','idle-pages-'+process.pid,{args:['--no-ubo']})
const {js}=app.shell
async function until(expr){
 for(let i=0;i<400;i++){if(await js(expr))return;await delay(100)}
 assert.fail(expr+' '+JSON.stringify(await js('({tab:active(),web:state.web,servoHere})')))
}
try{
 for(const engine of ['webview','servo']){
  await js("chooseEngine('"+engine+"')")
  if(engine==='servo')await delay(1200)
  await js("fresh('"+origin+"/"+engine+"')")
  await until("active().title==='/"+engine+"'&&!active().loading&&!!active().servo==="+(engine==='servo'))
  const id=await js('active().id')
  await js('fresh()')
  const page='tabById('+id+')'
  await js(`${page}.used=1;${page}.audio=true;sleepUnused();receive(['idle',${id}])`)
  assert(await js(`living.has(${id})&&!${page}.sleep`))
  await js(`${page}.audio=false;select(${id});receive(['idle',${id}])`)
  assert(await js(`living.has(${id})&&active()===${page}&&!${page}.sleep`))
  await js(`fresh();${page}.used=1;sleepUnused()`)
  await until(`!living.has(${id})&&${page}.sleep`)
  await js(`select(${id})`)
  await until(`living.has(${id})&&!active().sleep&&!active().loading&&!active().crashed`)
  await js('closeTab(active().id)')
 }
 console.log('Audio protection, stale idle replies, sleep and wake passed on both engines')
}finally{await app.stop();server.close()}
