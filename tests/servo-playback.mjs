// Windows live benchmark. Supply a closed, dedicated test profile's servo-default
// directory to reuse its consent choice and warm cache. Never navigate that profile.
import {profileRoot,start} from './ui.mjs'
import {execFileSync} from 'node:child_process'
import {cpSync,mkdirSync,readFileSync} from 'node:fs'
import {join,resolve} from 'node:path'
import {fileURLToPath} from 'node:url'
import {setTimeout as delay} from 'node:timers/promises'
import assert from 'node:assert/strict'

const [exe,seed,samples='25']=process.argv.slice(2)
assert(Number.isInteger(+samples)&&+samples>=25&&+samples<=100,'Expected 25 to 100 samples')
const profile='playback-'+process.pid+'-'+Date.now()
const root=profileRoot(profile)
mkdirSync(root,{recursive:true})
if(seed)cpSync(seed,join(root,'servo-default'),{recursive:true})
const trace=join(root,'video.trace')
const launch=Date.now()
const {child,shell,stop}=await start(resolve(exe),profile,{keep:true,env:{
 SEARCHIT_VIDEO_BENCH:'1',SEARCHIT_VIDEO_TRACE:trace
}})
const harnessReadyMs=Date.now()-launch
const url='https://www.youtube.com/watch?v=aqz-KE-bpKQ&autoplay=1'
const log=()=>readFileSync(join(root,'debug.log'),'utf8').trim().split(/\r?\n/).flatMap(line=>{
 try{return [JSON.parse(line)]}catch{return []}
})
const videos=events=>events.filter(e=>e.servo?.video).map(e=>({t:e.t,...e.servo.video}))
try{
 await shell.js("if(!panel.hidden)hide();chooseEngine('servo');send('maximize')")
 await delay(1200)
 assert(await shell.js("state.tabs.length===1&&!active().url"),'Unexpected restored page')
 const begin=Date.now()
 await shell.js('open('+JSON.stringify(url)+')')
 // A slow page load can consume most of the usual 15-second warmup. Keep
 // startup visible in the report and require the same amount of real playback.
 await delay(15000)
 let startup
 for(;;){
  startup=videos(log()).filter(v=>v.t>=begin)
  const last=startup.at(-1)
  if(last?.at>=8&&last.frames>0&&!last.hidden&&!last.error&&Date.now()-last.t<3500)break
  assert(Date.now()-begin<45000,'No sustained playback within 45 seconds. Check consent or buffering.')
  await delay(500)
 }
 const warmupMs=Date.now()-begin
 const firstFrameSampleMs=startup.find(v=>v.frames>0&&!v.hidden).t-begin
 const sampler=fileURLToPath(new URL('./servo-playback.ps1',import.meta.url))
 const rows=execFileSync('pwsh',['-NoProfile','-File',sampler,child.pid,samples],{encoding:'utf8'})
  .trim().split(/\r?\n/).map(line=>JSON.parse(line))
 assert.equal(rows.length,+samples)
 for(const r of rows){
  r.otherResidentBytes=r.residentBytes-r.rendererResidentBytes-r.desktopResidentBytes
  assert(r.otherResidentBytes>0&&r.rendererResidentBytes>0&&r.desktopResidentBytes>0,'Missing process memory')
 }
 const scroll=rows.findIndex(r=>r.wheel!==0)
 assert(scroll>=8&&rows.filter(r=>r.wheel!==0).length===8,'Missing scroll interaction')
 await delay(2200)
 const events=log().filter(e=>e.t>=begin)
 const graphics=readFileSync(trace,'utf8')
 assert(graphics.includes('D3D11 surface')&&!graphics.includes('CPU frame copy'),'GPU sharing unavailable')
 assert(await shell.js("state.tabs.length===1 && active().servo && !active().crashed && !active().loading && active().url.includes('watch?v=aqz-KE-bpKQ')"))
 assert.equal(events.filter(e=>e.loaded).length,1,'Watch page reloaded')
 assert(!events.some(e=>e.broken||e.servo_ended),'Renderer failed')
 assert.equal(new Set(rows.map(r=>r.pids)).size,1,'Process tree changed during CPU measurement')
 const frames=videos(events).filter(v=>v.t>=rows[0].t-2300&&v.t<=rows.at(-1).t+2300)
 const first=frames[0],last=frames.at(-1)
 assert(first?.t<=rows[0].t && last?.t>=rows.at(-1).t,'Playback did not cover sampling')
 for(const [i,v] of frames.entries()){
  assert(!v.hidden&&!v.error&&v.rate===1&&v.size==='1280x720','Expected visible 720p playback')
  if(i)assert(v.at>frames[i-1].at&&v.frames>frames[i-1].frames&&v.t-frames[i-1].t<3500,'Interrupted playback')
 }
 const seconds=(last.t-first.t)/1000
 const fps=(last.frames-first.frames)/seconds
 assert(seconds>=35 && fps>=57 && Math.abs(last.at-first.at-seconds)<2,'Expected sustained 60 fps playback')
 function stats(samples){
  const a=samples[0],b=samples.at(-1)
  const range=key=>{
   const mb=samples.map(r=>r[key]/1048576).sort((a,b)=>a-b)
   const middle=Math.floor(mb.length/2)
   const median=mb.length%2?mb[middle]:(mb[middle-1]+mb[middle])/2
   return [mb[0],median,mb.at(-1)].map(Math.round)
  }
  return {privateWorkingSetMiB:range('residentBytes'),privateCommitMiB:range('privateBytes'),
   rendererMiB:range('rendererResidentBytes'),desktopMiB:range('desktopResidentBytes'),
   otherProcessesMiB:range('otherResidentBytes'),
   cpuCores:+((b.cpuSeconds-a.cpuSeconds)*1000/(b.t-a.t)).toFixed(3)}
 }
 const dropped=last.dropped-first.dropped
 console.log(JSON.stringify({profile,harnessReadyMs,warmupMs,firstFrameSampleMs,seconds,fps,gpu:'D3D11',dropped,
  presentedFps:fps-dropped/seconds,priorDrops:first.dropped,priorWaits:first.stalls,
  stalls:last.stalls-first.stalls,loadMs:events.find(e=>e.loaded).ms,
  paints:events.flatMap(e=>e.servo?.speed?[e.servo.speed]:[]),
  errors:events.filter(e=>e.servo?.error).length,all:stats(rows),before:stats(rows.slice(0,scroll)),
  scrolling:stats(rows.slice(scroll,scroll+8)),after:stats(rows.slice(scroll+8)),rows,frames},null,2))
}finally{
 if(child.exitCode===null&&child.signalCode===null)await stop()
}
