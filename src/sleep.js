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
  // Many apps scroll a panel of their own, not the window: keep the largest one.
  let panel=null,largest=innerWidth*innerHeight/4
  for(const e of document.querySelectorAll('body *')){
    const size=e.scrollTop>0||e.scrollLeft>0?e.clientWidth*e.clientHeight:0
    if(size>largest){largest=size;panel=e}
  }
  let box=null
  if(panel){
    box={path:[],x:panel.scrollLeft,y:panel.scrollTop}
    for(let e=panel;e&&e!==document.body;e=e.parentElement)box.path.unshift(Array.prototype.indexOf.call(e.parentElement?.children||[],e))
  }
  return {x:scrollX,y:scrollY,at,index,video,duration,box}
})
