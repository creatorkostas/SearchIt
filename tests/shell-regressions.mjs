// Exercise the real menus with synthetic records in an isolated desktop profile.
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {join} from 'node:path'
import {setTimeout as delay} from 'node:timers/promises'
import {profileRoot,start} from './ui.mjs'

function exercise(){
 const failures=[]
 function check(ok,label){if(!ok)failures.push(label)}
 const click=name=>[...panel.querySelectorAll('button')].find(b=>b.textContent===name).click()
 const old='https://old.test/',recent='https://recent.test/'
 const visit=url=>visited({url,title:url})
 visit(old)
 library('history')
 visit(recent)
 panel.querySelector('[title="Remove"]').click()
 check(state.history.length===1&&state.history[0][1]===recent,'remove after background visit')
 visit(old)
 library('history')
 state.history[0]=['Updated',old,state.history[0][2]]
 panel.querySelector('[title="Remove"]').click()
 check(!state.history.some(e=>e[1]===old),'remove after title change')
 state.history=[['Old',old,1],['Duplicate',recent,1]]
 library('history')
 click('Clear history')
 visit(recent)
 library('bookmarks')
 $('toast').querySelector('button').click()
 check(state.history.length===2&&state.history[0][1]===recent&&state.history[0][2]>1&&state.history[1][1]===old,'undo kept newer visits')
 check(panel.dataset.view==='bookmarks','undo kept current panel')
 check(!$('toast').childElementCount,'undo released old records')
 library('history')
 click('Clear history')
 clearData(0,{history:true})
 check(!$('toast').querySelector('button'),'clear browsing data revoked undo')
 try{check(day(1e20)==='Earlier','invalid history date')}catch{failures.push('invalid history date threw')}
 let exited=false
 state.downloads=[{id:1,path:'file.zip',url:old,got:1,state:'paused'}]
 leave(()=>{exited=true})
 check(!exited,'warn before losing a paused download')
 state.downloads[0].state='done'
 library('downloads')
 const remove=panel.querySelector('[title="Remove from this list"]')
 state.downloads=[{id:2,path:'new.zip',url:recent,got:1,state:'done'}]
 remove.click()
 check(state.downloads[0]?.id===2,'stale row spared unrelated download')
 hide()
 state.downloads=Array.from({length:200},(_,i)=>({id:i,path:'file.zip',url:old,got:1,state:i===199?'paused':i===198?'active':'done'}))
 transfer({id:200,path:'new.zip',url:recent,got:1,state:'done'})
 check(state.downloads.length===200&&[198,199,200].every(id=>state.downloads.some(d=>d.id===id)),'download limit kept unfinished transfers')
 state.downloads=[]
 const here={clientX:10,clientY:10}
 const tab=()=>{const t={id:++next,space:state.space,url:'',container:'default'};state.tabs.push(t);return t}
 const pin=tab(),member=tab()
 pin.group=member.group='Test'
 const rename=to=>{click('Rename');panel.querySelector('input').value=to;click('Rename')}
 state.folded[foldKey('Test')]=true
 groupMenu('Test',here)
 rename('Renamed')
 check(state.folded[foldKey('Renamed')]&&!state.folded[foldKey('Test')],'rename retained group collapse state')
 state.folded[foldKey('Renamed')]=true
 const previous=foldKey('Renamed')
 spaceMenu()
 rename('Work')
 check(state.folded[foldKey('Renamed')]&&!state.folded[previous],'workspace rename retained collapsed groups')
 tabMenu(pin,here)
 click('Pin')
 check(!pin.group,'pin left group')
 groupMenu('Renamed',here)
 click('Close tabs')
 check(state.tabs.includes(pin)&&!state.tabs.includes(member),'group close spared pinned tab')
 const victim=tab(),keep=tab(),selected=[],original=select
 victim.used=Date.now()+10000
 select=id=>{selected.push(id);original(id)}
 try{tabMenu(keep,here);click('Close other tabs')}finally{select=original}
 check(selected.length===1&&selected[0]===keep.id,'bulk close skipped intermediate selections')
 const stale=tab()
 Object.assign(stale,{url:old,crashed:true,mini:true,loading:true,audio:true})
 closeTab(stale.id)
 check(!closed[0].crashed&&!closed[0].mini&&!closed[0].loading&&!closed[0].audio,'reopen discarded stale page state')
 const p=tab(),q=tab(),layoutPage=layout
 state.spaces.push('Other')
 for(const t of [p,q])Object.assign(t,{space:'Other',url:old,sleep:true})
 state.splits.Other=[p.id,q.id]
 // Avoid creating native pages for the synthetic split.
 layout=()=>{}
 try{select(p.id);check(!p.sleep&&!q.sleep,'split switched workspaces before waking tabs')
  visit(old)
  const canvas=document.createElement('canvas'),ctx=canvas.getContext('2d')
  canvas.width=canvas.height=1
  const icons=['red','blue'].map(color=>{
   ctx.fillStyle=color;ctx.fillRect(0,0,1,1)
   return Array.from(atob(canvas.toDataURL().split(',')[1]),c=>c.charCodeAt(0))
  })
  for(const icon of icons)while(icon.length<256)icon.push(0)
  receive(['page',p.id,{icon:icons[0]}])
  select(keep.id)
  receive(['page',p.id,{icon:icons[1]}])
  home()
  check($('sites').querySelector('img')?.src===state.icons['old.test'],'same-size icon refresh')
  check(state.splits.Other?.join()===p.id+','+q.id,'inactive split kept its order')
  pinEverywhere(q)
  closeTab(q.id)
  check(!state.splits.Other,'closing a shared pin pruned its inactive split')
  // With layout stubbed, navigation has started but no renderer has finished yet.
  open(old);rate(2);open(recent);menu()
  check(panel.querySelector('.pace')?.textContent==='1×','navigation starts with destination speed')
  nextRate(1)
  check(state.speeds['recent.test']===1.25&&state.speeds['old.test']===2,'speed controls used the destination site')
  shut();keep.url=''
 }finally{layout=layoutPage}
 space('Temp')
 state.folded[foldKey('Test')]=true
 for(let i=0;i<22;i++)Object.assign(tab(),{url:old,loading:true})
 spaceMenu()
 const del=[...panel.querySelectorAll('button')].find(b=>b.textContent.startsWith('Delete and close'))
 del.click()
 check(closed.length===20&&!closed.some(t=>t.loading),'workspace deletion kept bounded clean reopen history')
 check(!Object.keys(state.folded).some(key=>key.startsWith('Temp\n')),'deleted workspace left no collapsed groups')
 const staleArchive=['Missing','',1]
 state.archive=[['Other',recent,2]]
 unarchive(staleArchive)
 check(state.archive[0]?.[1]===recent,'stale archive action spared unrelated record')
 state.history=[]
 visit(old)
 library('history')
 visit(recent)
 panel.querySelector('[title="Remove"]').click()
 flush()
 return failures
}

const profile='shell-fixes-'+process.pid
const app=await start(process.argv[2]||'target/debug/searchit.exe',profile,{args:['--no-ubo']})
try{
 const failures=await app.shell.js('('+exercise.toString()+')()')
 assert.deepEqual(failures,[])
 let urls
 for(let i=0;i<100;i++){
  try{urls=JSON.parse(readFileSync(join(profileRoot(profile),'session.json'),'utf8')).history.map(e=>e[1])}catch{}
  if(urls?.[0]==='https://recent.test/')break
  await delay(20)
 }
 assert.deepEqual(urls,['https://recent.test/'],'history removal persisted')
 console.log('History, clearing, downloads, pinned groups, bulk close, reopening, splits and icon refresh passed')
}finally{await app.stop()}
