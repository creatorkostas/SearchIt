import assert from 'node:assert/strict'
import {execFileSync} from 'node:child_process'
import {randomUUID} from 'node:crypto'
import {once} from 'node:events'
import {rmSync,statSync} from 'node:fs'
import {createServer} from 'node:http'
import {basename,join} from 'node:path'
import {setTimeout as delay} from 'node:timers/promises'
import {start,profileRoot} from './ui.mjs'

const files=new Set(),pending=new Map()
const server=createServer((req,res)=>{
 if(!['/complete','/cancel','/interrupt'].includes(req.url)){res.writeHead(404).end();return}
 const name='searchit-'+randomUUID()+'.bin'
 res.writeHead(200,{'content-type':'application/octet-stream','content-disposition':'attachment; filename="'+name+'"','content-length':300000})
 res.write(Buffer.alloc(100000))
 pending.set(req.url,{name,res})
}).listen(0,'127.0.0.1')
await once(server,'listening')
const origin='http://127.0.0.1:'+server.address().port
const profile='download-recovery-'+process.pid
const app=await start(process.argv[2]||'target/debug/searchit.exe',profile,{args:['--no-ubo']})
const {js}=app.shell
async function until(expr){
 for(let i=0;i<80;i++){if(await js(expr))return;await delay(100)}
 assert.fail(expr+' '+JSON.stringify(await js('state.downloads')))
}
async function download(route,container){
 await js(`fresh('${origin}${route}','${container}')`)
 await until(`state.downloads[0]?.url==='${origin}${route}'&&state.downloads[0].state==='active'`)
 const {id,path}=await js('state.downloads[0]')
 assert.equal(basename(path),pending.get(route).name)
 files.add(path)
 await js('closeTab(state.active)')
 return `state.downloads.find(d=>d.id===${id})`
}
try{
 await js("state.updates=false;chooseEngine('webview')")
 const kept=await download('/complete','other')
 await delay(350)
 pending.get('/complete').res.write(Buffer.alloc(100000))
 await until(kept+".got===200000")
 const cancelled=await download('/cancel','files')
 await js(`send('transfer',{id:${cancelled}.id,act:'pause'})`)
 await until(cancelled+".state==='paused'")
 await js(`send('transfer',{id:${cancelled}.id,act:'cancel'})`)
 await until(cancelled+".state==='failed'")
 const lost=await download('/interrupt','files')
 await js(`send('transfer',{id:${lost}.id,act:'pause'})`)
 await until(lost+".state==='paused'")
 // Target only the browser child that owns the parked test download.
 const folder=join(profileRoot(profile),'native-files').replaceAll("'","''")
 const ids=execFileSync('powershell',['-NoProfile','-Command',`
  (Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe' AND ParentProcessId=${app.child.pid}" |
   Where-Object { $_.CommandLine.Contains('${folder}') -and !$_.CommandLine.Contains('--type=') }).ProcessId -join ' '`],{encoding:'utf8'}).trim()
 assert.match(ids,/^[1-9]\d+$/,'expected one test-owned browser')
 process.kill(Number(ids))
 await until(lost+".state==='failed'")
 assert.equal(await js(kept+'.state'),'active')
 pending.get('/complete').res.end(Buffer.alloc(100000))
 await until(kept+".state==='done'")
 assert.equal(statSync(await js(kept+'.path')).size,300000)
 assert.equal(await js('(()=>{let ok=false;leave(()=>ok=true);return ok})()'),true)
 console.log('Parked downloads support pause/cancel and recover from a browser exit independently')
}finally{
 await app.stop()
 server.close()
 server.closeAllConnections()
 await delay(350)
 for(const path of files)for(const suffix of ['','.crdownload'])rmSync(path+suffix,{force:true})
}
