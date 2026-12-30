// Never serialize the media URL, page contents or form values.
((url,checkFrame)=>{
  if(location.href!==url||window.__searchitTyped?.()||checkFrame&&document.activeElement?.tagName==='IFRAME')return false
  let at=0,index=0,area=-1,video=false,duration=0
  const media=document.querySelectorAll('video,audio')
  for(let i=0;i<media.length;i++){
    const v=media[i],size=v.clientWidth*v.clientHeight
    if(!v.ended&&v.currentTime>0&&v.currentTime<v.duration&&Number.isFinite(v.duration)&&size>area){
      at=v.currentTime;index=i;area=size;video=v.tagName==='VIDEO';duration=v.duration
    }
  }
  return {x:scrollX,y:scrollY,at,index,video,duration}
})
