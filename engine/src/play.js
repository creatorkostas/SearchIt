// Tells SearchIt when a video or sound can not play here, or is stuck, so WebView2 goes on from
// the same place. Says where that is, and whether trying again is pointless.
(()=>{
  const STUCK=10000
  let click=0,place=0,page=location.href
  const started=new WeakSet,seen=new WeakMap
  const fail=(media,lasting)=>console.debug(`searchit:cannot-play ${media.currentTime||place} ${lasting}`)
  // A stream can fail over one bad piece, which the site may load again.
  const useless=media=>media.error?.code===4&&!media.currentSrc.startsWith('blob:')
  const start=media=>{
    if(started.has(media))return
    started.add(media)
    media.addEventListener('error',()=>{if(useless(media))fail(media,true)})
    if(useless(media))fail(media,true)
  }
  addEventListener('click',e=>{
    if(!e.isTrusted)return
    click=Date.now()
    e.composedPath().filter(n=>n.matches?.('video,audio')).forEach(start)
  },true)
  const play=HTMLMediaElement.prototype.play
  HTMLMediaElement.prototype.play=function(){
    if(Date.now()-click<1500)start(this)
    const playing=play.apply(this,arguments)
    // A list of sources that all fail has no error event, but this.
    playing.catch(e=>{if(e.name==='NotSupportedError'&&started.has(this)&&!this.src)fail(this,true)})
    return playing
  }
  // A silent clip that plays by itself is decoration.
  const matters=media=>{
    const r=media.getBoundingClientRect()
    return started.has(media)||r.width>=200&&r.height>=100&&!(media.muted&&media.autoplay)
  }
  addEventListener('progress',e=>seen.delete(e.target),true)
  setInterval(()=>{
    if(page!==location.href){page=location.href;place=0}
    for(const media of document.querySelectorAll('video,audio')){
      const {buffered,currentTime,paused,ended,error}=media
      const now=[currentTime,buffered.length&&buffered.end(buffered.length-1),media.currentSrc].join()
      const plays=!paused&&!ended&&media.playbackRate&&(media.networkState||place)
      const old=seen.get(media)
      if(document.hidden||!(error||plays)||!matters(media)||old?.now!==now){
        if(plays&&currentTime&&matters(media))place=currentTime
        seen.set(media,{now,since:Date.now()})
      }else if(Date.now()-old.since>=STUCK)fail(media,false)
    }
  },2000)
})()
