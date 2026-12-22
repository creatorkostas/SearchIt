(a => {
  try {
    const clean = s => String(s ?? '').replace(/\s+/g,' ').trim()
    const root = document.querySelector('main,article,[role=main]') || document.body
    const list = (selector, node=document) => Array.from(node.querySelectorAll(selector))
    const label = e => clean(e.getAttribute('aria-label') || e.labels?.[0]?.innerText || e.innerText || e.placeholder || e.title || e.name || e.querySelector('img')?.alt).slice(0,72)
    const visible = e => e.getClientRects().length && getComputedStyle(e).visibility !== 'hidden'
    const state = window.__searchit ||= {ids:new WeakMap(),next:0,refs:new Map(),rows:[]}
    const run = () => {
      switch (a.action) {
        case 'read': return clean(root.innerText).slice(a.offset)
        case 'probe': return document.body.innerText.includes(a.text) ? 'yes' : 'no'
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
        case 'snapshot':
        case 'diff': {
          const rows=[]
          state.refs.clear()
          for (const e of list('a[href],button,input,textarea,select,[role=button],[contenteditable=true]')) {
            if (!visible(e) && e.type!=='file') continue
            if (!state.ids.has(e)) state.ids.set(e,state.next++)
            const id=state.ids.get(e)
            state.refs.set(id,e)
            rows.push(id+' '+(e.type||e.localName)+' '+label(e)+(e.disabled?' disabled':'')+(e.checked?' checked':''))
          }
          const summary=clean(root.innerText).slice(0,160)
          const prev=new Set(state.rows), current=new Set(rows)
          const changes=[...state.rows.filter(x=>!current.has(x)).map(x=>'-'+x), ...rows.filter(x=>!prev.has(x)).map(x=>'+'+x)]
          if (summary!==state.summary) changes.unshift(summary)
          state.rows=rows
          state.summary=summary
          return a.action==='diff' ? changes.join('\n')||'unchanged' : [clean(document.title).slice(0,90),location.href.slice(0,200),...rows.slice(a.offset)].join('\n')
        }
      }
      const e=state.refs.get(a.ref)
      if (!e?.isConnected) throw Error('Run snapshot again')
      switch(a.action) {
        case 'rect': {
          e.scrollIntoView({block:'center',behavior:'instant'})
          const r=e.getBoundingClientRect()
          return JSON.stringify({x:r.x+scrollX,y:r.y+scrollY,width:r.width,height:r.height})
        }
        case 'mark':
          if(e.type!=='file') throw Error('Expected file input')
          list('[data-searchit-upload]').forEach(x=>x.removeAttribute('data-searchit-upload'))
          e.setAttribute('data-searchit-upload','')
          break
        case 'click': e.click(); break
        case 'submit':
          if (!e.form) throw Error('No form')
          e.form.requestSubmit(); break
        case 'fill': {
          if (e.isContentEditable) e.textContent=a.text
          else {
            const set=Object.getOwnPropertyDescriptor(Object.getPrototypeOf(e),'value')?.set
            if (!set || e.type==='file') throw Error('Unsupported field')
            set.call(e,a.text)
          }
          for(const name of ['input','change']) e.dispatchEvent(new Event(name,{bubbles:true}))
          break
        }
        default: throw Error('Unsupported action')
      }
      return 'ok'
    }
    return {ok:run().slice(0,a.limit)}
  } catch(e) {return {error:String(e)}}
})
