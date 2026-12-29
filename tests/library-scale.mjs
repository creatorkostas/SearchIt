import {start} from './ui.mjs'
import {resolve} from 'node:path'
import assert from 'node:assert/strict'

// Use the same 200 visible rows while narrowing a 2,000-entry history.
// The old build can run the timing portion with --baseline.
const baseline=process.argv.includes('--baseline')
const startTime=performance.now()
const {shell,stop}=await start(resolve(process.argv[2]),'library-'+process.pid,{args:['--no-ubo']})
try{
 const startupMs=Math.round(performance.now()-startTime)
 const result=await shell.js(`(()=>{
  const saved=state.history
  try{
   state.history=Array.from({length:2000},(_,i)=>['Page '+i,'https://p'+i+'.example.org/page',Date.now()-i*86400000])
   library('history')
   const find=panel.querySelector('input'),filter=q=>{
    find.value=q;find.oninput()
    return panel.querySelector('.entry')
   }
   const first=filter('p'),times=[]
   for(const q of ['pa','pag','page','page ','page','pag','pa','p']){
    const t=performance.now();filter(q);void panel.offsetHeight
    times.push(performance.now()-t)
   }
   const kept=first===panel.querySelector('.entry')
   const entry=filter('page 1987')
   const exact=entry?.querySelector('button').title
   entry.lastElementChild.click()
   const removed=!filter('page 1987')&&state.history.length===1999
   filter('');const count=panel.querySelectorAll('.entry').length
   hide()
   const left=panel.querySelectorAll('*').length
   const t=active()
   for(let i=0;i<30;i++){t.group='test'+i;renderTabs(false)}
   delete t.group;renderTabs(false)
   return {kept,exact,removed,count,left,heads:heads.size,times}
  }finally{state.history=saved;hide()}
 })()`)
 assert(result)
 assert.equal(result.exact,'https://p1987.example.org/page')
 assert(result.removed)
 assert.equal(result.count,200)
 if(!baseline){
  assert(result.kept)
  assert.equal(result.left,0)
  assert.equal(result.heads,0)
 }
 console.log(JSON.stringify({startupMs,...result}))
}finally{await stop()}
