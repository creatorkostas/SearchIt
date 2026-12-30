// Close only the test process through Windows while the shell has a pending save.
import assert from 'node:assert/strict'
import {execFileSync} from 'node:child_process'
import {once} from 'node:events'
import {readFileSync} from 'node:fs'
import {join} from 'node:path'
import {setTimeout as delay} from 'node:timers/promises'
import {profileRoot,start} from './ui.mjs'

const profile='close-test-'+process.pid
const app=await start(process.argv[2]||'target/debug/searchit.exe',profile,{args:['--no-ubo']})
const saved=()=>JSON.parse(readFileSync(join(profileRoot(profile),'session.json'),'utf8'))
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
