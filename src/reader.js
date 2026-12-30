// Shows the article of a page by itself, over the page. Answers when the size changes or it closes.
(({size,dark})=>{
  const KEY=Symbol.for('searchit.reader')
  if(document[KEY])return document[KEY].next()
  const clean=e=>(e.innerText||'').replace(/\s+/g,' ').trim()
  const junk='nav,aside,footer,form,button,script,style,noscript,template,svg,dialog,[hidden],[aria-hidden=true],[role=navigation],[role=complementary],[role=dialog]'
  const noise=/(^|[-_ ])(comments?|related|share|sharing|social|promo|newsletter|sidebar|cookie|advert|ads?|recommend(ed|ations)?)([-_ ]|$)/i
  const skip=e=>e.matches(junk)||(!/^(article|main|body)$/.test(e.localName)&&noise.test(e.id+' '+(e.getAttribute('class')||'')))
  // The block that holds most of the running text.
  const score=new Map()
  for(const p of document.querySelectorAll('p,pre,blockquote,[itemprop=articleBody] div')){
    if(p.closest(junk))continue
    const n=clean(p).length
    if(n<50)continue
    for(let e=p.parentElement,share=1;e&&share>.2;e=e.parentElement,share/=2)score.set(e,(score.get(e)||0)+n*share)
  }
  const total=e=>[...e.querySelectorAll('p,pre,blockquote')].reduce((n,p)=>n+(p.closest(junk)?0:clean(p).length),0)
  let best=[...score].sort((a,b)=>b[1]-a[1])[0]?.[0]
  if(!best||clean(best).length<400)return {error:true}
  // Articles split over several boxes continue in the parent.
  for(let up;(up=best.parentElement)&&up!==document.documentElement&&total(up)>total(best)*1.3;)best=up
  const keep=new Set('p h1 h2 h3 h4 h5 h6 ul ol li dl dt dd blockquote pre code em strong b i u s sub sup br hr figure figcaption table thead tbody tr th td a img'.split(' '))
  // Only plain elements are made here, so nothing of the page runs in the reader.
  const copy=(from,to)=>{
    for(const n of from.childNodes){
      if(n.nodeType===3){if(n.data.trim()||/ /.test(n.data))to.append(n.data);continue}
      if(n.nodeType!==1||skip(n)||!n.checkVisibility?.())continue
      const tag=n.localName
      if(!keep.has(tag)){
        const links=[...n.querySelectorAll('a')].reduce((s,a)=>s+clean(a).length,0),text=clean(n).length
        // Lists of links around the text are menus.
        if(/^(div|section)$/.test(tag)&&text&&links/text>.7&&!n.querySelector('img'))continue
        const inline=getComputedStyle(n).display.startsWith('inline')
        copy(n,inline?to:to.appendChild(document.createElement('div')));continue
      }
      const e=document.createElement(tag)
      if(tag==='img'){
        const src=[n.currentSrc,n.src,n.dataset.src].find(s=>s&&!s.startsWith('data:'))
        if(!src||(n.width&&n.width<60))continue
        e.src=src;e.alt=n.alt
      }
      if(tag==='a'&&/^https?:/.test(n.href))e.href=n.href
      if(/^t[hd]$/.test(tag)){e.colSpan=n.colSpan;e.rowSpan=n.rowSpan}
      to.append(e);copy(n,e)
    }
  }
  const make=(tag,text='',cls='')=>{const e=document.createElement(tag);e.textContent=text;e.className=cls;return e}
  const host=document.createElement('div'),root=host.attachShadow({mode:'closed'}),dialog=make('dialog'),bar=make('div','','bar'),text=make('article')
  const sheet=new CSSStyleSheet()
  sheet.replaceSync(`
    :host{all:initial}
    dialog{position:fixed;inset:0;width:100%;height:100%;max-width:none;max-height:none;box-sizing:border-box;margin:0;border:0;padding:0 24px 96px;overflow:auto;outline:0;color-scheme:${dark?'dark':'light'};background:${dark?'#1b1d1d':'#fbfaf7'};color:${dark?'#dcdeda':'#25282a'};font:var(--size)/1.65 Georgia,'Times New Roman',serif}
    .bar{position:sticky;top:0;display:flex;justify-content:flex-end;gap:6px;padding:12px 0;font:14px 'Segoe UI Variable','Segoe UI',sans-serif}
    button{font:inherit;color:inherit;background:${dark?'#2c3030':'#eceae4'};border:0;border-radius:8px;min-width:36px;padding:8px 12px}
    button:hover{background:${dark?'#383d3d':'#dfdcd4'}}button:focus-visible,a:focus-visible{outline:2px solid;outline-offset:2px}
    article{max-width:36em;margin:0 auto;overflow-wrap:break-word}
    h1{font-size:1.9em;line-height:1.2;margin:.3em 0 .3em;text-wrap:balance}h2,h3,h4{line-height:1.3;margin:1.6em 0 .5em}
    .from{font:14px 'Segoe UI Variable','Segoe UI',sans-serif;opacity:.7;margin:0 0 2em}
    img{max-width:100%;height:auto;border-radius:6px}figure{margin:1.6em 0}figcaption{font-size:.82em;opacity:.75}
    a{color:${dark?'#8fc7d8':'#0b5f78'}}blockquote{margin:1.4em 0;padding-left:1.1em;border-left:2px solid currentColor;opacity:.85}
    pre{overflow:auto;font-size:.82em;line-height:1.5;padding:14px;border-radius:8px;background:${dark?'#242727':'#f0eee8'}}
    table{display:block;overflow:auto;border-collapse:collapse;font-size:.88em}td,th{padding:6px 10px;border:1px solid ${dark?'#3a3f3f':'#d9d6cd'};text-align:left}`)
  root.adoptedStyleSheets=[sheet]
  const title=clean(document.querySelector('h1')||make('i'))||document.title
  copy(best,text)
  const own=text.querySelector('h1');if(own&&clean(own)===title)own.remove()
  for(const e of [...text.querySelectorAll('div,p,li,ul,figure')].reverse())if(!e.textContent.trim()&&!e.querySelector('img'))e.remove()
  text.prepend(make('h1',title),make('p',location.hostname.replace(/^www\./,''),'from'))
  let done,news
  const next=()=>new Promise(r=>{if(news){r(news);news=null}else done=r})
  const tell=v=>{if(done){done(v);done=null}else news=v}
  const button=(label,name,fn)=>{const e=make('button',label);e.setAttribute('aria-label',name);e.title=name;e.onclick=fn;bar.append(e)}
  const grow=n=>{size=Math.max(14,Math.min(32,size+n));dialog.style.setProperty('--size',size+'px');if(root.contains(dialog))tell({on:true,size})}
  button('A−','Smaller text',()=>grow(-2));button('A+','Larger text',()=>grow(2));button('Close','Close reader',()=>dialog.close())
  dialog.setAttribute('aria-label','Reader');dialog.append(bar,text);root.append(dialog);document.documentElement.append(host)
  dialog.onclose=()=>{host.remove();delete document[KEY];tell({on:false,size})}
  document[KEY]={next,text,close:()=>dialog.close()}
  grow(0);news=null;dialog.showModal();dialog.scrollTop=0;dialog.focus()
  return {on:true,size}
})
