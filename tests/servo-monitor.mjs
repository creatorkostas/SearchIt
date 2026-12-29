import {readFileSync} from 'node:fs'
import {runInNewContext} from 'node:vm'
import assert from 'node:assert/strict'

// Only a transition back to a visible, previously playing page needs a scan.
const listeners={},reports=[]
let now=5000,tick,layouts=0,scans=0,ranges=0
class Media {
 play(){return Promise.resolve()}
 addEventListener(){}
 getBoundingClientRect(){layouts++;return {width:640,height:360}}
}
const player=Object.assign(new Media(),{isConnected:true,buffered:{length:0},currentTime:1,currentSrc:'blob:test',playbackRate:1,networkState:2})
let end=0
Object.defineProperty(player,'buffered',{get(){ranges++;return {length:1,end:()=>end}}})
const context={
 HTMLMediaElement:Media,location:{href:'https://example.test/watch'},
 document:{
  hidden:false,
  addEventListener:(name,fn)=>{listeners[name]=fn},
  querySelectorAll(selector){
   assert.equal(selector,'video,audio')
   assert(!this.hidden)
   scans++
   return player.isConnected?[player]:[]
  }
 },
 Date:{now:()=>now},console:{debug:s=>reports.push(s)},
 setInterval:fn=>{assert(!tick);tick=fn;return 1},clearInterval:()=>{tick=undefined},
 addEventListener:(name,fn)=>{listeners[name]=fn}
}
runInNewContext(readFileSync(new URL('../engine/src/play.js',import.meta.url),'utf8'),context)
assert(!tick,'idle pages have no playback polling')
const fire=name=>listeners[name]({target:player})
const step=()=>{now+=2000;tick()}
const hide=hidden=>{context.document.hidden=hidden;fire('visibilitychange')}
hide(true);hide(false)
assert(!tick&&scans===0,'an idle page must stay idle')
fire('play');fire('playing')
for(let i=0;i<15;i++){player.currentTime++;step()}
assert.equal(layouts,3,'refresh geometry only every ten seconds while advancing')
assert.equal(ranges,0,'advancing video needs no buffered range query')
assert.equal(scans,0)
hide(true)
fire('waiting');fire('playing')
now+=60000
assert(!tick&&layouts===3&&scans===0,'no polling or layout for a hidden player')
hide(false);step()
assert.equal(scans,1)
assert.deepEqual(reports,[])
player.paused=true;step();assert(!tick)
player.paused=false;fire('play');step()
for(let i=0;i<6;i++){fire('progress');step()}
for(let i=0;i<6;i++){end++;step()}
assert.deepEqual(reports,[])
for(let i=0;i<5;i++)step()
assert.deepEqual(reports,['searchit:cannot-play 16 false'])
player.isConnected=false;step();assert(!tick)
assert.equal(scans,1,'steady playback must not scan the document')

// A YouTube loading indicator can outlive buffering. Only a visibly advancing
// player can dismiss it, and real waiting and seeking must immediately win.
{
 const handlers={},styles=new Set()
 let poll,frames=0
 const container={querySelector:()=>({getBoundingClientRect:()=>({width:64})})}
 const video=Object.assign(new Media(),{isConnected:true,buffered:{length:0},currentTime:1,
  currentSrc:'blob:movie',playbackRate:1,networkState:2,readyState:4,
  closest:()=>container,getVideoPlaybackQuality:()=>({totalVideoFrames:frames,droppedVideoFrames:0})})
 const listen=(name,fn)=>(handlers[name]??=[]).push(fn)
 const emit=name=>handlers[name].forEach(fn=>fn({target:video}))
 const doc={hidden:false,addEventListener:listen,querySelectorAll:()=>[video],
  head:{append:s=>styles.add(s)},createElement:()=>({remove(){styles.delete(this)}})}
 const win={}
 runInNewContext(readFileSync(new URL('../engine/src/play.js',import.meta.url),'utf8'),{
  ...context,top:win,window:win,HTMLVideoElement:Media,document:doc,
  location:{hostname:'www.youtube.com',href:'https://www.youtube.com/watch?v=test'},
  addEventListener:listen,setInterval:fn=>{poll=fn;return 1},clearInterval:()=>{poll=null}
 })
 const advance=()=>{video.currentTime++;frames+=60;poll()}
 emit('playing');advance()
 assert.equal(styles.size,0)
 video.currentTime++;poll()
 assert.equal(styles.size,0,'clock alone is insufficient')
 advance();assert.equal(styles.size,1)
 for(const name of ['waiting','seeking','pause','emptied','error']){
  emit(name);assert.equal(styles.size,0,name)
  emit('playing');advance();advance();assert.equal(styles.size,1)
 }
 poll();assert.equal(styles.size,0,'stalled clock')
 advance();assert.equal(styles.size,1)
 doc.hidden=true;emit('visibilitychange')
 assert.equal(styles.size,0);assert(!poll)
}
console.log('ok: playback monitor')
