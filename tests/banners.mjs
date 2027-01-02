// Auto-reject finds banners at any time. With its Labs setting it rests after 30 seconds, until the
// address changes. Back shows the last page as it was.
import assert from 'node:assert/strict'
import {once} from 'node:events'
import {createServer} from 'node:http'
import {setTimeout as delay} from 'node:timers/promises'
import {start} from './ui.mjs'

const server=createServer((q,r)=>{
 r.setHeader('content-type','text/html')
 r.end(`<title>${q.url}</title><div id=feed></div><script>
  window.rejected=0;window.kept=Math.random()
  addEventListener('pageshow',e=>window.restored=e.persisted)
  window.banner=()=>{const d=document.createElement('div');d.id='cookie-banner';d.setAttribute('role','dialog');d.innerHTML='We use cookies <button>Reject all</button>';d.querySelector('button').onclick=()=>{rejected++;d.remove()};document.body.append(d)}
  // A busy page: many elements whose classes keep changing.
  feed.innerHTML='<div class="card popup-item"><p class=text>Text</p></div>'.repeat(1500)
  if(location.pathname==='/busy')setInterval(()=>{for(const e of feed.children)e.classList.toggle('on')},100)
 </script>`)
}).listen(0,'127.0.0.1')
await once(server,'listening')
const origin='http://127.0.0.1:'+server.address().port
async function run(brief){
 const app=await start(process.argv[2]||'target/debug/searchit.exe',`banners-${brief}-${process.pid}`,{args:['--no-ubo']})
 const {js}=app.shell
 const until=async(f,what)=>{for(let i=0;i<100;i++){if(await f())return;await delay(100)}assert.fail(what)}
 try{
  if(brief){
   await js(`settings();[...$('preferences').querySelectorAll('nav button')].find(b=>b.textContent==='Labs').click()`)
   await js(`[...[...$('preferences').querySelectorAll('.set')].find(r=>r.textContent.includes('Stop looking for banners')).querySelectorAll('button')].find(b=>b.textContent==='On').click()`)
   assert.equal(await js('state.briefReject'),true)
  }
  await js(`fresh('${origin}/busy')`)
  await until(()=>js("active().title==='/busy'&&!active().loading"),'page did not open')
  const page=await app.connect('native-default',t=>t.url.endsWith('/busy'))
  const rejected=async n=>{await until(async()=>await page.js('rejected')===n,'banner '+n+' was not rejected')}
  const cost=async()=>{
   const at=async()=>(await page.cdp('Performance.getMetrics')).metrics.find(m=>m.name==='TaskDuration').value
   await page.cdp('Performance.enable');const from=await at();await delay(5000);return (await at()-from)/5
  }
  await page.js('banner()');await rejected(1)
  const early=await cost()
  await delay(28000)
  const late=await cost()
  await page.js('banner()')
  if(brief){
   await delay(1500)
   assert.equal(await page.js('rejected'),1,'auto-reject did not rest')
   await page.js("history.pushState(0,'','/busy?next')")
  }
  await rejected(2)
  await js(`open('${origin}/second')`)
  await until(()=>js("active().title==='/second'&&!active().loading"),'second page did not open')
  await js("nav('back')")
  await until(()=>page.js('window.restored===true'),'Back loaded the page again')
  return {early,late}
 }finally{await app.stop()}
}
try{
 const [always,brief]=await Promise.all([run(false),run(true)])
 const show=r=>`${(r.early*100).toFixed(1)}% then ${(r.late*100).toFixed(1)}%`
 assert(brief.late<always.late,'resting saved nothing')
 console.log(`Banners passed. Main thread of a busy page: always ${show(always)}, with rest ${show(brief)}`)
}finally{server.close()}
