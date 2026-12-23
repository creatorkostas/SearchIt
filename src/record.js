// Reports the user's own clicks and entries in terms a task can repeat. Text from password and
// card fields never leaves the page.
(()=>{
  if(globalThis.recording)return
  globalThis.recording=true
  const look=PAGE
  const who=(element,as)=>look({action:'name',as,element,limit:9}).who
  const tell=step=>searchitRecord(JSON.stringify(step))
  const field=e=>e?.closest?.('textarea,select,[contenteditable=""],[contenteditable=true],[contenteditable=plaintext-only],input:not([type=submit],[type=button],[type=reset],[type=image],[type=checkbox],[type=radio],[type=hidden])')
  // An editor without a label is known by its text, so fields are named before typing starts.
  const names=new WeakMap()
  const name=e=>{if(!names.has(e))names.set(e,who(e,'fill'));return names.get(e)}
  let typed=null,quiet=0
  const flush=()=>{
    const e=typed
    if(!e)return
    typed=null
    if(e.type==='file'){tell({missed:'file'});return}
    const did=name(e)
    if(!did?.name){tell({missed:'label'});return}
    tell({action:'fill',did,text:did.secret?'':e.localName==='select'?e.selectedOptions[0]?.text.trim()??'':e.isContentEditable?e.innerText:e.value})
  }
  const on=(type,fn)=>addEventListener(type,e=>{if(e.isTrusted)fn(e,e.composedPath()[0])},true)
  on('focusin',(e,t)=>{const f=field(t);if(f)name(f)})
  on('input',(e,t)=>{const f=field(t);if(f){if(typed&&typed!==f)flush();typed=f}})
  on('change',flush)
  on('focusout',flush)
  on('pagehide',flush)
  on('keydown',(e,t)=>{
    const f=field(t)
    if(e.key!=='Enter'||e.isComposing||!f||f.localName==='select')return
    const did=name(f),press=()=>tell({action:'press',text:'Enter',did})
    flush()
    // In a longer text Enter is a new line, unless the page uses it to send.
    if(f.localName==='textarea'||f.isContentEditable)setTimeout(()=>{if(e.defaultPrevented)press()})
    // The browser also clicks the form's button, which would send it twice.
    else{quiet=performance.now()+300;press()}
  })
  on('click',(e,t)=>{
    flush()
    if(field(t)||(!e.detail&&performance.now()<quiet))return
    const did=who(t,'click')
    if(did?.name)tell({action:'click',did})
    // A label passes its click on to the control, which then reports itself.
    else if(!t.closest?.('label')?.control&&(did||getComputedStyle(t.nodeType===1?t:t.parentElement).cursor==='pointer'))tell({missed:'label'})
  })
})()
