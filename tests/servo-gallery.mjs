// Four live, scrollable gallery tabs. Each has 24 recurring images and
// eight new ones. Pass --unique to measure disjoint galleries instead.
// --feed recycles eight image elements through 128 unique images in one
// scrolling page, then revisits old batches without another network request.
// --css-feed also uses each picture as a CSS background.
import assert from 'node:assert/strict'
import {execFile,execFileSync} from 'node:child_process'
import {promisify} from 'node:util'
import {once} from 'node:events'
import {createServer} from 'node:http'
import {resolve} from 'node:path'
import {setTimeout as delay} from 'node:timers/promises'
import {crc32,deflateSync} from 'node:zlib'
import {start} from './ui.mjs'
import {inspectWindow} from './servo-window.mjs'

const unique=process.argv.includes('--unique')
const backgrounds=process.argv.includes('--css-feed')
const feed=backgrounds||process.argv.includes('--feed')
const exe=resolve(process.argv.slice(2).find(arg=>!arg.startsWith('--'))||'target/debug/searchit.exe')
const w=1024,h=640
function u32(n){const b=Buffer.alloc(4);b.writeUInt32BE(n);return b}
function chunk(name,data){
 const payload=Buffer.concat([Buffer.from(name),data])
 return Buffer.concat([u32(data.length),payload,u32(crc32(payload))])
}
function png(seed){
 const rows=Buffer.alloc((3*w+1)*h)
 for(let y=0;y<h;y++){
  let at=y*(3*w+1)
  rows[at++]=1 // PNG Sub filter
  for(let x=0;x<w;x++){
   rows[at++]=x?1:seed
   // A solid green channel identifies each CSS tile in the presented frame.
   rows[at++]=x?0:backgrounds?32+seed*23:y+seed
   rows[at++]=x?y%3:255-seed
  }
 }
 return Buffer.concat([Buffer.from('89504e470d0a1a0a','hex'),
  chunk('IHDR',Buffer.concat([u32(w),u32(h),Buffer.from([8,2,0,0,0])])),
  chunk('IDAT',deflateSync(rows,{level:2})),chunk('IEND',Buffer.alloc(0))])
}
const images=Array.from({length:unique||feed?128:56},(_,i)=>png(i))
let page=0,requests=0
const scrolled=new Set()
let frameStats
let verify
// Serve the same pixels on another origin, without CORS permission.
const other=createServer((req,res)=>{
 res.setHeader('Content-Type','image/png')
 res.end(images[0])
}).listen(0,'127.0.0.1')
await once(other,'listening')
const server=createServer((req,res)=>{
 res.setHeader('Cache-Control','no-store')
 if(req.url==='/feed'){
  res.setHeader('Content-Type','text/html')
  return res.end(`<!doctype html><title>Loading</title>
   <style>body{display:grid;grid-template-columns:repeat(2,1fr);gap:10px}img,div{width:100%;aspect-ratio:1.6;background-size:cover}</style>
   <body><script>
   const slots=Array.from({length:8},()=>new Image())
   const tiles=slots.map(img=>document.body.appendChild(${backgrounds} ? document.createElement('div') : img))
   const pin=new Image(),mirror=new Image(),c=document.createElement('canvas')
   c.width=c.height=1
   const g=c.getContext('2d')
   let frame=0,last,done=false
   const intervals=[]
   function scrollFeed(now){
    if(done)return
    if(last!==undefined)intervals.push(now-last)
    last=now
    scrollTo(0,Math.floor((1-Math.cos(++frame/40))*500))
    if(frame===20)fetch('/scrolled/3/'+scrollY)
    requestAnimationFrame(scrollFeed)
   }
   function check(img,id){
    if(img.naturalWidth!==1024)throw Error('missing '+id)
    g.drawImage(img,0,0)
    if(g.getImageData(0,0,1,1).data[0]!==id)throw Error('wrong pixels '+id)
   }
   function load(img,id){
    return new Promise((ok,fail)=>{
     img.onload=ok;img.onerror=()=>fail(Error('load '+id));img.src='/image/'+id
    })
   }
   onload=async()=>{
    try{
     requestAnimationFrame(scrollFeed)
     for(const batch of [...Array(16).keys(),0,1,15,0]){
      const start=batch*8
      const jobs=slots.map((img,i)=>load(img,start+i))
      if(batch===0)jobs.push(load(mirror,1))
      await Promise.all(jobs)
      if(!pin.src)await load(pin,0)
      check(pin,0)
      slots.forEach((img,i)=>{
       check(img,start+i)
       if(tiles[i]!==img)tiles[i].style.backgroundImage='url('+img.src+')'
      })
      if(batch===0){check(mirror,1);mirror.removeAttribute('src')}
      await new Promise(resolve=>setTimeout(resolve,110))
     }
     intervals.sort((a,b)=>a-b)
     await fetch('/frames/'+intervals.length+'/'+intervals[Math.floor(intervals.length*.95)]+'/'+intervals.at(-1))
     document.title='Ready 3'
     if(${backgrounds}){
      await fetch('/verify')
      done=true
      tiles.forEach((tile,i)=>Object.assign(tile.style,{
       position:'fixed',width:'50vw',height:'25vh',left:(i%2*50)+'vw',top:(Math.floor(i/2)*25)+'vh'
      }))
      document.title='Check tiles'
     }
    }catch(e){document.title='Failed '+e}
   }
   </script>`)
 }
 if(req.url==='/cross-origin'){
  res.setHeader('Content-Type','text/html')
  return res.end(`<!doctype html><img src="http://127.0.0.1:${other.address().port}/image">
   <script>onload=()=>{
    const ctx=document.createElement('canvas').getContext('2d')
    ctx.drawImage(document.images[0],0,0)
    try{ctx.getImageData(0,0,1,1);document.title='Readable'}
    catch(e){document.title=e.name}
   }</script>`)
 }
 if(req.url.startsWith('/scrolled/')){
  const [,,id,y]=req.url.split('/')
  if(Number(y)>0)scrolled.add(Number(id))
  return res.end()
 }
 if(req.url==='/verify'){
  verify=res
  return
 }
 if(req.url.startsWith('/frames/')){
  const [frames,p95Ms,maxMs]=req.url.split('/').slice(2).map(Number)
  frameStats={frames,p95Ms,maxMs}
  return res.end()
 }
 if(req.url.startsWith('/image/')){
  requests++
  res.setHeader('Content-Type','image/png')
  const index=Number(req.url.split('/')[2])
  // The same URL can return new content in the next tab.
  return res.end(images[!feed&&index===31?(unique?32:8)*page+31:index])
 }
 if(!req.url.startsWith('/gallery/')){res.writeHead(404);return res.end()}
 page=Number(req.url.split('/')[2])
 const ids=Array.from({length:32},(_,i)=>unique?32*page+i:i<24?i:8*page+i)
 res.setHeader('Content-Type','text/html')
 res.end(`<!doctype html><meta charset=utf-8><title>Loading</title>
 <style>body{display:grid;grid-template-columns:repeat(3,1fr);gap:10px}img{width:100%}</style>
 ${ids.map((n,i)=>'<img src="/image/'+(i===31?31:n)+'">').join('')}
 <script>
 onload=async()=>{
  try{
   const ids=${JSON.stringify(ids)},c=document.createElement('canvas')
   c.width=c.height=1
   const g=c.getContext('2d')
   for(const [i,img] of Array.from(document.images).entries()){
    if(img.naturalWidth!==1024)throw Error('missing image '+i)
    g.drawImage(img,0,0)
    if(g.getImageData(0,0,1,1).data[0]!==ids[i])throw Error('wrong pixels '+i)
   }
   await new Promise(requestAnimationFrame)
   document.title='Ready '+${page}
   let n=0
   function scrollFeed(){
    scrollTo(0,Math.floor((1-Math.cos(++n/40))*600))
    if(n===10)fetch('/scrolled/'+${page}+'/'+scrollY)
    requestAnimationFrame(scrollFeed)
   }
   requestAnimationFrame(scrollFeed)
  }catch(e){document.title='Failed '+e}
 }
 </script>`)
}).listen(0,'127.0.0.1')
await once(server,'listening')
let app
try{
 app=await start(exe,'gallery-'+process.pid,{args:['--no-ubo']})
 const {js}=app.shell
 await js("chooseEngine('servo')")
 const processTree=`
   # Windows can reuse a PID while an older process still lists it as a parent.
   $all=Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId,CreationDate
   $born=@{}
   foreach($p in $all){$born[$p.ProcessId]=$p.CreationDate}
   $ids=@([uint32]${app.child.pid})
   do{
    $next=@($all|Where-Object {
     $_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids -and $_.CreationDate -ge $born[$_.ParentProcessId]
    }|ForEach-Object ProcessId)
    $ids+=$next
   }while($next.Count)`
 await delay(1600)
 for(let i=feed?3:0;i<4;i++){
  // Sample the browser and its descendants while the feed is changing.
  const sampling=feed&&promisify(execFile)('powershell',['-NoProfile','-Command',`
   ${processTree}
   for($k=0;$k -lt 13;$k++){
    $ram=@(Get-CimInstance Win32_PerfRawData_PerfProc_Process|Where-Object IDProcess -In $ids)
    if($ram.Count -eq $ids.Count -and @($ram.Name -match '^searchit(#|$)').Count -ge 2){
     $size=[int](($ram|Measure-Object WorkingSetPrivate -Sum).Sum/1MB)
     Write-Output "$([DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()) $size"
    }
    Start-Sleep -Milliseconds 160
   }`])
  const begin=performance.now()
  await js(`fresh('http://127.0.0.1:${server.address().port}/${feed?'feed':'gallery/'+i}')`)
  for(;;){
   const title=await js('active().title')
   if(title==='Ready '+i)break
   assert(!title?.startsWith('Failed')&&performance.now()-begin<12000,'Gallery '+i+' '+title)
   await delay(10)
  }
  const readyMs=Math.round(performance.now()-begin)
  const readyAt=Date.now()
  const [sampled]=await Promise.all([sampling,delay(1300)])
  let activeMiB
  if(feed){
   activeMiB=sampled.stdout.trim().split(/\r?\n/).map(line=>line.split(' ').map(Number))
     .filter(([time])=>time<=readyAt).map(([,size])=>size)
   assert(activeMiB.length>=3&&activeMiB.every(x=>x>0),'insufficient RAM samples')
   assert(frameStats?.frames>20,'feed animation stalled')
  }
  assert(scrolled.has(i),'scrolling stalled')
  const tabs=feed?1:i+1
  assert.equal(await js('state.tabs.filter(t=>t.url&&t.servo&&living.has(t.id)&&!t.crashed).length'),tabs)
  const memory=JSON.parse(execFileSync('powershell',['-NoProfile','-Command',`
   ${processTree}
   $tree=Get-Process -Id $ids -ErrorAction Ignore
   $engine=$tree|Where-Object { $_.Id -ne $ids[0] -and $_.Name -eq "searchit" }
   $sample=@{treeMiB=[int](($tree|Measure-Object PM -Sum).Sum/1MB);servoMiB=[int]($engine.PM/1MB);cpu=$engine.CPU}
   if(${i} -eq 3){
    $sample.parts=@($tree|ForEach-Object {"$($_.Name) $([int]($_.PM/1MB))"})
    $ram=Get-CimInstance Win32_PerfRawData_PerfProc_Process|Where-Object IDProcess -In $tree.Id
    if($engine.Id -in $ram.IDProcess -and $ram.Count -eq $tree.Count){
     $sample.privateResidentMiB=[int](($ram|Measure-Object WorkingSetPrivate -Sum).Sum/1MB)
    }
   }
   $sample|ConvertTo-Json -Compress`],{encoding:'utf8'}))
  console.log(JSON.stringify({tabs,unique,feed,backgrounds,readyMs,requests,frameStats,activeMiB,...memory}))
  if(backgrounds){
   verify.end()
   for(let j=0;j<100&&await js('active().title')!=='Check tiles';j++)await delay(20)
   assert.equal(await js('active().title'),'Check tiles')
   const green=await inspectWindow(app.child.pid,`
    $dc=$g.GetHdc()
    try{[void][Motion]::PrintWindow($top,$dc,2)}finally{$g.ReleaseHdc($dc)}
    $tiles=foreach($j in 0..7){
     $x=$a.L-$b.L+$w*(.25+.5*($j%2))
     $y=$a.T-$b.T+$height*(.125+.25*[Math]::Floor($j/2))
     $bmp.GetPixel($x,$y).G
    }
    ConvertTo-Json -InputObject $tiles -Compress`)
   assert(green.length===8&&green.every((v,i)=>Math.abs(v-32-i*23)<=2),'wrong CSS tiles '+green)
  }
 }
 assert.equal(requests,128,'all image responses should reach the browser')
 await js(`fresh('http://127.0.0.1:${server.address().port}/cross-origin')`)
 for(let i=0;i<100&&await js('active().title')!=='SecurityError';i++)await delay(40)
 assert.equal(await js('active().title'),'SecurityError','cross-origin pixels must stay protected')
}finally{
 await app?.stop()
 server.close()
 other.close()
}
