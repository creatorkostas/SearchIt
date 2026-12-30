// Windows integration test. Requires ffmpeg and the optional Servo engine.
import {profileRoot,start} from './ui.mjs'
import {readFileSync} from 'node:fs'
import {join} from 'node:path'
import {inspectWindow} from './servo-window.mjs'
import {createServer} from 'node:http'
import {once} from 'node:events'
import {execFileSync} from 'node:child_process'
import {setTimeout as delay} from 'node:timers/promises'
import assert from 'node:assert/strict'

const movie=execFileSync('ffmpeg',['-v','error','-f','lavfi','-i',
 // A blinking white marker catches a frozen texture even when the playback clock advances.
 "color=red:s=1920x1080:r=30,drawbox=y=540:w=iw:h=540:color=blue:t=fill,drawbox=x=1344:y=162:w=384:h=216:color=white:t=fill:enable='lt(mod(n,30),15)'",
 '-f','lavfi','-i','anullsrc=r=48000:cl=stereo','-t','55','-threads','3',
 '-c:v','libx264','-preset','ultrafast','-g','30','-c:a','aac',
 '-movflags','frag_keyframe+empty_moov+default_base_moof','-f','mp4','pipe:1'],{maxBuffer:16000000})
const mse=process.argv.includes('--mse')
function track(kind){
 return execFileSync('ffmpeg',['-v','error','-i','pipe:0','-map','0:'+kind,'-c','copy',
  '-movflags','frag_keyframe+empty_moov+default_base_moof','-f','mp4','pipe:1'],{input:movie,maxBuffer:16000000})
}
const tracks=mse?{'/video':track('v'),'/audio':track('a')}:{}
let sample
const server=createServer((q,r)=>{
 if(q.url.startsWith('/time?')){sample=JSON.parse(decodeURIComponent(q.url.slice(6)));return r.end()}
 if(tracks[q.url])return r.end(tracks[q.url])
 if(q.url==='/v.mp4'){
  const range=q.headers.range?.match(/bytes=(\d+)-(\d*)/)
  const start=+(range?.[1]||0),end=+(range?.[2]||movie.length-1)
  r.writeHead(range?206:200,{'Content-Type':'video/mp4','Content-Length':end-start+1,
   'Accept-Ranges':'bytes',...(range?{'Content-Range':'bytes '+start+'-'+end+'/'+movie.length}:{})})
  return r.end(movie.subarray(start,end+1))
 }
 r.setHeader('content-type','text/html')
 if(q.url!=='/')return r.end('<title>Other tab</title><h1>Another page</h1>')
 r.end(`<!doctype html><title>Playback</title><style>body{margin:0}video{width:100vw;height:100vh;object-fit:fill}</style>
 <video autoplay muted ${mse?'':'src="/v.mp4"'}></video><script>
 const v=document.querySelector('video')
 if(!v.src){
  const m=new MediaSource()
  v.src=URL.createObjectURL(m)
  m.onsourceopen=async()=>{
   const video=m.addSourceBuffer('video/mp4; codecs="avc1.42E028"')
   const audio=m.addSourceBuffer('audio/mp4; codecs="mp4a.40.2"')
   for(const [b,path] of [[video,'/video'],[audio,'/audio']]){
    const data=await (await fetch(path)).arrayBuffer()
    // Cover a view with a nonzero offset as well as a whole ArrayBuffer.
    // appendBuffer must have consumed the input by the time it returns.
    const padded=new Uint8Array(data.byteLength+32).fill(255)
    const view=padded.subarray(16,16+data.byteLength)
    view.set(new Uint8Array(data))
    const input=path==='/video'?view:data
    await new Promise(resolve=>{
     b.onupdateend=resolve
     b.appendBuffer(input)
     if(input===view)view.fill(0)
     else new Uint8Array(input).fill(0)
    })
   }
   m.endOfStream()
   v.play()
  }
 }
 let pixel
 setInterval(()=>{
  if(v.currentTime>1&&!pixel){
   const ctx=document.createElement('canvas').getContext('2d')
   ctx.drawImage(v,0,0,100,100)
   pixel=Array.from(ctx.getImageData(50,20,1,1).data)
  }
  const q=v.getVideoPlaybackQuality?.()||{}
  fetch('/time?'+encodeURIComponent(JSON.stringify({t:v.currentTime,hidden:document.hidden,
    frames:q.totalVideoFrames,drops:q.droppedVideoFrames,pixel,error:v.error?.code})))
 },250)</script>`)
}).listen(0,'127.0.0.1')
await once(server,'listening')
const origin='http://127.0.0.1:'+server.address().port
const profile='video-'+process.pid
const trace=process.env.SEARCHIT_VIDEO_TRACE||join(profileRoot(profile),'video.trace')
const {child,shell,stop}=await start(process.argv[2]||'target/debug/searchit.exe',profile,{
 args:['--no-ubo'],env:{SEARCHIT_VIDEO_TRACE:trace}
})
const ps=code=>execFileSync('pwsh',['-NoProfile','-Command',code],{encoding:'utf8'}).trim()
let hwnd
const show=mode=>ps(`Add-Type -Name Window -Namespace Test -MemberDefinition '[DllImport("user32.dll")]public static extern bool ShowWindowAsync(IntPtr hwnd,int cmd);
[DllImport("user32.dll")]public static extern bool IsIconic(IntPtr hwnd);'
[void][Test.Window]::ShowWindowAsync(${hwnd},${mode})
Start-Sleep -Milliseconds 400
if([Test.Window]::IsIconic(${hwnd}) -ne (${mode} -eq 6)){throw "window state did not change"}`)
try{
 await shell.js("chooseEngine('servo')")
 await delay(1200)
 await shell.js("fresh('"+origin+"/')")
 for(let i=0;i<500&&!(sample?.t>1)&&!sample?.error;i++)await delay(100)
 console.log(await shell.js("({url:active().url,servo:!!active().servo,title:active().title})"))
 assert(sample?.t>1,'playback failed '+JSON.stringify(sample))
 const pid=+ps(`(Get-CimInstance Win32_Process -Filter "Name='searchit.exe' AND CommandLine LIKE '%--servo-renderer %' and ParentProcessId=${child.pid}").ProcessId`)
 hwnd=+ps(`(Get-Process -Id ${child.pid}).MainWindowHandle`)
 const stats=()=>JSON.parse(ps(`$gpu=(Get-CimInstance Win32_PerfRawData_GPUPerformanceCounters_GPUEngine -Filter "Name like 'pid_${pid}_%'"|Where-Object Name -Match 'engtype_Video'|Measure-Object -Property RunningTime -Sum).Sum
 $p=Get-Process -Id ${pid};@($p.CPU,($p.PM/1MB),($p.WS/1MB),$gpu)|ConvertTo-Json -Compress`))
 async function measure(label){
  await delay(1200)
  const before=stats(),time=Date.now()
  const firstFrame=sample.frames
  await delay(4200)
  const [cpu,pm,ws,gpu]=stats(),ms=Date.now()-time
  console.log(label,JSON.stringify({cpuCorePct:+((cpu-before[0])*100000/ms).toFixed(1),codecPct:gpu==null?null:+((gpu-before[3])/(100*ms)).toFixed(1),privateMiB:Math.round(pm),workingMiB:Math.round(ws),...sample}))
  if(label!=='visible'){
   assert(sample.hidden,'page was not hidden')
   assert.equal(sample.frames,firstFrame,'frames continued in background')
  }
 }
 async function pixels(){
  const colors=await inspectWindow(child.pid,`$lo=255;$hi=0
for($i=0;$i -lt 16;$i++){
$dc=$g.GetHdc()
try{[void][Motion]::PrintWindow($top,$dc,2)}finally{$g.ReleaseHdc($dc)}
$marker=[int]$bmp.GetPixel($a.L-$b.L+$w*.8,$a.T-$b.T+$height*.25).B
$lo=[Math]::Min($lo,$marker);$hi=[Math]::Max($hi,$marker)
if($lo -lt 40 -and $hi -gt 210){break}
Start-Sleep -Milliseconds 95
}
$t=$bmp.GetPixel($a.L-$b.L+$w*.5,$a.T-$b.T+$height*.25)
$u=$bmp.GetPixel($a.L-$b.L+$w*.5,$a.T-$b.T+$height*.75)
@($t.R,$t.B,$u.R,$u.B,$lo,$hi)|ConvertTo-Json -Compress`)
  console.log('screen',colors)
  const [r,b,r2,b2,lo,hi]=colors
  assert(r>210&&b<40&&b2>210&&r2<40,'incorrect screen colors')
  assert(lo<40&&hi>210,'picture stopped updating')
  assert(sample.pixel?.[0]>210&&sample.pixel[2]<40,'incorrect canvas readback')
 }
 await measure('visible')
 await pixels()
 for(const minimize of [false,true]){
  const before=sample,time=Date.now()
  if(minimize)show(6)
  else await shell.js("fresh('"+origin+"/other')")
  await measure(minimize?'minimized':'other tab')
  if(minimize)show(9)
  else await shell.js("closeTab(active().id)")
  for(let i=0;i<50&&sample.hidden;i++)await delay(100)
  await delay(1200)
  console.log('restored',sample)
  assert(sample.t-before.t>(Date.now()-time)/1000-1.6,'playback stalled while hidden')
  assert(sample.frames-sample.drops>before.frames-before.drops+10&&!sample.hidden,'video failed to resume')
  assert(await shell.js('!!active().servo&&!active().crashed'),'Servo failed')
  await pixels()
 }
 const events=readFileSync(trace,'utf8')
 if(mse){
  assert.equal(events.match(/audio only Ok/g)?.length,2,'hidden track selection')
  assert.equal(events.match(/restore video Ok/g)?.length,2,'track restoration')
 }else assert(!events.includes('audio only'),'unsafe file stream selection')
 if(process.argv.includes('--require-gpu')){
  assert(events.includes('D3D11 surface')&&!events.includes('CPU frame copy'),'GPU sharing unavailable')
 }
}finally{await stop();server.close()}
