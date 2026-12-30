// Windows WebView2 integration test. The synthetic MP4 has a silent audio track.
import assert from 'node:assert/strict'
import {execFileSync} from 'node:child_process'
import {once} from 'node:events'
import {createServer} from 'node:http'
import {setTimeout as delay} from 'node:timers/promises'
import {start} from './ui.mjs'

const movie=execFileSync('ffmpeg',['-v','error','-f','lavfi','-i','color=blue:s=1280x720:r=30',
 '-f','lavfi','-i','anullsrc=r=48000:cl=stereo','-t','40','-threads','3',
 '-c:v','libx264','-preset','ultrafast','-g','30','-c:a','aac',
 '-movflags','frag_keyframe+empty_moov+default_base_moof','-f','mp4','pipe:1'])
const server=createServer((q,r)=>{
 if(q.url==='/video'){
  r.writeHead(200,{'Content-Type':'video/mp4','Content-Length':movie.length})
  return r.end(movie)
 }
 r.writeHead(200,{'Content-Type':'text/html'})
 r.end('<title>Player</title><video id="v" src="/video" autoplay muted></video>')
}).listen(0,'127.0.0.1')
await once(server,'listening')
const origin='http://127.0.0.1:'+server.address().port
const app=await start(process.argv[2]||'target/debug/searchit.exe','webvideo-'+process.pid,{args:['--no-ubo']})
try{
 const {js}=app.shell
 await js("state.updates=false;fresh('"+origin+"/')")
 const page=await app.connect('native-default',t=>t.url===origin+'/')
 const sample=()=>page.js('window.v&&({hidden:document.hidden,time:v.currentTime,frames:v.getVideoPlaybackQuality().totalVideoFrames})')
 async function until(predicate){
  for(let i=0;i<80;i++){
   const s=await sample()
   if(s&&predicate(s))return s
   await delay(100)
  }
  assert.fail('Unexpected playback state '+JSON.stringify(await sample()))
 }
 const playing=await until(s=>!s.hidden&&s.time>1&&s.frames>10)
 const hwnd=execFileSync('powershell',['-NoProfile','-Command',
  `(Get-Process -Id ${app.child.pid}).MainWindowHandle.ToInt64()`],{encoding:'utf8'}).trim()
 assert.match(hwnd,/^[1-9]\d*$/)
 await js("send('minimize')")
 await until(s=>s.hidden)
 await delay(1300)
 const hidden=await sample()
 await delay(3500)
 const later=await sample()
 console.log({playing,hidden,later})
 assert(later.hidden)
 assert(later.frames-hidden.frames<=2,'muted autoplay continued decoding while minimized')
 const restore=()=>execFileSync('powershell',['-NoProfile','-Command',`
  Add-Type -Name Window -Namespace Test -MemberDefinition '[DllImport("user32.dll")]public static extern bool ShowWindowAsync(IntPtr hwnd,int cmd);'
  if(![Test.Window]::ShowWindowAsync([IntPtr]${hwnd},9)){exit 1}`])
 restore()
 const restored=await until(s=>!s.hidden&&s.time>later.time+.5&&s.frames>later.frames+10)
 console.log({restored})
 // Hiding the controller must not suspend user-initiated playback with audio.
 const playback=await page.cdp('Runtime.evaluate',{expression:'v.muted=false;v.play()',userGesture:true,awaitPromise:true})
 assert(!playback.exceptionDetails)
 await js("send('minimize')")
 const background=await until(s=>s.hidden)
 await delay(2200)
 const audio=await sample()
 assert(audio.hidden&&audio.time>background.time+1.5,'background audio stalled')
 restore()
 await until(s=>!s.hidden&&s.frames>audio.frames+10)
 console.log('Background audio clock and restored video passed')
}finally{await app.stop();server.close()}
