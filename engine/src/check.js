// Names what Servo cannot do on this page yet, or returns nothing when the page looks fine.
(()=>{
  const size=(e,w,h)=>{const r=e.getBoundingClientRect();return r.width>=w&&r.height>=h}
  const any=(s,w=1,h=1)=>[...document.querySelectorAll(s)].some(e=>size(e,w,h))
  // Sign-ins and saved passwords belong to the main engine.
  if(any('input[type=password]'))return 'sign-in'
  // A silent clip that plays by itself is decoration, and one further down waits for a click.
  const seen=e=>size(e,200,100)&&e.getBoundingClientRect().top<innerHeight&&!(e.muted&&e.autoplay)
  if([...document.querySelectorAll('video')].some(e=>e.error?.code===4&&!e.currentSrc.startsWith('blob:')&&seen(e)))return 'video'
  // Collecting the text lays the whole page out, so ask for it last.
  if(!any('img,svg,canvas,iframe,input,video')&&(document.body?.innerText||'').trim().length<20)return 'blank'
  return ''
})()
