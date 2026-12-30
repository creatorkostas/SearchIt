// Read the current main document only. Never read input values or send whole pages.
((query,jump)=>{
 const q=query.toLowerCase(),body=document.body
 if(!q||!body)return null
 if(jump){
  const tree=document.createTreeWalker(body,NodeFilter.SHOW_TEXT)
  let n,count=0
  while((n=tree.nextNode())&&++count<=50000){
   const at=n.data.toLowerCase().indexOf(q)
   if(at<0||n.parentElement.closest('script,style,noscript,textarea,select,[contenteditable]')||!n.parentElement.getClientRects().length)continue
   const range=document.createRange()
   range.setStart(n,at);range.setEnd(n,Math.min(n.length,at+q.length))
   const sel=getSelection();sel.removeAllRanges();sel.addRange(range)
   n.parentElement.scrollIntoView({block:'center'})
   return true
  }
  return false
 }
 const text=(body.innerText||'').slice(0,1000000).replace(/\s+/g,' '),lower=text.toLowerCase()
 const at=lower.indexOf(q)
 if(at<0)return null
 let count=0,i=at
 while(i!==-1&&count<999){count++;i=lower.indexOf(q,i+q.length)}
 return {count,snippet:text.slice(Math.max(0,at-45),at+q.length+65)}
})
