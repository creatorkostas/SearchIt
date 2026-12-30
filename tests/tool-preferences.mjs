import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {join} from 'node:path'
import {setTimeout as delay} from 'node:timers/promises'
import {profileRoot,start} from './ui.mjs'

const profile='tool-preferences-'+process.pid
const launch=keep=>start(process.argv[2]||'target/debug/searchit.exe',profile,{keep,args:['--no-ubo']})
let app=await launch(false)
try{
 const {js}=app.shell
 await js(`(async()=>{
  state.updates=false;customHome()
  const file=panel.querySelector('input[type=file]'),canvas=document.createElement('canvas')
  canvas.getContext('2d').fillRect(0,0,50,100)
  const blob=await new Promise(r=>canvas.toBlob(r)),dt=new DataTransfer()
  dt.items.add(new File([blob],'test.png',{type:'image/png'}))
  file.files=dt.files
  await file.onchange()
 })()`)
 assert.ok(await js("wallpaper.startsWith('data:image/jpeg;base64,')&&state.startPage.wall==='Photo'"))
 await js(`(()=>{
  hide()
  state.startPage.clock=true;state.startPage.focus='Team notes'
  state.smartSleep=true;state.awake=['example.org']
  state.styles['example.org']='.banner{display:none}'
  const tab={...active(),id:++next,title:'Notes',url:'https://example.org/',sleep:true,group:'Projects',container:'notes'}
  state.tabs.push(tab)
  snapshots()
 })()`)
 for(let i=0;i<60&&!await js('!!savedSessions');i++)await delay(50)
 await js(`(()=>{
  panel.querySelector('input').value='Research'
  panel.querySelector('.solid').click()
  hide();flush()
 })()`)
 await delay(400)
 const state=JSON.parse(readFileSync(join(profileRoot(profile),'session.json'),'utf8'))
 const library=JSON.parse(readFileSync(join(profileRoot(profile),'snapshots.json'),'utf8'))
 assert.equal(library[0].name,'Research')
 assert.equal(library[0].tabs[0].group,'Projects')
 assert.equal(state.snapshots,undefined)
 assert(!JSON.stringify(state).includes('data:image/jpeg'))
 await app.stop();await delay(600)
 app=await launch(true)
 const check=app.shell.js
 assert.equal(await check("!!savedSessions"),false)
 await check("snapshots()")
 for(let i=0;i<60&&!await check('!!savedSessions');i++)await delay(50)
 assert.deepEqual(await check("[state.smartSleep,state.awake,state.styles['example.org'],savedSessions[0].tabs[0].container]"),[true,['example.org'],'.banner{display:none}','notes'])
 assert.ok(await check("wallpaper&&$('home').classList.contains('photo')&&$('homeWidgets').textContent.includes('Team notes')"))
 assert.equal(await check("living.has(state.tabs.at(-1).id)"),false)
 console.log('Photo, site rules, memory exceptions and workspace snapshots survived restart without waking saved tabs')
}finally{if(!app.child.killed)await app.stop()}
