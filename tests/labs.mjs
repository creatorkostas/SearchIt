// Settings → Labs must change how the interface is drawn after a restart, and back.
import assert from 'node:assert/strict'
import {execFileSync} from 'node:child_process'
import {once} from 'node:events'
import {setTimeout as delay} from 'node:timers/promises'
import {attach,start} from './ui.mjs'

const profile='labs-'+process.pid
const query=(name,show)=>execFileSync('powershell',['-NoProfile','-Command',
 `Get-CimInstance Win32_Process -Filter "Name='${name}'" | Where-Object { $_.CommandLine -match '${profile}\\b' } | ForEach-Object { ${show} }`],{encoding:'utf8'}).trim()
// The interface's browser process, by whether it was told to leave the GPU alone.
const software=()=>query('msedgewebview2.exe',`if($_.CommandLine -match 'shell.EBWebView' -and $_.CommandLine -notmatch '--type='){$_.CommandLine -match '--disable-gpu( |$)'}`)
const app=await start(process.argv[2]||'target/debug/searchit.exe',profile,{args:['--no-ubo']})
async function toggle(shell,label){
 await shell.js(`settings();[...$('preferences').querySelectorAll('nav button')].find(b=>b.textContent==='Labs').click()`)
 assert(await shell.js(`(()=>{const row=[...$('preferences').querySelectorAll('.set')].find(r=>r.textContent.includes('with the GPU')&&r.offsetParent);const b=[...row.querySelectorAll('button')].find(b=>b.textContent==='${label}');b.click();return b.classList.contains('on')})()`))
 await shell.js(`[...document.querySelectorAll('#toast button')].find(b=>b.textContent==='Restart').click()`)
}
try{
 assert.equal(software(),'False')
 const gone=once(app.child,'exit')
 await toggle(app.shell,'Off');await gone
 const second=(await attach(profile)).shell
 assert.equal(software(),'True')
 assert.equal(await second.js('state.interfaceGpu'),false)
 const old=query('searchit.exe','$_.ProcessId')
 await toggle(second,'On')
 for(let i=0;i<20&&query('searchit.exe','$_.ProcessId').split(/\s+/).includes(old);i++)await delay(300)
 const third=(await attach(profile)).shell
 assert.equal(await third.js('state.interfaceGpu'),true)
 assert.equal(software(),'False')
 console.log('The Labs GPU choice survived a restart both ways')
}finally{
 query('searchit.exe','Stop-Process -Id $_.ProcessId -Force')
}
