// Close only the test process through Windows while the shell has a pending save.
import assert from 'node:assert/strict'
import {execFileSync} from 'node:child_process'
import {once} from 'node:events'
import {DatabaseSync} from 'node:sqlite'
import {join} from 'node:path'
import {setTimeout as delay} from 'node:timers/promises'
import {profileRoot,savedSession,start} from './ui.mjs'

const profile='close-test-'+process.pid
const app=await start(process.argv[2]||'target/debug/searchit.exe',profile,{args:['--no-ubo']})
const saved=()=>savedSession(profile)
try{
 const {js}=app.shell
 await js("state.updates=false;flush();state.checkpoint=1;window.changes=setInterval(save,20)")
 // Continuous updates must not starve the trailing session write.
 await delay(1500)
 assert.equal(saved().checkpoint,1,'session was not saved during continuous updates')
 await js('clearInterval(changes)')
 // Player title updates share one timer. An ordinary edit must still go
 // straight through the short debounce instead of waiting for that timer.
 assert(await js(`(()=>{
  flush();state.checkpoint=2;saveTitle()
  const pending=timer
  for(let i=0;i<20;i++)saveTitle()
  if(timer!==pending)return false
  save();return pending!==timer
 })()`))
 await delay(500)
 assert.equal(saved().checkpoint,2,'a title update delayed a normal save')
 // Simulate a transient failure writing a fresh snapshot: another program holds the file.
 // The last good file must remain intact and retry without another user action.
 const holder=new DatabaseSync(join(profileRoot(profile),'session.db'))
 holder.exec('BEGIN IMMEDIATE')
 try{
  await js('sessionFields.clear();sessionSeq=0;state.checkpoint=3;flush()')
  for(let i=0;i<200&& !await js('sessionSeq===0');i++)await delay(10)
  assert(await js('sessionSeq===0'),'missing resync after write failure')
  assert.equal(saved().checkpoint,2)
 }finally{holder.exec('ROLLBACK');holder.close()}
 for(let i=0;i<80&&saved().checkpoint!==3;i++)await delay(25)
 assert.equal(saved().checkpoint,3,'no retry after the first snapshot failed')
 const before=saved().tabs.length
 // Hold the debounce timer to make the close-before-save race deterministic.
 await js("fresh();clearTimeout(timer)")
 const exit=once(app.child,'exit')
 execFileSync('powershell',['-NoProfile','-Command',
  `if(!(Get-Process -Id ${app.child.pid}).CloseMainWindow()){throw 'Could not close test window'}`])
 const timeout=setTimeout(()=>app.child.kill(),8000)
 const [code]=await exit
 clearTimeout(timeout)
 assert.equal(code,0)
 const session=saved()
 assert.equal(session.tabs.length,before+1,'Windows close lost the last tab')
 assert.equal(session.active,session.tabs.at(-1).id)
 console.log('Windows close flushed the last tab')
}finally{if(app.child.exitCode===null&&!app.child.killed)await app.stop()}
