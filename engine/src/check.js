// Names what Servo cannot do on this page yet, or returns nothing when the page looks fine.
(()=>{
  const size=(e,w,h)=>{const r=e.getBoundingClientRect();return r.width>=w&&r.height>=h}
  const any=s=>{
    const first=document.querySelector(s)
    if(!first)return false
    if(size(first,1,1))return true
    for(const e of document.querySelectorAll(s))if(e!==first&&size(e,1,1))return true
    return false
  }
  // A silent clip that plays by itself is decoration, and one further down waits for a click.
  const seen=e=>{
    const r=e.getBoundingClientRect()
    return r.width>=200&&r.height>=100&&r.top<innerHeight&&!(e.muted&&e.autoplay)
  }
  if([...document.querySelectorAll('video')].some(e=>e.error?.code===4&&!e.currentSrc.startsWith('blob:')&&seen(e)))return 'video'
  // Collecting the text lays the whole page out, so ask for it last.
  if(!any('img,svg,canvas,iframe,input,video')&&(document.body?.innerText||'').trim().length<20)return 'blank'
  return ''
})()
