import assert from 'node:assert/strict'
import {createServer} from 'node:http'
import {once} from 'node:events'
import {setTimeout as delay} from 'node:timers/promises'
import {start} from './ui.mjs'

const server=createServer((req,res)=>{
 res.setHeader('content-type','text/html')
 res.end(`<!doctype html><title>${req.url}</title><style>body{background:#4876ba}</style>
 <p class="marker">uncommon needle ${req.url}</p><p class="extra">Site customization</p>
 <img src="/ads/banners/banner.jpg"><input value="not searchable">
 <script>setInterval(()=>{document.title=location.pathname+(getComputedStyle(document.querySelector('.extra')).display==='none'?' hidden':'')},150)</script>`)
}).listen(0,'127.0.0.1')
await once(server,'listening')
const origin='http://127.0.0.1:'+server.address().port
async function exercise(engine){
 const app=await start(process.argv[2]||'target/debug/searchit.exe','browser-tools-'+process.pid+engine,{args:['--no-ubo']})
 const {js}=app.shell
 const click=name=>js(`[...panel.querySelectorAll('button')].find(b=>b.textContent==='${name}').click()`)
 async function until(expr,tries=80){
  for(let n=0;n<tries;n++){if(await js(expr))return;await delay(100)}
  assert.fail(expr+' '+JSON.stringify(await js('[panel.textContent.slice(0,400),active().title,previewCard.textContent,$("toast").textContent]')))
 }
 async function page(path){
  await js(`fresh('${origin}${path}')`)
  await until(`active().title==='${path}'&&!active().loading&&!!active().servo===${engine==='servo'}`)
  return await js('active().id')
 }
 try{
  await js(`state.updates=false;chooseEngine('${engine}')`)
  const a=await page('/first'),b=await page('/second')
  await js('menu()');await click('Browser tools');await click('Browser task manager')
  await until(`panel.querySelectorAll('[data-process]').length>1&&panel.textContent.includes('${engine==='servo'?'Servo':'WebView2'}')`)
  await until(`[...panel.querySelectorAll('[data-process]')].some(r=>r.children[2].textContent.includes('%')&&r.children[3].textContent.includes('B'))`)
  await js('hide();blockingDashboard()')
  await until("panel.querySelector('.count-bar')&&panel.textContent.includes('127.0.0.1')")
  await click('Reset counts');await until("panel.textContent.includes('0 blocked requests')")
  await js(`searchTabs();const lookup=panel.querySelector('input');lookup.value='uncommon needle';lookup.oninput()`)
  await until("panel.querySelectorAll('.search-hit').length===2")
  await js("panel.querySelector('.search-hit').click()")
  await until('panel.hidden')
  await js(`select(${b});editSite('127.0.0.1');panel.querySelector('textarea').value='.extra {display:none!important}'`)
  await click('Apply changes')
  await until("active().title==='/second hidden'")
  await js("panel.querySelector('textarea').value=''")
  await click('Apply changes')
  await until("active().title==='/second'")
  await js("zapped(active(),'.extra');editSite('127.0.0.1')")
  await until("active().title==='/second hidden'")
  await click('Restore')
  await until("active().title==='/second'")
  await js('hide();split()')
  // Wait for the shell to paint the new divider before dispatching a drag.
  await js('new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(()=>done(true))))')
  const [x,y]=await js('(()=>{const r=columnBar.getBoundingClientRect();return [r.x+4,r.y+80]})()')
  for(const [type,dx,buttons] of [['mousePressed',0,1],['mouseMoved',50,1],['mouseReleased',50,0]]){
   await app.shell.cdp('Input.dispatchMouseEvent',{type,button:'left',buttons,x:x+dx,y,clickCount:1})
  }
  await until("ratio('x')>.51")
  await js("columnBar.ondblclick();columnBar.onkeydown({key:'ArrowRight',preventDefault(){}})")
  await until("shown().length===2&&shown()[0].viewWidth>shown()[1].viewWidth")
  await js("movePane(active());snapshots()")
  await until("!!panel.querySelector('input')")
  await js("panel.querySelector('input').value='Saved'")
  await click('Save workspace');await click('Restore')
  await until("state.space==='Saved'&&shown().length===2&&ratio('x')===.55")
  assert.equal(await js("state.tabs.filter(t=>t.space==='Home'&&t.url).length"),2)
  await js(`select(${b});split();state.smartSleep=true;state.awake=['127.0.0.1'];tabById(${a}).used=tabById(${a}).hiddenAt=Date.now()-120000;applyPressure({load:95})`)
  await delay(400)
  assert.ok(await js(`living.has(${a})&&!tabById(${a}).sleepRequest`))
  await js(`state.awake=[];applyPressure({load:95})`)
  await until(`tabById(${a}).sleep&&!living.has(${a})`)
  await js('fresh();customHome()');await click('Lagoon');await click('Compact')
  await js(`panel.querySelector('input[placeholder="Website address"]').value='${origin}/one'`)
  await click('Add');await js('hide()')
  assert.ok(await js(`$('sites').firstElementChild.title==='${origin}/one'&&$('home').classList.contains('compact-links')&&$('home').style.backgroundImage.includes('gradient')`))
  console.log(engine,'resources, blocker, search, site styles, splits, snapshots, memory pressure and new tab passed')
  await js(`const previewTarget=tabById(${b});beginHover(previewTarget,tabRows.get(previewTarget))`)
  await until("previewCard.querySelector('img')?.naturalWidth>0")
  await js('cancelHover()')
  assert.deepEqual(await js(`(()=>{
   const t=previewTarget
   const cached=previewCache.get(t.id)
   cached.at=performance.now();cached.used=-1
   scheduleThumbnails([t])
   const reused=!previewTimers.has(t)
   cached.at=-60000
   t.audio=true;scheduleThumbnails([t])
   const quiet=!previewTimers.has(t)
   t.audio=false;scheduleThumbnails([t])
   const resumed=previewTimers.has(t)
   forgetThumbnail(t)
   previewCache.clear()
   for(let id=1000;id<1012;id++){
    gotThumbnail({id,servo:true,url:t.url,previewToken:id},{token:id,thumbnail:'a'.repeat(460000)})
   }
   return [reused,quiet,resumed,previewCache.size,previewCache.has(1011),previewCache.has(1000)]
  })()`),[true,true,true,4,true,false])
  console.log(engine,'background thumbnail passed')
 }finally{await app.stop()}
}
try{
 for(const engine of process.argv.slice(3).length?process.argv.slice(3):['webview','servo'])await exercise(engine)
}finally{server.close();server.closeAllConnections()}
