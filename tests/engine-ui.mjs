// Check blank page warm-up, address suggestions and stable tab rows.
import assert from 'node:assert/strict'
import {setTimeout as delay} from 'node:timers/promises'
import {start} from './ui.mjs'

let app
try{
 app=await start(process.argv[2]||'target/debug/searchit.exe','engine-ui-'+process.pid,{args:['--no-ubo']})
 const {js}=app.shell
 const until=async (expr,evaluate=js)=>{
  for(let i=0;i<120;i++){if(await evaluate(expr))return;await delay(100)}
  assert.fail('Timed out waiting for '+expr)
 }
 await until('warmId===active().id')
 // Typing preserves unchanged results, resets keyboard selection, and
 // updates the action and remaining matches when the URL narrows.
 assert.deepEqual(await js(`(()=>{
  const saved=state.bookmarks
  state.bookmarks=[['First','https://example.org/one'],['Second','https://example.org/two']]
  const type=q=>{address.value=q;address.oninput()}
  try{
   type('exa')
   const go=panel.firstElementChild,first=panel.children[1]
   address.onkeydown(new KeyboardEvent('keydown',{key:'ArrowDown'}))
   const selectedFirst=first.classList.contains('primary')
   type('example.org')
   const stable=go===panel.firstElementChild&&first===panel.children[1]
   const reset=go.classList.contains('primary')&&!first.classList.contains('primary')
   type('example.org/two')
   const result=[selectedFirst,stable,reset,go.lastChild.textContent,panel.childElementCount,panel.lastChild.title]
   type('no match here')
   return [...result,panel.childElementCount,go.firstChild.tagName.toLowerCase()]
  }finally{state.bookmarks=saved;type('')}
 })()`),[true,true,true,'Open',2,'https://example.org/two',1,'svg'])
 // Updating activity on a stable tab strip should keep each row in place.
 // Reordering and pinning the same objects must still move the rows.
 assert.deepEqual(await js(`(()=>{
  const first=active(),oldLayout=state.layout
  const other={...first,id:++next,title:'Second'}
  state.layout='vertical'
  state.tabs.push(other)
  try{
   render()
   const box=$('tabs'),r=tabRows.get(other),observer=new MutationObserver(()=>{})
   observer.observe(box,{childList:true})
   other.loading=true;other.title='Updated';render()
   const stable=observer.takeRecords().length===0&&r===tabRows.get(other)
   observer.disconnect()
   const changed=r.querySelector('.label').textContent==='Updated'&&!!r.querySelector('.spin')
   state.tabs.reverse();render()
   const moved=box.firstElementChild===r
   other.pin=true;render()
   const pinned=r.parentElement===$('pins')
   other.pin=false;other.loading=false;render()
   return [stable,changed,moved,pinned,r.parentElement===box&&!r.querySelector('.spin')]
  }finally{state.tabs=[first];state.layout=oldLayout;render()}
 })()`),[true,true,true,true,true])
 console.log('Warm-up, suggestions and tab rows passed')
}finally{
 await app?.stop()
}
