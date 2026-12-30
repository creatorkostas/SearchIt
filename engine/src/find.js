// Use a selection instead of editing the page's text nodes. Rebuild ranges on
// each request so a live page can insert or remove matches between keystrokes.
({query='',step=0})=>{
  const key=Symbol.for('searchit.find'),old=document[key],selection=getSelection()
  if(old&&selection.rangeCount&&selection.getRangeAt(0)===old.range)selection.removeAllRanges()
  delete document[key]
  if(!query)return ''
  const root=document[Symbol.for('searchit.reader')]?.text||document.body
  const walker=document.createTreeWalker(root,NodeFilter.SHOW_TEXT)
  const pattern=new RegExp(query.replace(/[.*+?^${}()|[\]\\]/g,'\\$&'),'giu')
  // Servo can return an empty client rect for a visible text range. Check
  // its containing element instead. Only build a live Range for the current hit.
  const wanted=step&&old?.query===query?old.index+step:0
  let first,last,current,count=0
  for(let n; (n=walker.nextNode()); ){
    if(!n.data.trim()||n.parentElement.closest('script,style,noscript,textarea,select'))continue
    let visible
    for(const hit of n.data.matchAll(pattern)){
      visible??=n.parentElement.checkVisibility()&&getComputedStyle(n.parentElement).visibility==='visible'
      if(!visible)break
      last={n,start:hit.index,end:hit.index+hit[0].length,index:count++}
      first??=last
      if(last.index===wanted)current=last
    }
  }
  if(!count)return 'No matches'
  const {n,start,end,index}=current||(wanted<0?last:first)
  const range=document.createRange()
  range.setStart(n,start);range.setEnd(n,end)
  document[key]={query,index,range}
  range.startContainer.parentElement.scrollIntoView({block:'center',inline:'nearest'})
  const rect=range.getBoundingClientRect()
  if(rect.top<0||rect.bottom>innerHeight)scrollBy(0,rect.top-innerHeight/2)
  selection.removeAllRanges();selection.addRange(range)
  return (index+1)+' of '+count
}
