(a => {
  try {
    const clean = s => String(s ?? '').replace(/\s+/g,' ').trim()
    const root = document.querySelector('main,article,[role=main]') || document.body
    const list = (selector, node=document) => Array.from(node.querySelectorAll(selector))
    // Pierces open shadow roots, in document order.
    const deep = (selector, node=document) => list('*',node).flatMap(e=>[...(e.matches(selector)?[e]:[]),...(e.shadowRoot?deep(selector,e.shadowRoot):[])])
    const named = e => (e.getAttribute('aria-labelledby')||'').split(/\s+/).map(id=>id&&e.getRootNode().getElementById?.(id)?.innerText).filter(Boolean).join(' ')
    const label = e => clean(e.getAttribute('aria-label') || named(e) || e.labels?.[0]?.innerText || (e.localName!=='select' && e.innerText) || (/^(submit|button|reset)$/.test(e.type) && e.value) || e.placeholder || e.title || e.name || e.querySelector('img')?.alt || e.querySelector('svg title')?.textContent).slice(0,72)
    const shown = e => e.getClientRects().length && getComputedStyle(e).visibility !== 'hidden'
    // Styled checkboxes are often invisible behind their label.
    const visible = e => shown(e) || (/^(checkbox|radio)$/.test(e.type) && e.labels?.[0] && shown(e.labels[0]))
    const base = a.base || 0
    const state = window.__searchit ||= {ids:new WeakMap(),next:0,refs:new Map(),rows:new Map(),lines:new Set()}
    const controls = 'a[href],button,input,textarea,select,summary,[onclick],[contenteditable=""],[contenteditable=true],[contenteditable=plaintext-only],'+'button link tab menuitem menuitemcheckbox menuitemradio checkbox radio switch option combobox textbox searchbox slider treeitem'.split(' ').map(r=>`[role=${r}]`).join()
    const typable = e => e.isContentEditable || /^(textarea|select)$/.test(e.localName) || (e.localName==='input' && !/^(submit|button|reset|image|file|checkbox|radio|hidden)$/.test(e.type))
    const held = e => {
      if (e.localName==='select') return ` ="${clean(e.selectedOptions[0]?.text).slice(0,24)}" of ${Array.from(e.options).slice(0,6).map(o=>clean(o.text).slice(0,24)).join('|')}${e.options.length>6?`|+${e.options.length-6}`:''}`
      if (e.type==='file') return e.files.length ? ' ='+Array.from(e.files,f=>f.name).join() : ''
      if (!typable(e)) return ''
      const text=clean(e.isContentEditable ? e.innerText : e.value)
      return !text ? '' : e.type==='password' ? ' filled' : ` ="${text.slice(0,40)}"`
    }
    const on = (e,k) => e.getAttribute('aria-'+k)==='true'
    const row = (id,e) => `${id} ${e.getAttribute('role') || e.type || (e.isContentEditable?'textbox':e.localName)} ${e.isContentEditable&&!e.getAttribute('aria-label')?'':label(e)}${held(e)}${e.disabled||on(e,'disabled')?' disabled':''}${e.checked||on(e,'checked')?' checked':''}${on(e,'expanded')?' expanded':''}${on(e,'selected')?' selected':''}`
    const scan = () => {
      state.refs.clear()
      const rows=new Map()
      // A frame too small to use, such as a tracker, has no controls worth listing.
      if (window===top || (innerWidth>30 && innerHeight>20)) for (const e of deep(controls)) {
        if (!visible(e) && e.type!=='file') continue
        if (!state.ids.has(e)) state.ids.set(e,base+state.next++)
        const id=state.ids.get(e)
        state.refs.set(id,e)
        rows.set(id,row(id,e))
      }
      return rows
    }
    const texts = () => {
      const roots=[document.body,...deep('*').filter(e=>e.shadowRoot).flatMap(e=>Array.from(e.shadowRoot.children).filter(c=>!/^(style|script|link|slot)$/.test(c.localName)))]
      return new Set(roots.flatMap(e=>(e?.innerText||'').split(/\n+/)).map(clean).filter(Boolean))
    }
    const save = rows => {state.rows=rows;state.lines=texts();state.href=location.href;state.seen=true}
    // For fill, press and scroll the text means something else.
    const words = clean(a.name ?? (/^(snapshot|click|hover|submit)$/.test(a.act||a.action) ? a.text : '')).toLowerCase()
    const listing = rows => {
      if (window===top) return [clean(document.title).slice(0,90),location.href.slice(0,200),...rows.slice(a.offset)].join('\n')
      if (!rows.length || a.offset) return ''
      return [`frame ${location.host}`,...rows.slice(0,words?40:12),...(!words&&rows.length>12?[`${rows.length-12} more in this frame, filter with text`]:[])].join('\n')
    }
    // Where to press: a visible spot of the element that nothing covers.
    const spot = e => {
      const box=shown(e)?e:e.labels?.[0]
      if (!box) throw Error('Control is hidden')
      box.scrollIntoView({block:'center',inline:'center',behavior:'instant'})
      const r=Array.from(box.getClientRects()).find(r=>r.width&&r.height)||box.getBoundingClientRect()
      const l=Math.max(r.left,0),t=Math.max(r.top,0),w=Math.min(r.right,innerWidth)-l,h=Math.min(r.bottom,innerHeight)-t
      let cover
      for (const [fx,fy] of [[.5,.5],[.15,.5],[.85,.5],[.5,.2],[.5,.8]]) {
        const x=l+w*fx,y=t+h*fy
        let hit=document.elementFromPoint(x,y)
        for (let n;hit?.shadowRoot && (n=hit.shadowRoot.elementFromPoint(x,y)) && n!==hit;) hit=n
        if (!hit) continue
        const up=(n,goal)=>{for(;n;n=n.assignedSlot||n.parentNode||n.host)if(n===goal)return true}
        if (up(hit,box) || up(box,hit) || hit.closest('label')?.control===e) return [x,y]
        cover ||= hit
      }
      throw Error(cover ? `Covered by ${cover.localName} "${clean(cover.innerText||cover.id||cover.className).slice(0,60)}". Close it first` : 'Control is outside the visible page')
    }
    let who=null
    const run = () => {
      // The user allowed this site, not wherever the page went since.
      if (a.only && window===top && location.hostname!==a.only) throw Error('Page changed')
      switch (a.action) {
        case 'read': return clean(root.innerText).slice(a.offset)
        case 'probe': return document.body.innerText.includes(a.text) || Array.from(texts()).some(x=>x.includes(a.text)) ? 'yes' : 'no'
        case 'search': return root.innerText.split(/\n+/).filter(x=>x.toLowerCase().includes(a.text.toLowerCase())).map(clean).slice(a.offset).join('\n')
        case 'markdown': return list('h1,h2,h3,h4,p,li,pre,blockquote',root).filter(visible).filter(e=>!e.closest('nav,aside,footer')).map(e=>{
          const prefix = /^H\d$/.test(e.tagName) ? '#'.repeat(+e.tagName[1])+' ' : ({LI:'- ',BLOCKQUOTE:'> '})[e.tagName] || ''
          return e.tagName==='PRE' ? '\x60\x60\x60\n'+e.innerText+'\n\x60\x60\x60' : prefix+clean(e.innerText)
        }).join('\n\n').slice(a.offset)
        case 'structured': {
          const get = {
            links:()=>list('a[href]').map(e=>[label(e),e.href]),
            tables:()=>list('table').map(t=>Array.from(t.rows,r=>Array.from(r.cells,c=>clean(c.innerText)))),
            forms:()=>list('form').map(f=>[f.method,f.action,Array.from(f.elements,e=>[e.type,label(e)])]),
            prices:()=>Array.from(root.innerText.matchAll(/(?:[$€£¥]\s?[\d.,]+|[\d.,]+\s?(?:USD|EUR|GBP|€|£))/g),m=>m[0])
          }
          if (!Object.hasOwn(get,a.kind)) throw Error('Expected links, tables, forms or prices')
          const items=[]
          for (const item of get[a.kind]().slice(a.offset)) {
            if (JSON.stringify([...items,item]).length>a.limit) {
              if (!items.length) throw Error('Increase limit for this item')
              break
            }
            items.push(item)
          }
          return JSON.stringify(items)
        }
        case 'snapshot': {
          const rows=scan()
          save(rows)
          const all=Array.from(rows.values()),hits=words?all.filter(r=>words.split(' ').every(w=>r.toLowerCase().includes(w))):all
          return words&&!hits.length ? '' : listing(hits)
        }
        // Compares with what the agent saw last. A page it has not seen is listed instead.
        case 'diff': {
          state.watch?.disconnect()
          state.watch=null
          const {rows:before,lines,href}=state,seen=state.seen&&!a.fresh
          const rows=scan()
          save(rows)
          if (!seen) return (window===top?'new page\n':'')+listing(Array.from(rows.values()))
          const labels=new Set(Array.from(state.refs.values(),e=>label(e)))
          const fresh=Array.from(state.lines).filter(x=>!lines.has(x)&&!labels.has(x.slice(0,72))).slice(0,5).map(x=>x.slice(0,120))
          const gone=Array.from(before.keys()).filter(id=>!rows.has(id))
          return [...(href!==location.href?[location.href.slice(0,200)]:[]),...fresh,
            ...Array.from(rows).filter(([id,r])=>before.get(id)!==r).map(([,r])=>'+'+r),
            ...(gone.length?['-'+gone.slice(0,20).join(' ')+(gone.length>20?` and ${gone.length-20} more`:'')]:[])].join('\n')
        }
        // A picture without a control: what is visible, or the whole page.
        case 'rect': if (a.ref==null) {
          const d=document.documentElement
          return JSON.stringify(a.full?{x:0,y:0,width:d.scrollWidth,height:d.scrollHeight}:{x:scrollX,y:scrollY,width:innerWidth,height:innerHeight})
        }
        break
        case 'settle':
          if (!state.watch) {
            state.last=performance.now()
            state.watch=new MutationObserver(()=>state.last=performance.now())
            // Leaves out style, which endless animations keep changing.
            state.watch.observe(document,{subtree:true,childList:true,characterData:true,attributeFilter:['class','hidden','disabled','open','aria-expanded','aria-hidden']})
          }
          return document.readyState==='loading' ? 'loading' : performance.now()-state.last<120 ? 'moving' : 'quiet'
        // Runs in every frame before an action: remembers how the page looked and finds the control.
        case 'pick': {
          const rows=scan()
          if (!state.seen) save(rows)
          if (!words) return '[]'
          const all=Array.from(state.refs).filter(([,e])=>a.act!=='fill'||typable(e)).map(([id,e])=>[id,rows.get(id),e.href||'',label(e).toLowerCase()===words,label(e).toLowerCase().includes(words)]).filter(r=>r[4])
          return JSON.stringify(all.slice(0,40).map(r=>r.slice(0,4)))
        }
        // The place of a point inside a frame, seen from this page.
        case 'frame': {
          const f=deep('iframe,frame').find(f=>f.contentWindow===window[a.index])
          if (!f) throw Error('Frame is gone. Run snapshot again')
          const at=()=>{const r=f.getBoundingClientRect(),c=getComputedStyle(f);return [r.left+f.clientLeft+parseFloat(c.paddingLeft)+a.x,r.top+f.clientTop+parseFloat(c.paddingTop)+a.y]}
          let [x,y]=at()
          if (x<0||y<0||x>=innerWidth||y>=innerHeight) {
            scrollBy({left:x-innerWidth/2,top:y-innerHeight/2,behavior:'instant'});[x,y]=at()
          }
          let hit=document.elementFromPoint(x,y)
          while (hit?.shadowRoot?.elementFromPoint(x,y)) hit=hit.shadowRoot.elementFromPoint(x,y)
          if (hit!==f) throw Error(`Covered by ${hit?.localName} "${clean(hit?.innerText).slice(0,60)}". Close it first`)
          return JSON.stringify([x,y])
        }
        case 'scroll': if (a.ref==null) {
          let s=document.scrollingElement
          if (s.scrollHeight<=innerHeight+1) s=deep('*').filter(e=>e.scrollHeight>e.clientHeight+20&&/auto|scroll/.test(getComputedStyle(e).overflowY)).sort((x,y)=>y.clientWidth*y.clientHeight-x.clientWidth*x.clientHeight)[0]||s
          const to={up:s.scrollTop-s.clientHeight*.9,down:s.scrollTop+s.clientHeight*.9,top:0,bottom:s.scrollHeight}[a.text||'down']
          if (to==null) throw Error('Expected up, down, top or bottom')
          s.scrollTo({top:to,behavior:'instant'})
          return `at ${Math.round(s.scrollTop)} of ${s.scrollHeight-s.clientHeight}`
        }
      }
      // The recorder passes the pressed element itself, which may be inside the control.
      let e=state.refs.get(a.ref)
      if (a.element) for (scan(),e=a.element;e&&!state.refs.has(state.ids.get(e));) e=e.assignedSlot||e.parentNode||e.host
      if (!e?.isConnected) throw Error('Run snapshot again')
      const twins=Array.from(state.refs.values()).filter(x=>((a.as||a.action)!=='fill'||typable(x))&&label(x).toLowerCase()===label(e).toLowerCase())
      who={name:label(e),nth:twins.indexOf(e),secret:e.type==='password'||/^(cc-|one-time-code)/.test(e.autocomplete)}
      switch(a.action) {
        case 'name': break
        case 'rect': {
          e.scrollIntoView({block:'center',behavior:'instant'})
          const r=e.getBoundingClientRect()
          return JSON.stringify({x:r.x+scrollX,y:r.y+scrollY,width:r.width,height:r.height})
        }
        case 'scroll': e.scrollIntoView({block:'start',behavior:'instant'}); break
        case 'press': e.focus(); break
        case 'hover':
        case 'click': {
          if (e.disabled || on(e,'disabled')) throw Error('Control is disabled')
          if (a.action==='click') {
            // These open a Windows picker that an agent cannot see.
            if (e.localName==='select') throw Error('Use fill with the option name')
            if (e.type==='file') throw Error('Use upload')
            if (e.type==='color') throw Error('Use fill')
          }
          let slot=null
          if (window!==top) {
            slot=-1
            if (parent===top) for (let i=0;i<parent.length;i++) if (parent[i]===window) slot=i
          }
          // shortcut: controls in frames within frames get a scripted click, upgrade by adding up each frame's offset
          if (slot===-1) {
            if (a.action==='hover') throw Error('Cannot hover inside a nested frame')
            e.click()
            break
          }
          return JSON.stringify([...spot(e),slot])
        }
        case 'submit':
          if (!e.form) throw Error('No form')
          e.form.requestSubmit(); break
        case 'fill': {
          if (e.disabled || e.readOnly) throw Error('Field is read-only')
          if (e.isContentEditable) {
            // Editors only accept real typing, which the browser does over this selection.
            e.focus()
            getSelection().selectAllChildren(e)
            return 'type'
          }
          if (e.localName==='select') {
            const want=clean(a.text).toLowerCase(),all=Array.from(e.options),name=o=>clean(o.text).toLowerCase()
            const o=all.find(o=>name(o)===want||o.value===a.text)||all.find(o=>want&&name(o).includes(want))
            if (!o) throw Error('No such option. Options: '+all.slice(0,20).map(o=>clean(o.text)).join(', '))
            if (o.disabled) throw Error('Option is disabled')
            o.selected=true
          } else {
            const set=Object.getOwnPropertyDescriptor(Object.getPrototypeOf(e),'value')?.set
            if (!set || !typable(e)) throw Error('Unsupported field')
            e.focus()
            set.call(e,a.text)
            if (a.text && !e.value) throw Error(`Expected a valid ${e.type} value`)
          }
          for(const name of ['input','change']) e.dispatchEvent(new Event(name,{bubbles:true,composed:true}))
          // The agent knows what it entered, so diff does not repeat it.
          state.rows.set(a.ref,row(a.ref,e))
          break
        }
        default: throw Error('Unsupported action')
      }
      return 'ok'
    }
    const ok=run().slice(0,a.limit)
    return who?{ok,who}:{ok}
  } catch(e) {return {error:String(e)}}
})
