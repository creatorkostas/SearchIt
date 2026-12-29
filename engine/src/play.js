// Tells SearchIt when a video or sound can not play here, or is stuck, so WebView2 goes on from
// the same place. Says where that is, and whether trying again is pointless.
(()=>{
  const STUCK=10000
  let click=0,place=0,page=location.href
  const started=new WeakSet,seen=new WeakMap,watching=new Set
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
    if(started.has(media))return true
    if(media.muted&&media.autoplay)return false
    const r=media.getBoundingClientRect()
    return r.width>=200&&r.height>=100
  }
  addEventListener('progress',e=>{
    const sample=seen.get(e.target)
    if(sample)sample.since=Date.now()
  },true)
  // YouTube sometimes leaves its startup spinner animating over a playing
  // video. Only suppress it after two samples confirm real frame delivery.
  const youtube=location.hostname==='www.youtube.com'&&top===window
  const samples=new WeakMap()
  function resetSpinner(media){
    samples.get(media)?.style?.remove()
    samples.delete(media)
  }
  if(youtube)for(const event of ['waiting','seeking','emptied','pause','ended','error'])
    addEventListener(event,e=>resetSpinner(e.target),true)
  function checkSpinner(media){
    if(!(media instanceof HTMLVideoElement))return
    const player=media.closest('#movie_player.playing-mode:not(.buffering-mode)')
    if(!player||media.seeking||media.readyState<3||media.error)return resetSpinner(media)
    const q=media.getVideoPlaybackQuality(),frames=q.totalVideoFrames-q.droppedVideoFrames
    const time=media.currentTime,old=samples.get(media)
    let style=old?.style
    if(!old||old.player!==player||time<=old.time||frames<=old.frames){
      style?.remove();style=null
    }else if(!style&&document.head&&player.querySelector('.ytp-spinner')?.getBoundingClientRect().width){
      style=document.createElement('style')
      style.textContent='#movie_player.playing-mode:not(.buffering-mode) .ytp-spinner{display:none!important}'
      document.head.append(style)
    }
    samples.set(media,{player,time,frames,style})
  }
  // Follow actual players. Scanning every node every two seconds is expensive
  // on a long feed, and most frames never play anything.
  let timer,resume=false
  function watch(media){
    if(document.hidden){resume=true;return}
    watching.add(media)
    timer??=setInterval(check,2000)
  }
  for(const name of ['play','playing','waiting','error'])addEventListener(name,e=>{
    if(!(e.target instanceof HTMLMediaElement))return
    watch(e.target)
  },true)
  // Hidden players deliberately stop producing frames. Don't wake the page to
  // measure layout or buffered ranges, or pin detached players while hidden.
  document.addEventListener('visibilitychange',()=>{
    if(document.hidden){
      if(!watching.size)return
      resume=true
      clearInterval(timer);timer=undefined
      for(const media of watching){seen.delete(media);if(youtube)resetSpinner(media)}
      watching.clear()
    }else if(resume){
      resume=false
      for(const media of document.querySelectorAll('video,audio')){
        if(media.error||!media.paused&&!media.ended)watch(media)
      }
    }
  })
  function check(){
    if(document.hidden)return
    if(page!==location.href){page=location.href;place=0}
    for(const media of watching){
      if(!media.isConnected||!media.error&&(media.paused||media.ended)){
        if(youtube)resetSpinner(media)
        watching.delete(media);seen.delete(media);continue
      }
      if(youtube)checkSpinner(media)
      const {currentTime,paused,ended,error,currentSrc}=media
      const plays=!paused&&!ended&&media.playbackRate&&(media.networkState||place)
      if(!error&&!plays){seen.delete(media);continue}
      const now=Date.now()
      let sample=seen.get(media)
      // An advancing clock is enough evidence of playback. Asking the native
      // player for buffered ranges or measuring layout can block a busy page.
      if(!sample||sample.src!==currentSrc||sample.time!==currentTime){
        if(!sample||sample.src!==currentSrc||now-sample.measured>=STUCK){
          sample={src:currentSrc,important:matters(media),measured:now}
          seen.set(media,sample)
        }
        if(plays&&currentTime&&sample.important)place=currentTime
        sample.time=currentTime;sample.since=now;sample.end=undefined
        continue
      }
      const ranges=media.buffered,end=ranges.length&&ranges.end(ranges.length-1)
      if(sample.end!==undefined&&end!==sample.end)sample.since=now
      sample.end=end
      if(now-sample.since>=STUCK){
        if(matters(media))fail(media,false)
        sample.since=now
      }
    }
    if(!watching.size){clearInterval(timer);timer=undefined}
  }
})()
