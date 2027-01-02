// A stale idle reply must never discard a page that has just been selected.
import assert from 'node:assert/strict'
import {once} from 'node:events'
import {createServer} from 'node:http'
import {setTimeout as delay} from 'node:timers/promises'
import {start} from './ui.mjs'

let ticks=0
const server=createServer((q,r)=>{
 if(q.url==='/tick'){ticks++;return r.end()}
 r.setHeader('content-type','text/html')
 r.end('<title>'+q.url+'</title><h1>Active page</h1><input><script>window.kept=Math.random();setInterval(()=>fetch("/tick"),100)</script>')
}).listen(0,'127.0.0.1')
await once(server,'listening')
const origin='http://127.0.0.1:'+server.address().port
const app=await start(process.argv[2]||'target/debug/searchit.exe','idle-pages-'+process.pid,{args:['--no-ubo']})
const {js}=app.shell
async function until(expr){
 for(let i=0;i<400;i++){if(await js(expr))return;await delay(100)}
 assert.fail(expr+' '+JSON.stringify(await js('({tab:active()})')))
}
try{
  await js("fresh('"+origin+"/webview')")
  await until("active().title==='/webview'&&!active().loading")
  const id=await js('active().id')
  await js('fresh()')
  const page='tabById('+id+')'
  await js(`${page}.used=1;${page}.audio=true;sleepUnused();receive(['idle',${id}])`)
  assert(await js(`living.has(${id})&&!${page}.sleep`))
  await js(`${page}.audio=false;select(${id});receive(['idle',${id}])`)
  assert(await js(`living.has(${id})&&active()===${page}&&!${page}.sleep`))
  // Hidden for over five minutes, the page pauses. It still answers a search and continues when shown.
  await js(`fresh();${page}.used=${page}.hiddenAt=Date.now()-6*60000;sleepUnused()`)
  const stopped=async()=>{await delay(1500);const before=ticks;await delay(3000);return ticks-before}
  assert.equal(await stopped(),0,'the paused page still runs')
  assert(await js(`living.has(${id})&&!${page}.sleep`))
  await js(`{const old=receive;window.found=null;receive=v=>{if(v[0]==='page'&&v[2]?.tabSearch!==undefined)window.found=v[2].tabSearch;return old(v)};send('tab-search',{id:${id},token:1,query:'active'})}`)
  await until('window.found')
  await js(`sleepUnused()`)
  assert.equal(await stopped(),0,'the searched page did not pause again')
  await js(`select(${id})`)
  const paused=ticks
  for(let i=0;i<50&&ticks<=paused;i++)await delay(100)
  assert(ticks>paused,'the page did not continue')
  // So do the panes of a minimized window.
  await js("send('minimize')")
  await until('minimized')
  await js(`${page}.used=${page}.hiddenAt=Date.now()-6*60000;sleepUnused()`)
  assert.equal(await stopped(),0,'the minimized page still runs')
  await js(`receive(['minimized',false]);fresh();${page}.used=${page}.hiddenAt=1;sleepUnused()`)
  await until(`!living.has(${id})&&${page}.sleep`)
  await js(`select(${id})`)
  await until(`living.has(${id})&&!active().sleep&&!active().loading&&!active().crashed`)
  await js('closeTab(active().id)')
 console.log('Audio protection, stale idle replies, pause, sleep and wake passed')
}finally{await app.stop();server.close()}
