// Large utility stylesheets with independent rules and live CSSOM edits.
import assert from 'node:assert/strict'
import {execFile} from 'node:child_process'
import {once} from 'node:events'
import {createServer} from 'node:http'
import {resolve} from 'node:path'
import {setTimeout as delay} from 'node:timers/promises'
import {promisify} from 'node:util'
import {start} from './ui.mjs'

const count=30000
const css=Buffer.from(`@import url("/base.css");
.first{height:30px!important}
.other{height:30px!important}
@media(min-width:1px){.first{width:93px;--test:ok}}
`+Array.from({length:count},(_,i)=>'.c'+i+'{padding-left:'+(i%50)+'px}').join('\n'))
let report
const server=createServer((req,res)=>{
 if(req.url==='/rules.css'||req.url==='/base.css'){
  res.setHeader('content-type','text/css')
  return res.end(req.url==='/rules.css'?css:'.first{margin-left:7px}')
 }
 if(req.url.startsWith('/result?')){
  report=JSON.parse(decodeURIComponent(req.url.slice(8)))
  return res.end()
 }
 res.setHeader('content-type','text/html')
 res.end(`<!doctype html><link rel=stylesheet href="/rules.css">
 <title>Styles</title><div class="first"></div><div class="other"></div>
 <div style="height:6000px;background:linear-gradient(red,blue)"></div>
 <script>
 onload=()=>{
  const loadMs=performance.now()
  const send=data=>fetch('/result?'+encodeURIComponent(JSON.stringify(data)))
  try{
   const rules=document.styleSheets[0].cssRules
   const [a,b]=document.querySelectorAll('div')
   const check=(v,name)=>{if(!v)throw Error(name)}
   check(rules.length===${count+4},'rule count '+rules.length)
   check(a.offsetWidth===93&&a.offsetHeight===30,'initial layout')
   check(getComputedStyle(a).marginLeft==='7px','import')
   check(getComputedStyle(a).getPropertyValue('--test').trim()==='ok','variable')
   check(rules[1].style.getPropertyPriority('height')==='important','priority')
   rules[1].style.height='44px'
   rules[3].cssRules[0].style.width='114px'
   check(a.offsetWidth===114&&a.offsetHeight===44&&b.offsetHeight===30,'independent mutation')
   const readyMs=performance.now(),gaps=[]
   let last,n=0,maxY=0
   function run(now){
    if(last!==undefined&&gaps.length<300)gaps.push(now-last)
    last=now
    scrollTo(0,Math.floor((1-Math.cos(++n/25))*800))
    maxY=Math.max(scrollY,maxY)
    b.className='other c'+(n%${count})
    if(n===201){
     gaps.sort((a,b)=>a-b)
     send({loadMs,readyMs,maxY,p95Ms:gaps[Math.floor(gaps.length*.95)],maxMs:gaps.at(-1),padding:getComputedStyle(b).paddingLeft})
    }
    requestAnimationFrame(run)
   }
   requestAnimationFrame(run)
  }catch(e){send({error:String(e)})}
 }
 </script>`)
}).listen(0,'127.0.0.1')
await once(server,'listening')
let app
try{
 app=await start(resolve(process.argv[2]||'target/debug/searchit.exe'),'styles-'+Date.now())
 await app.shell.js("chooseEngine('servo')")
 await delay(1500)
 await app.shell.js("fresh('http://127.0.0.1:"+server.address().port+"/')")
 for(let i=0;!report&&i<500;i++)await delay(60)
 assert(report&&!report.error,report?.error||'page timed out')
 assert(report.maxY>300&&report.padding==='1px',JSON.stringify(report))
 assert(await app.shell.js('!!active().servo && !active().crashed'))
 const {stdout}=await promisify(execFile)('pwsh',['-NoProfile','-Command',`
  $all=Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId,CreationDate
  $born=@{}
  foreach($p in $all){$born[$p.ProcessId]=$p.CreationDate}
  $ids=@([uint32]${app.child.pid})
  do{
   $next=@($all|Where-Object {
    $_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids -and $_.CreationDate -ge $born[$_.ParentProcessId]
   }|ForEach-Object ProcessId)
   $ids+=$next
  }while($next.Count)
  $engine=Get-Process -Id $ids -ErrorAction Ignore|Where-Object { $_.Id -ne $ids[0] -and $_.Name -eq "searchit" }
  $samples=foreach($i in 1..3){
   $ram=@(Get-CimInstance Win32_PerfRawData_PerfProc_Process|Where-Object IDProcess -In $ids)
   if($ram.Count -ne $ids.Count -or $engine.Id -notin $ram.IDProcess){throw 'incomplete sample'}
   [int](($ram|Measure-Object WorkingSetPrivate -Sum).Sum/1MB)
   Start-Sleep -Milliseconds 250
  }
  @{ramMiB=$samples;engineCommitMiB=[int]($engine.PM/1MB)}|ConvertTo-Json -Compress`])
 console.log(JSON.stringify({count,...report,...JSON.parse(stdout)}))
}finally{
 await app?.stop()
 server.close()
}
