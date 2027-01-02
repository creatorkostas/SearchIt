// Act only on explicit choices in a consent banner or newsletter overlay.
;(()=>{
 if(!/^https?:$/.test(location.protocol))return
 const containers=[
  '.cc-window','#didomi-host','dialog','[role="dialog"]','[role="alertdialog"]','[aria-modal="true"]',
  ...['cookie','consent','onetrust','didomi','qc-cmp','newsletter','popup','modal','subscribe','signup','sign-up','banner'].flatMap(s=>['[id*="'+s+'" i]','[class*="'+s+'" i]'])
 ].join(',')
 const controls='button,[role="button"],input[type="button"],input[type="submit"],a[href], [aria-label="Close" i]'
 const knownReject='#onetrust-reject-all-handler,#CybotCookiebotDialogBodyButtonDecline,#didomi-notice-disagree-button,.cky-btn-reject,[data-testid="uc-deny-all-button"]'
 const reject=/^(?:(?:reject|decline|deny|refuse|disallow)(?: all)?(?: (?:optional|non-essential|additional))?(?: cookies)?|(?:accept |allow |use |continue with )?(?:only (?:necessary|essential|required)(?: cookies)?|(?:necessary|essential|required)(?: cookies)? only)|continue without accepting|tout refuser|refuser tout|alle ablehnen|rechazar todo|rechazar todas|rifiuta tutto|rejeitar tudo|alles weigeren|απόρριψη όλων|απορριψη ολων|μόνο απαραίτητα)$/
 const dismiss=/^(?:[×✕✖x]|close(?: (?:this )?(?:popup|dialog|modal|window|newsletter|form))?|dismiss|no[, ]+thanks|no[, ]+thank you|not now|maybe later|skip|κλείσιμο|όχι,? ευχαριστώ)$/
 const attempted=new WeakSet()
 const visible=e=>e.getClientRects().length&&getComputedStyle(e).visibility==='visible'&&!e.closest('[inert],[hidden],[aria-hidden="true"]')
 function inspect(box){
  if(attempted.has(box)||box===document.body||box===document.documentElement||!visible(box))return
  const text=(box.textContent||'').slice(0,6000)
  const hint=box.id+' '+box.className+' '+(box.getAttribute('aria-label')||'')
  const cookie=/cookies?|tracking technologies|personalised ads|consent to (?:store|process)|προσωπικών δεδομένων/i.test(text)||/cookie|onetrust|didomi|qc-cmp|cc-window/i.test(hint)
  const newsletter=/newsletter|mailing list|subscribe (?:to|for)|email (?:updates|offers)|join our list|ενημερωτικό δελτίο/i.test(text+' '+hint)
  if(!cookie&&!newsletter)return
  const overlay=box.matches('dialog,[role="dialog"],[role="alertdialog"],[aria-modal="true"]')||['fixed','absolute','sticky'].includes(getComputedStyle(box).position)||/popup|modal|overlay|lightbox/i.test(hint)
  if(!overlay&&(!cookie||!/cookie|consent|onetrust|didomi|qc-cmp|cc-window/i.test(hint)))return
  if(newsletter&&[...box.querySelectorAll('input[type=email],input[type=text],textarea')].some(e=>e.value||e===document.activeElement))return
  for(const el of box.querySelectorAll(controls)){
   if(attempted.has(el)||el.matches(':disabled,[aria-disabled="true"]')||!visible(el))continue
   const label=(el.textContent.trim()||el.getAttribute('aria-label')||el.value||el.title||'').replace(/\s+/g,' ').trim().toLowerCase()
   const decline=cookie&&(reject.test(label)||el.matches(knownReject)&&!/\b(?:accept|agree|allow)\b/.test(label))
   if(!decline&&!(newsletter&&overlay&&dismiss.test(label)))continue
   if(el.closest('a[href]:not([href^="#"])')||(!decline&&el.form&&el.type==='submit'))continue
   attempted.add(box);attempted.add(el)
   el.click()
   return
  }
 }
 const pending=new Set()
 let timer
 function scan(){
  timer=0
  for(const root of pending){
   if(!root.isConnected||root!==document&&(pending.has(document)||pending.has(root.parentElement)))continue
   if(root.nodeType===1){
    for(let box=root.closest(containers);box;box=box.parentElement?.closest(containers))inspect(box)
   }
   for(const box of root.querySelectorAll(containers))inspect(box)
  }
  pending.clear()
 }
 function queue(root){
  if(document.readyState==='loading')return
  pending.add(root)
  if(!timer)timer=setTimeout(scan,120)
 }
 const observer=new MutationObserver(records=>{
  for(const m of records){
   if(m.type==='attributes'){
    if(m.target.matches(containers)&&m.target!==document.body&&m.target!==document.documentElement)queue(m.target)
   }else for(const n of m.addedNodes){
    if(n.nodeType===1)queue(n)
    else if(n.nodeType===3&&m.target.nodeType===1&&m.target.matches(controls))queue(m.target)
   }
  }
 })
 let rest
 function watch(){
  observer.observe(document,{subtree:true,childList:true,attributes:true,attributeFilter:['hidden','open','aria-hidden','class']})
  // Settings → Labs: banners come early, so stop following every change after 30 seconds.
  if(/*brief*/false){clearTimeout(rest);rest=setTimeout(()=>observer.disconnect(),30000)}
 }
 watch()
 if(/*brief*/false){
  addEventListener('load',watch,{once:true})
  let url=location.href
  navigation.addEventListener('currententrychange',()=>{
   if(location.href===url)return
   url=location.href;watch();queue(document)
  })
 }
 if(document.readyState==='loading')document.addEventListener('DOMContentLoaded',()=>queue(document),{once:true})
 else queue(document)
})()
