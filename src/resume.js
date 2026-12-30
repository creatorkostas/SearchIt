// Give late layout and metadata a bounded chance to arrive. User input wins.
(({url,x,y,at,index,video,duration})=>{
  if(location.href!==url)return
  let scroll=!!(x||y),seek=at>0,tries=0
  const events=['wheel','pointerdown','keydown','touchstart']
  function end(){
    clearInterval(timer)
    for(const name of events)removeEventListener(name,end,true)
  }
  function restore(){
    if(location.href!==url)return end()
    if(scroll){
      scrollTo(x,y)
      scroll=Math.abs(scrollX-x)>1||Math.abs(scrollY-y)>1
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
        try{v.currentTime=at;seek=false}catch{}
      }
    }
    if(!scroll&&!seek||++tries>=40)end()
  }
  for(const name of events)addEventListener(name,end,true)
  const timer=setInterval(restore,250)
  restore()
})
