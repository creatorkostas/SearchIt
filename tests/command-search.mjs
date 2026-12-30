import assert from 'node:assert/strict'
import {start} from './ui.mjs'

const app=await start(process.argv[2]||'target/debug/searchit.exe','command-search-'+process.pid,{args:['--no-ubo']})
try{
 const result=await app.shell.js(`(()=>{
  const t=active(),url=i=>'https://search.test/'+i
  const list=Array.from({length:10000},(_,i)=>['Fixture '+i,url(i)])
  state.bookmarks=list
  // Exercise the toolbar without navigating to synthetic URLs.
  const times=[]
  for(let n=0;n<9;n++){
   const start=performance.now()
   for(let i=0;i<200;i++){t.url=url(9999+i%3);toolbar()}
   times.push(performance.now()-start)
  }
  const marked=()=>$('star').classList.contains('on')
  const absent=!marked()
  t.url=url(9999);toolbar()
  const present=marked()
  t.url='';state.bookmarks=list.slice(0,12)
  state.tabs.push(...state.bookmarks.slice(0,5).map(([title,url],i)=>({id:++next,title,url,space:t.space,used:i})))
  commandBar()
  const input=panel.querySelector('input');input.value='fixture';input.oninput()
  const rows=Array.from(panel.querySelectorAll('.bar-list button'),b=>b.textContent)
  const tabs=rows.slice(0,5).map(text=>text.match(/Fixture (\\d+)/)?.[1])
  const pages=rows.slice(5,-1).map(text=>text.match(/Fixture (\\d+)/)?.[1])
  const regular=matches('fixture').map(b=>b[0])
  shut()
  t.url=url(11);toolbar()
  const replaced=marked()
  library('bookmarks','fixture 11')
  panel.querySelector('[title="Remove"]').click()
  const removed=!marked()
  merge({bookmarks:[['Fixture 11',url(11)]]})
  const imported=marked()
  t.url=''
  library('bookmarks','fixture 11')
  panel.querySelector('[title="Remove"]').click()
  merge({bookmarks:[['Fixture 12',url(12)]]})
  t.url=url(11);toolbar()
  const swapped=!marked()
  t.url='';shut()
  return {median:times.sort((a,b)=>a-b)[4],absent,present,replaced,removed,imported,swapped,tabs,pages,regular}
 })()`)
 console.log('200 toolbar updates with 10,000 bookmarks, median ms',result.median)
 assert.ok(result.absent&&result.present&&result.replaced&&result.removed&&result.imported&&result.swapped)
 assert.deepEqual(result.tabs,['4','3','2','1','0'])
 assert.deepEqual(result.regular,Array.from({length:7},(_,i)=>'Fixture '+i))
 assert.deepEqual(result.pages,['5','6','7','8','9','10','11'])
}finally{await app.stop()}
