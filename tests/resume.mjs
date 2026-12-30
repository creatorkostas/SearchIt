// Run with matching desktop and Servo builds. All pages and media are local.
import assert from 'node:assert/strict'
import {once} from 'node:events'
import {readFileSync,mkdtempSync,rmSync} from 'node:fs'
import {tmpdir} from 'node:os'
import {join} from 'node:path'
import {createServer} from 'node:http'
import {setTimeout as delay} from 'node:timers/promises'
import {start} from './ui.mjs'

const root=mkdtempSync(join(tmpdir(),'searchit-resume-'))
process.env.LOCALAPPDATA=root
const film=readFileSync(new URL('./media/plain.mp4',import.meta.url))
const visits=new Map()
const server=createServer((req,res)=>{
 if(req.url==='/film.mp4'){
  const from=+(req.headers.range?.match(/bytes=(\d+)/)?.[1]||0)
  res.writeHead(req.headers.range?206:200,{'content-type':'video/mp4','accept-ranges':'bytes','content-length':film.length-from,
   ...(req.headers.range?{'content-range':'bytes '+from+'-'+(film.length-1)+'/'+film.length}:{})})
  return res.end(film.subarray(from))
 }
 const visit=(visits.get(req.url)||0)+1
 visits.set(req.url,visit)
 res.writeHead(200,{'content-type':'text/html','cache-control':'no-store'})
 if(!req.url.startsWith('/watch'))return res.end(`<!doctype html><title>${req.url}</title><input>`)
 res.end(`<!doctype html><style>body{height:6000px}</style>
 ${visit===2?'<audio src="/film.mp4" preload="auto"></audio>':''}
 <video src="/film.mp4" preload="auto" width=320></video><script>
 const v=document.querySelector('video')
 onload=()=>{if(${visit}===1)scrollTo(0,875)}
 v.onloadedmetadata=()=>{if(${visit}===1)v.currentTime=1.5}
 setInterval(()=>document.title=document.querySelector('audio')?.currentTime>0?'Wrong media':
  [${visit},Math.round(scrollY),Math.round(v.currentTime*10),v.playbackRate].join('/'),100)
 </script>`)
}).listen(0,'127.0.0.1')
await once(server,'listening')
const origin='http://127.0.0.1:'+server.address().port
const exe=process.argv[2]||'target/debug/searchit.exe'
let app,js
async function launch(profile,keep=false){
 app=await start(exe,profile,{keep,args:['--no-ubo']})
 js=app.shell.js
}
async function until(expr){
 for(let n=0;n<120;n++){if(await js(expr))return;await delay(100)}
 throw Error(expr+' '+JSON.stringify(await js('[state.tabs,shown().map(t=>t.id),state.speeds,state.splits,$("toast").textContent]')))
}
async function stop(){
 await js('flush()');await delay(400);await app.stop();app=null;await delay(900)
}
async function page(path){
 await js(`fresh('${origin}${path}')`)
 await until(`active().title==='${path}'&&!active().loading`)
 return await js('state.active')
}
try{
 for(const engine of (process.argv[3]?[process.argv[3]]:['webview','servo'])){
  const profile='resume-'+engine+'-'+process.pid
  await launch(profile)
  if(engine==='servo')assert.equal(await js('servoHere'),true,'missing Servo build')
  await js(`state.updates=false;chooseEngine('${engine}')`)
  const raw=origin+'/a?utm_source=x&v=1%202&v=A+B&%67clid=ad&FBCLID=x#part?utm_term=x'
  const clean=origin+'/a?v=1%202&v=A+B#part?utm_term=x'
  assert.equal(await js(`cleanLink('${raw}')`),clean)
  assert.equal(await js(`cleanLink('https://x.test/path?utm_a=x&sig=123')`),'https://x.test/path?utm_a=x&sig=123')
  assert.equal(await js(`cleanLink('https://x.test/path?utm_a=x#section')`),'https://x.test/path#section')
  await js(`open('${raw}')`)
  await until(`active().url==='${raw}'&&!active().loading&&!!active().title`)
  // Simulate copying without changing the Windows clipboard.
  assert.equal(await js(`(()=>{
    address.value=active().url;address.select()
    const data=new DataTransfer()
    address.dispatchEvent(new ClipboardEvent('copy',{clipboardData:data,cancelable:true}))
    return data.getData('text/plain')
  })()`),clean)
  assert.equal(await js(`(()=>{
    address.setSelectionRange(0,5)
    return address.dispatchEvent(new ClipboardEvent('copy',{clipboardData:new DataTransfer(),cancelable:true}))
  })()`),true)
  assert.equal(await js('active().url'),raw)
  const url=origin+'/watch-'+engine
  await js(`open('${url}')`)
  await until(`!!active().servo===${engine==='servo'}&&active().title==='1/875/15/1'&&!active().loading`)
  const watch=await js('state.active')
  await js('rate(1.5)')
  await until("active().title==='1/875/15/1.5'")
  const a=await page('/a'),b=await page('/b')
  await until("active().rate===1.5")
  await js(`addPane(tabById(${a}));tabById(${watch}).used=0;sleepUnused()`)
  await until(`tabById(${watch}).sleep&&tabById(${watch}).resume?.y===875`)
  await js("space('Work')")
  const c=await page('/c'),d=await page('/d')
  await js(`addPane(tabById(${c}))`)
  await stop()
  await launch(profile,true)
  await until(`shown().map(t=>t.id).join()==='${d},${c}'&&shown().every(t=>living.has(t.id))`)
  await js(`select(${b})`)
  assert.deepEqual(await js('shown().map(t=>t.id)'),[b,a])
  await js(`fresh('${origin.replace('127.0.0.1','localhost')}/other-site')`)
  await until("active().title==='/other-site'&&!active().loading&&active().rate===1")
  await js('closeTab(state.active)')
  await js(`select(${watch})`)
  await until("active().title==='2/875/15/1.5'&&!active().sleep&&!active().resume")
  await js(`select(${b});hibernate(tabById(${watch}))`)
  await until(`tabById(${watch}).sleep`)
  await js(`archive([tabById(${watch})]);unarchive(state.archive[0])`)
  const restored=await js('state.active')
  await until("active().title==='3/875/15/1.5'")
  await js('rate(1)')
  await until("active().title==='3/875/15/1'&&!Object.keys(state.speeds).length")
  await js('nav("reload")')
  await until("active().title.startsWith('4/')&&active().title.endsWith('/0/1')")
  await js(`select(${a});hibernate(tabById(${restored}));select(${restored})`)
  await delay(400)
  assert.equal(await js('!active().sleep&&living.has(state.active)'),true)
  if(engine==='webview'){
   await js(`select(${a})`)
   const form=await app.connect('native-default',t=>t.url===origin+'/a')
   await form.js("document.querySelector('input').focus()")
   await form.cdp('Input.insertText',{text:'unfinished'})
   const sleepPane=`tabMenu(tabById(${a}),{clientX:10,clientY:10});[...panel.querySelectorAll('button')].find(e=>e.textContent==='Put to sleep').click()`
   await js(`select(${b});${sleepPane}`)
   await until(`!tabById(${a}).sleepRequest`)
   assert.equal(await js(`!tabById(${a}).sleep&&living.has(${a})`),true)
   assert.deepEqual(await js('shown().map(t=>t.id)'),[b,a],'refused sleep kept the split')
   await form.js("document.querySelector('input').value=''")
   await js(sleepPane)
   await until(`tabById(${a}).sleep&&shown().length===1`)
  }
  console.log(engine,'clean links, split layouts, sleep, media position, per-site speed and reset passed')
  await stop()
 }
}finally{
 await app?.stop()
 server.close();server.closeAllConnections()
 rmSync(root,{recursive:true,force:true,maxRetries:10,retryDelay:250})
}
