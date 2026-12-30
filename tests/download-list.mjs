import assert from 'node:assert/strict'
import {start} from './ui.mjs'

const app=await start(process.argv[2]||'target/debug/searchit.exe','download-list-'+process.pid,{args:['--no-ubo']})
const {js}=app.shell
try{
 const result=await js(`(()=>{
  state.downloads=Array.from({length:200},(_,i)=>({id:i+1,path:'file-'+i+'.bin',url:'https://example.test/'+i,got:1,total:1000,state:i?'done':'active',live:true}))
  library('downloads','file')
  const search=panel.querySelector('input'),body=panel.querySelector('.body'),other=panel.querySelector('[data-download="10"]')
  search.setSelectionRange(1,3)
  body.scrollTop=500
  const scroll=body.scrollTop,times=[]
  for(let n=0;n<21;n++){
   const start=performance.now()
   transfer({id:1,state:n%2?'active':'paused',got:n})
   void panel.offsetHeight
   times.push(performance.now()-start)
  }
  return {median:times.sort((a,b)=>a-b)[10],focus:document.activeElement===search,selection:[search.selectionStart,search.selectionEnd],
   scrolled:scroll>0&&panel.querySelector('.body').scrollTop===scroll,reused:other.isConnected,
   paused:!!panel.querySelector('[data-download="1"] [title="Continue"]')}
 })()`)
 console.log('200 downloads, median ms per state change',result)
 assert.equal(result.focus,true)
 assert.deepEqual(result.selection,[1,3])
 assert.ok(result.scrolled&&result.reused&&result.paused)
 assert.equal(await js(`(()=>{
  const control=panel.querySelector('[data-download="1"] [title="Continue"]')
  control.focus()
  transfer({id:1,state:'active',got:25})
  const resumed=control.title==='Pause'&&document.activeElement===control
  transfer({id:1,state:'paused',got:25})
  return resumed&&document.activeElement===control&&control.getAttribute('aria-label')==='Continue'
 })()`),true)
 assert.equal(await js(`(()=>{
  const control=panel.querySelector('[data-download="10"] button')
  control.focus()
  transfer({id:1,state:'active',got:30})
  transfer({id:1,got:40,total:1000})
  return document.activeElement===control&&panel.querySelector('[data-download="1"] .dim').textContent==='40 B of 1.0 KB'
 })()`),true)
 assert.equal(await js(`(()=>{
  transfer({id:1,state:'active',path:'renamed.bin'})
  const hidden=!panel.querySelector('[data-download="1"]')
  transfer({id:1,state:'active',path:'file-new.bin'})
  return hidden&&panel.querySelector('[data-download="1"]').textContent.includes('file-new.bin')
 })()`),true)
 assert.equal(await js(`(()=>{
  const control=panel.querySelector('[data-download="10"] button')
  control.focus()
  transfer({id:2,path:'file-1.bin',url:'https://example.test/1',got:15,state:'active'})
  transfer({id:2,state:'done',got:1000})
  transfer({id:999,got:100,total:200})
  return document.activeElement===control&&!state.downloads.some(d=>d.id===999)
   &&!!panel.querySelector('[data-download="2"] [title="Show in folder"]')
 })()`),true)
 assert.deepEqual(await js(`(()=>{
  Array.from(panel.querySelectorAll('button')).find(b=>b.textContent==='Clear list').click()
  return [panel.querySelector('input').value,state.downloads.length,panel.querySelectorAll('[data-download]').length]
 })()`),['file',1,1])
 assert.equal(await js(`(()=>{
  state.downloads=Array.from({length:200},(_,i)=>({...state.downloads[0],id:i+1}))
  transfer({id:201,path:'file-new.bin',url:'https://example.test/new',got:0,state:'active'})
  return panel.querySelectorAll('[data-download] [title="Cancel"]').length
 })()`),201)
}finally{await app.stop()}
