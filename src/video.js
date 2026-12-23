// Sets the speed of everything that plays here, now and later. Returns how much is playing or ready.
(rate=>{
  if(!window.__searchitRate)addEventListener('play',e=>{if(window.__searchitRate!==1)e.target.playbackRate=window.__searchitRate},true)
  Object.defineProperty(window,'__searchitRate',{value:rate,configurable:true})
  const all=document.querySelectorAll('video,audio')
  for(const v of all)v.playbackRate=rate
  return all.length
})
