// For the debug log: how fast this page came, what failed in it and how smoothly its videos play.
(()=>{
  const tell=(kind,v)=>console.debug('searchit:log '+JSON.stringify({[kind]:v}))
  let errors=0
  const error=text=>{if(errors++<10)tell('error',String(text).slice(0,600))}
  addEventListener('error',e=>{
    if(e.message)error(`${e.message} at ${e.filename}:${e.lineno}`)
    else if(/^(SCRIPT|LINK)$/.test(e.target?.tagName))error(`${e.target.tagName} did not load: ${e.target.src||e.target.href}`)
  },true)
  addEventListener('unhandledrejection',e=>{let why;try{why=e.reason?.stack||e.reason}catch{}error('Promise: '+why)})
  if(top===window)addEventListener('load',()=>setTimeout(()=>{
    const n=performance.getEntriesByType('navigation')[0],paint=performance.getEntriesByName('first-contentful-paint')[0]
    const ms=v=>v?Math.round(v):null
    if(n)tell('page',{dom:ms(n.domContentLoadedEventEnd),load:ms(n.loadEventEnd),paint:ms(paint?.startTime),files:performance.getEntriesByType('resource').length})
  },500))
  const stalls=new WeakMap
  addEventListener('waiting',e=>stalls.set(e.target,(stalls.get(e.target)||0)+1),true)
  setInterval(()=>{
    for(const v of document.querySelectorAll('video')){
      if(v.paused&&!v.error||v.muted&&v.autoplay&&v.loop)continue
      const q=v.getVideoPlaybackQuality(),b=v.buffered
      tell('video',{size:v.videoWidth+'x'+v.videoHeight,at:Math.round(v.currentTime),frames:q.totalVideoFrames,dropped:q.droppedVideoFrames,stalls:stalls.get(v)||0,ahead:b.length?Math.round(b.end(b.length-1)-v.currentTime):0,rate:v.playbackRate,hidden:document.hidden,error:v.error?.message})
    }
  },/*VIDEO_SAMPLE_MS*/30000)
})()
