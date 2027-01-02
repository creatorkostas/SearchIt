// Settings → Labs must change how the interface is drawn after a restart, and back, and share
// the processes of a site.
import assert from 'node:assert/strict'
import {execFileSync} from 'node:child_process'
import {once} from 'node:events'
import {createServer} from 'node:http'
import {setTimeout as delay} from 'node:timers/promises'
import {attach,start} from './ui.mjs'

const profile='labs-'+process.pid
const query=(name,show)=>execFileSync('powershell',['-NoProfile','-Command',
 `Get-CimInstance Win32_Process -Filter "Name='${name}'" | Where-Object { $_.CommandLine -match '${profile}\\b' } | ForEach-Object { ${show} }`],{encoding:'utf8'}).trim()
// The interface's browser process, by whether it was told to leave the GPU alone.
const software=()=>query('msedgewebview2.exe',`if($_.CommandLine -match 'shell.EBWebView' -and $_.CommandLine -notmatch '--type='){$_.CommandLine -match '--disable-gpu( |$)'}`)
const app=await start(process.argv[2]||'target/debug/searchit.exe',profile,{args:['--no-ubo']})
const server=createServer((q,r)=>{r.setHeader('content-type','text/html');r.end('<title>'+q.url+'</title>Same site')}).listen(0,'127.0.0.1')
await once(server,'listening')
// How many processes four tabs of one site add.
const renderers=()=>Number(query('msedgewebview2.exe',`if($_.CommandLine -match '--type=renderer' -and $_.CommandLine -notmatch 'shell.EBWebView' -and $_.CommandLine -notmatch '--extension-process'){1}`).split(/\s+/).filter(Boolean).length)
async function added(shell){
 const before=renderers()
 for(let i=1;i<5;i++){
  await shell.js(`fresh('http://127.0.0.1:${server.address().port}/${i}')`)
  for(let n=0;n<100&&!await shell.js(`active().title==='/${i}'&&!active().loading`);n++)await delay(100)
  assert.equal(await shell.js('active().title'),'/'+i)
 }
 return renderers()-before
}
async function toggle(shell,label,name='with the GPU'){
 await shell.js(`settings();[...$('preferences').querySelectorAll('nav button')].find(b=>b.textContent==='Labs').click()`)
 assert(await shell.js(`(()=>{const row=[...$('preferences').querySelectorAll('.set')].find(r=>r.textContent.includes('${name}')&&r.offsetParent);const b=[...row.querySelectorAll('button')].find(b=>b.textContent==='${label}');b.click();return b.classList.contains('on')})()`))
 await shell.js(`[...document.querySelectorAll('#toast button')].find(b=>b.textContent==='Restart').click()`)
}
try{
 assert.equal(software(),'False')
 const apart=await added(app.shell)
 const gone=once(app.child,'exit')
 await toggle(app.shell,'Off');await gone
 const second=(await attach(profile)).shell
 assert.equal(software(),'True')
 assert.equal(await second.js('state.interfaceGpu'),false)
 await second.js(`state.sharedSites=true;save()`)
 const old=query('searchit.exe','$_.ProcessId')
 await toggle(second,'On')
 for(let i=0;i<20&&query('searchit.exe','$_.ProcessId').split(/\s+/).includes(old);i++)await delay(300)
 const third=(await attach(profile)).shell
 assert.equal(await third.js('state.interfaceGpu'),true)
 assert.equal(software(),'False')
 assert.equal(await third.js('state.sharedSites'),true)
 const shared=await added(third)
 assert(shared<=1&&apart>=3,`four tabs of a site added ${apart} processes apart and ${shared} shared`)
 console.log(`The Labs choices survived restarts. Four tabs of a site added ${apart} processes, or ${shared} when shared`)
}finally{
 query('searchit.exe','Stop-Process -Id $_.ProcessId -Force')
 server.close()
}
