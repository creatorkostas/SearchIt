// The shell prints a static copy. Only text, fixed tag names and rasterized
// images cross the boundary. Never send live markup, form values or remote URLs.
(()=>{
  const root=document[Symbol.for('searchit.reader')]?.text||document.body
  const blocks=[],tags='h1,h2,h3,h4,h5,h6,p,pre,li,blockquote,figcaption,tr'
  let bytes=0,images=0
  const walk=e=>{
    if(bytes>4000000||blocks.length>=20000)return
    if(e.nodeType===3){
      if(e.data.trim()){blocks.push(['span',e.data]);bytes+=e.data.length}
      return
    }
    if(e.nodeType!==1||e.matches('script,style,noscript,template,input,textarea,select,button,[hidden]')||getComputedStyle(e).display==='none')return
    if(e.matches('img,canvas')&&e.width>=40&&e.height>=40&&images++<40){
      try{
        const c=document.createElement('canvas'),s=Math.min(1,1000/Math.max(e.width,e.height))
        c.width=e.width*s;c.height=e.height*s;c.getContext('2d').drawImage(e,0,0,c.width,c.height)
        const src=c.toDataURL('image/png')
        if(src.length+bytes<8000000){blocks.push(['img',src]);bytes+=src.length}
      }catch{if(e.alt)blocks.push(['span',e.alt])}
      return
    }
    if(e.matches(tags)&&!e.querySelector('img,canvas,input,textarea,select,button')){
      const text=e.innerText
      if(text?.trim()){blocks.push([e.localName,text]);bytes+=text.length}
      return
    }
    if(e.localName==='br')blocks.push(['br',''])
    for(const n of e.childNodes)walk(n)
    if(getComputedStyle(e).display==='block'&&blocks.at(-1)?.[0]==='span')blocks.push(['br',''])
  }
  walk(root)
  return JSON.stringify(blocks)
})()
