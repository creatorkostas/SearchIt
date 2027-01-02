// Give late layout and metadata a bounded chance to arrive. User input wins.
(({url,x,y,at,index,video,duration,box})=>{
  if(location.href!==url)return
  let scroll=!!(x||y||box),seek=at>0,held=0,sought=0,tries=0
  const events=['wheel','pointerdown','keydown','touchstart']
  function end(){
    clearInterval(timer)
    for(const name of events)removeEventListener(name,input,true)
  }
  // A video not found yet (an advert plays first) is still waited for.
  function input(){
    scroll=false
    if(sought)seek=false
    if(!seek)end()
  }
  function move(target,left,top){
    target.scrollTo({left,top,behavior:'instant'})
    const now=target===window?[scrollX,scrollY]:[target.scrollLeft,target.scrollTop]
    return Math.abs(now[0]-left)<=1&&Math.abs(now[1]-top)<=1
  }
  function restore(){
    if(location.href!==url)return end()
    tries++
    if(scroll){
      // Hold for 3 s after arriving: pages often jump back to the top once loaded.
      let there=!(x||y)||move(window,x,y)
      if(box){
        const e=box.path.reduce((e,i)=>e?.children[i],document.body)
        there=!!e&&move(e,box.x,box.y)&&there
      }
      if(there)held||=tries
      if(held&&tries-held>=12||tries>=40)scroll=false
    }
    if(seek){
      const media=document.querySelectorAll('video,audio')
      let v=media[index]
      // The order can change on reload. Older sessions only have an index.
      if(duration){
        const matches=m=>(m.tagName==='VIDEO')===video&&Math.abs(m.duration-duration)<0.25
        if(!v||!matches(v)){
          const candidates=Array.from(media).filter(matches)
          v=candidates.length===1?candidates[0]:null
        }
      }
      if(v?.readyState&&Number.isFinite(v.duration)&&at<v.duration){
        // Players with their own saved progress can move it again just after loading.
        try{
          if(!sought||v.currentTime<at-2)v.currentTime=at
          sought||=tries
        }catch{}
        if(sought&&tries-sought>=12)seek=false
      }
    }
    // One minute, for adverts before the video.
    if(!scroll&&!seek||tries>=240)end()
  }
  for(const name of events)addEventListener(name,input,true)
  const timer=setInterval(restore,250)
  restore()
})
