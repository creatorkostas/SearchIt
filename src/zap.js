// Lets the user point at something on the page and gives back a selector for it, or null.
(()=>new Promise(done=>{
  window.__searchitZap?.()
  // Covers the page, so nothing on it reacts, including embedded frames.
  const shield=document.createElement('div'),box=document.createElement('div')
  shield.style.cssText='all:initial;position:fixed;inset:0;width:100vw;height:100vh;cursor:crosshair;z-index:2147483647'
  box.style.cssText='all:initial;position:fixed;pointer-events:none;outline:3px solid #e5484d;background:#e5484d33;border-radius:3px'
  shield.popover='manual';shield.append(box);document.documentElement.append(shield)
  try{shield.showPopover()}catch{}
  let el
  const mark=e=>{
    if(!e||e===document.documentElement||e===document.body)return
    el=e;const r=e.getBoundingClientRect()
    Object.assign(box.style,{left:r.x+'px',top:r.y+'px',width:r.width+'px',height:r.height+'px'})
  }
  const at=(x,y)=>{shield.style.pointerEvents='none';const e=document.elementFromPoint(x,y);shield.style.pointerEvents='';return e}
  const finish=v=>{for(const [k,f] of on)removeEventListener(k,f,true);shield.remove();delete window.__searchitZap;done(v)}
  const eat=e=>{e.preventDefault();e.stopImmediatePropagation()}
  const on=[
    ['mousemove',e=>{eat(e);mark(at(e.clientX,e.clientY))}],
    ['click',e=>{eat(e);if(!e.isTrusted)return;if(!el)mark(at(e.clientX,e.clientY));if(el)finish(selector(el))}],
    ['keydown',e=>{eat(e);if(e.key==='Escape')finish(null);if(e.key==='ArrowUp')mark(el?.parentElement);if(e.key==='Enter'&&el)finish(selector(el))}],
    ...['mousedown','mouseup','pointerdown','pointerup','contextmenu'].map(k=>[k,eat])]
  for(const [k,f] of on)addEventListener(k,f,true)
  window.__searchitZap=()=>finish(null)
  // Generated names change with every release of a site, so prefer the readable ones.
  const steady=s=>s.length<40&&!/\d{3}|[a-z]\d[a-z]\d|__\w{5}$/i.test(s)
  const only=s=>document.querySelectorAll(s).length===1
  function selector(e){
    const path=[]
    for(let n=e;n&&n!==document.body&&n!==document.documentElement;n=n.parentElement){
      if(n.id&&steady(n.id)&&only('#'+CSS.escape(n.id)))path.unshift('#'+CSS.escape(n.id))
      else{
        let part=n.localName+[...n.classList].filter(steady).slice(0,2).map(c=>'.'+CSS.escape(c)).join('')
        const twins=[...n.parentElement?.children||[]].filter(o=>o.localName===n.localName)
        if(twins.length>1&&n.parentElement.querySelectorAll(':scope>'+part).length>1)part+=`:nth-of-type(${twins.indexOf(n)+1})`
        path.unshift(part)
      }
      if(only(path.join('>')))break
    }
    const s=path.join('>')
    return s&&only(s)&&!/[{}]/.test(s)?s:null
  }
}))()
