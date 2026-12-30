import assert from 'node:assert/strict'
import {createServer} from 'node:http'
import {setTimeout as delay} from 'node:timers/promises'
import {start} from './ui.mjs'
import {inspectWindow} from './servo-window.mjs'

const server=createServer((req,res)=>{
 res.setHeader('content-type','text/html')
 res.end(`<script>window.initialSize=[innerWidth,innerHeight]</script><title>${req.url}</title><a style="display:block;height:80px" target="_blank" href="/next"><span>Next</span></a>`)
}).listen(0)
const url='http://127.0.0.1:'+server.address().port
const launch=keep=>start(process.argv[2]||'target/debug/searchit.exe','preferencesTest',{keep,args:['--no-ubo']})
let app
try{
 app=await launch(false)
 const j=expression=>app.shell.js(expression)
 async function until(expression){
  for(let i=0;i<100;i++){if(await j(expression))return;await delay(80)}
  assert.fail(expression)
 }
 await j(`open('${url}/start')`)
 await until("active().title==='/start'")
 const page=await app.connect('native-default',t=>t.url.endsWith('/start'))
 assert.deepEqual(await page.js('initialSize'),await j('[active().viewWidth,active().viewHeight]'))
 const click=async button=>{
  for(const type of ['mousePressed','mouseReleased'])
   await page.cdp('Input.dispatchMouseEvent',{type,button,x:18,y:15,clickCount:1})
 }
 await click('middle')
 await until('state.tabs.length===2')
 assert.equal(await j('active().url'),url+'/start')
 assert.equal(await j('state.tabs.at(-1).url'),url+'/next')
 await click('left')
 await until("state.tabs.length===3&&active().title==='/next'")
 const next=await app.connect('native-default',t=>t.url.endsWith('/next'))
 assert.deepEqual(await next.js('initialSize'),await j('[active().viewWidth,active().viewHeight]'))
 await j('settings();settings()')
 assert.equal(await j("active().settings&&panel.hidden&&!$('preferences').hidden&&state.tabs.length===4"),true)
 await j(`for(const b of document.querySelectorAll('#preferences .seg button'))if(['Wide','Roomy','Square'].includes(b.textContent))b.click()`)
 assert.deepEqual(await j("[state.sidebar,state.tabHeight,state.corner]"),[296,44,0])
 await j("document.querySelector('#preferences nav button:nth-of-type(2)').click()")
 assert.equal(await j("$('preferences').innerText.includes('Search engine')"),true)
 await j('flush()')
 await delay(500)
 await app.stop()
 app=await launch(true)
 assert.deepEqual(await app.shell.js("[active().settings,state.sidebar,state.tabHeight,state.corner]"),[true,296,44,0])
 await app.shell.js('actions.New()')
 assert.equal(await app.shell.js("!active().settings&&!$('home').hidden"),true)
 if(await j('servoHere')){
  await j(`chooseEngine('servo');open('${url}/servo')`)
  await until("active().servo&&active().title==='/servo'&&!active().loading")
  // The renderer publishes its first hit-test data after the load event.
  await delay(500)
  const count=await j('state.tabs.length')
  await inspectWindow(app.child.pid,`
   $pt=[IntPtr]((48 -shl 16) -bor 70)
   [void][Motion]::PostMessage($h,512,[IntPtr]0,$pt)
   [void][Motion]::PostMessage($h,519,[IntPtr]16,$pt)
   [void][Motion]::PostMessage($h,520,[IntPtr]0,$pt)
   "true"`)
  await until('state.tabs.length==='+ (count+1))
  assert.equal(await j('active().url'),url+'/servo')
  assert.equal(await j('state.tabs.at(-1).url'),url+'/next')
  console.log('Servo middle-click passed')
 }
 console.log('Background links, foreground popups, settings and session restore passed')
}finally{
 server.close()
 if(app?.child.exitCode===null)await app.stop()
}
