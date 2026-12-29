import {start} from './ui.mjs'
import {resolve} from 'node:path'
import {createServer} from 'node:http'
import {once} from 'node:events'
import {setTimeout as delay} from 'node:timers/promises'
import assert from 'node:assert/strict'

// Two separate documents on the same tab should each get one fallback offer.
const server=createServer((req,res)=>{
 res.setHeader('content-type','text/html')
 res.end(`<!doctype html><title>${req.url}</title><p>Testing media recovery across page changes.</p>
 <script>onload=()=>{console.debug('searchit:cannot-play 12 false');console.debug('searchit:cannot-play 12 false')}</script>`)
}).listen(0,'127.0.0.1')
await once(server,'listening')
const {shell,stop}=await start(resolve(process.argv[2]),'media-retry-'+process.pid)
try{
 await shell.js("chooseEngine('servo');window.offers=[];const originalToast=toast;toast=(text,...rest)=>{if(text==='Playback stopped in Servo')offers.push(active().id);originalToast(text,...rest)}")
 await delay(1200)
 const id=await shell.js('active().id')
 for(const n of [1,2]){
  await shell.js("open('http://127.0.0.1:"+server.address().port+"/"+n+"')")
  for(let i=0;i<80&&await shell.js('offers.length')<n;i++)await delay(100)
  await delay(250)
  assert(await shell.js('active().servo&&!active().crashed'))
  assert.deepEqual(await shell.js('offers'),Array(n).fill(id))
 }
 // A one-page fallback must survive reopening the closed tab without changing site preferences.
 await shell.js(`window.recoveredIds=[];const previousReceive=receive
  receive=message=>{
   previousReceive(message)
   if(message[0]==='loaded'&&message[1]===active()?.id&&active().web&&!active().servo)recoveredIds.push(message[1])
  };0`)
 const recovered="recoveredIds.includes(active().id)&&active().title==='/2'&&!active().loading&&!active().crashed"
 const waitForRecovery=async()=>{
  for(let i=0;i<150;i++){if(await shell.js(recovered))return;await delay(100)}
  assert.fail('WebView2 did not recover the page')
 }
 await shell.js("$('toast').querySelector('button').click()")
 await waitForRecovery()
 await shell.js('closeTab(state.active);reopen()')
 assert(await shell.js('active().web&&!active().servo'),'reopening lost the WebView2 fallback')
 await waitForRecovery()
 assert(await shell.js("!state.webSites.includes('127.0.0.1')"))
 console.log('ok: one recovery offer per document and WebView2 fallback survives reopening')
}finally{server.close();server.closeAllConnections();await stop()}
