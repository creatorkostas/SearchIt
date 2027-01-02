// Memory, CPU and disk use of the desktop window and every WebView2 process it starts.
// node scripts/desktop-resources.mjs <exe> [--flags="..."] [--wait=seconds]
import {execFileSync} from 'node:child_process'
import {once} from 'node:events'
import {createServer} from 'node:http'
import {rmSync} from 'node:fs'
import {setTimeout as delay} from 'node:timers/promises'
import {start,profileRoot} from '../tests/ui.mjs'

const exe=process.argv[2]||'target/release/searchit.exe'
const opt=(name,or)=>process.argv.find(a=>a.startsWith('--'+name+'='))?.split('=').slice(1).join('=')??or
const SECONDS=8
// Pages that keep a heap, tick and animate, like most sites left open in the background.
const server=createServer((q,r)=>{
 if(q.url==='/favicon.ico')return r.writeHead(404).end()
 r.setHeader('content-type','text/html')
 r.end(`<title>${q.url}</title><style>@keyframes a{to{rotate:1turn}}i{display:inline-block;width:40px;height:40px;background:teal;animation:a 1s linear infinite}</style><i></i>
 ${'<p>Some text to lay out.'.repeat(2000)}<script>const heap=Array.from({length:3e5},(_,i)=>({i,s:'x'+i}))
 ${q.url==='/active'?'':'setInterval(()=>{const end=performance.now()+20;while(performance.now()<end);},200)'}</script>`)
}).listen(0,'127.0.0.1')
await once(server,'listening')
const origin='http://127.0.0.1:'+server.address().port
const profile='resources-'+process.pid
const app=await start(exe,profile,{args:['--no-ubo'],flags:opt('flags','')})
const {js}=app.shell
function processes(){
 const all=JSON.parse(execFileSync('powershell',['-NoProfile','-Command',
  `Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe' OR ProcessId=${app.child.pid}" | Select-Object ProcessId,ParentProcessId,CommandLine,WorkingSetSize,PrivatePageCount,KernelModeTime,UserModeTime,WriteTransferCount,ReadTransferCount | ConvertTo-Json -Compress`],{encoding:'utf8',maxBuffer:1e8}))
 const ids=new Set([app.child.pid])
 for(let size=0;size!==ids.size;){size=ids.size;for(const p of all)if(ids.has(p.ParentProcessId))ids.add(p.ProcessId)}
 return new Map(all.filter(p=>ids.has(p.ProcessId)).map(p=>[p.ProcessId,p]))
}
const MB=n=>Math.round(n/1048576)
async function sample(label){
 const before=processes(),at=performance.now()
 await delay(SECONDS*1000)
 const after=processes(),seconds=(performance.now()-at)/1000
 const groups={}
 for(const [id,p] of after){
  const old=before.get(id),diff=k=>Number(p[k])-Number(old?.[k]??0)
  const shell=p.CommandLine?.includes('\\shell')?'shell ':''
  const kind=id===app.child.pid?'app':shell+(p.CommandLine?.match(/--type=([\w-]+)/)?.[1]??'browser')+(p.CommandLine?.match(/--utility-sub-type=(\w+)/)?.[1]?.replace(/^/,' ')??'')
  for(const key of [kind,'TOTAL']){
   const g=groups[key]??={n:0,privateMB:0,workingMB:0,cpuPercent:0,writtenKB:0}
   g.n++;g.privateMB+=Number(p.PrivatePageCount);g.workingMB+=Number(p.WorkingSetSize)
   g.cpuPercent+=(diff('KernelModeTime')+diff('UserModeTime'))/1e5/seconds
   g.writtenKB+=diff('WriteTransferCount')/1024
  }
 }
 for(const g of Object.values(groups)){g.privateMB=MB(g.privateMB);g.workingMB=MB(g.workingMB);g.cpuPercent=+g.cpuPercent.toFixed(1);g.writtenKB=Math.round(g.writtenKB)}
 console.log(label+' (CPU is a percentage of one core)');console.table(process.argv.includes('--totals')?{TOTAL:groups.TOTAL}:groups)
}
try{
 await js('state.updates=false')
 for(const path of ['/a','/b','/c','/d','/e','/active']){
  await js(`fresh('${origin+path}')`)
  for(let i=0;i<100&&!await js(`active().title==='${path}'&&!active().loading`);i++)await delay(100)
  await delay(200)
 }
 // As if the tabs had been left alone for six minutes.
 const age=()=>js("for(const t of state.tabs)if(t!==active()||document.hidden||typeof minimized!=='undefined'&&minimized)t.used=t.hiddenAt=Date.now()-36e4;sleepUnused()")
 await age()
 await delay(1000*opt('wait',5))
 await sample('One visible and five background tabs')
 await js("send('minimize')")
 await delay(1000)
 await age()
 await delay(1000*opt('wait',5)+2000)
 await sample('Minimized')
}finally{
 await app.stop();server.close();server.closeAllConnections()
 await delay(1500)
 try{rmSync(profileRoot(profile),{recursive:true,force:true,maxRetries:5,retryDelay:500})}catch{}
}
