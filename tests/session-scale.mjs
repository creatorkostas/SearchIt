import {start,profileRoot} from './ui.mjs'
import {resolve} from 'node:path'
import {readFileSync} from 'node:fs'
import {setTimeout as delay} from 'node:timers/promises'
import assert from 'node:assert/strict'
// Synthetic tab records only. No external pages load. Timings are medians
// of five batches (10 recent/sleep scans, 100 address edits or 150 home updates) and seven
// session saves measured through the on-disk round trip.
const builds=process.argv.slice(2)
if(!builds.length)builds.push('target/debug/searchit.exe')
for(const [index,build] of builds.entries()){
 const profile='session-scale-'+process.pid+'x'+index
 const {shell,stop}=await start(resolve(build),profile,{args:['--no-ubo']})
 try{
 const timings=await shell.js(`(()=>{
  state.history=Array.from({length:2000},(_,i)=>['Page '+i,'https://p'+i+'.example.org/a?x='+i,Date.now()])
  state.bookmarks=state.history.slice(0,20)
  for(let i=0;i<999;i++)state.tabs.push({id:++next,title:'Tab '+i,url:state.history[i][1],container:'default',space:state.space})
  state.active=state.tabs.at(-1).id
  for(const t of state.tabs)t.used=Date.now()
  home()
  const run=(n,f)=>{const a=[];for(let i=0;i<5;i++){const start=performance.now();for(let j=0;j<n;j++)f();a.push(performance.now()-start)}return +a.sort((a,b)=>a-b)[2].toFixed(2)}
  const recentMs=run(10,recent),sleepMs=run(10,sleepUnused)
  state.active=state.tabs[0].id
  const homeMs=run(150,home)
  const queries=['ex','exa','exam','example','example.','example.o','example.or','example.org','page 19','page 191']
  let step=0
  const addressMs=run(100,()=>{
   address.value=queries[step++%queries.length]
   address.oninput()
   if(step%queries.length===0)void panel.offsetHeight
  })
  address.value='';address.oninput()
  state.bookmarks[0]=['Updated','https://new-site.example.com/']
  state.history[0]=state.bookmarks[0]
  home()
  const hit=$('sites').textContent.includes('new-site.example.com')
  state.history[1]=['braces } \\" and emoji 🌐','https://example.com/',Date.now()]
  return {recentMs,sleepMs,homeMs,addressMs,hit}
 })()`)
 assert(timings?.hit)
 await delay(350)
 const saved=resolve(profileRoot(profile),'session.json')
 const lat=[]
 for(let i=0;i<7;i++){
  const sent=performance.now()
  await shell.js('state.benchIndex='+i+';flush()')
  let record
  for(let j=0;j<800;j++){
   try{record=JSON.parse(readFileSync(saved,'utf8'));if(record.benchIndex===i)break}catch{}
   await delay(2)
  }
  lat.push(performance.now()-sent)
  assert.equal(record.benchIndex,i);assert.equal(record.tabs.length,1000);assert.equal(record.history.length,2000)
  assert.equal(record.history[1][0],'braces } " and emoji 🌐')
 }
 console.log({build,...timings,saveMs:+lat.sort((a,b)=>a-b)[3].toFixed(2)})
 }finally{await stop()}
}
