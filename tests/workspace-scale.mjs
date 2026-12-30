// Local synthetic data. Time search from a blank tab at the end of a large workspace.
import assert from 'node:assert/strict'
import {start} from './ui.mjs'
for(const [i,exe] of process.argv.slice(2).entries()){
 const app=await start(exe,'workspace-scale-'+process.pid+'-'+i,{args:['--no-ubo']})
 try{
  const result=await app.shell.js(`(()=>{
   const initial=active()
   const measure=(count,work)=>{
    const times=[]
    for(let i=0;i<5;i++){
     const now=performance.now()
     for(let j=0;j<count;j++)work(j)
     times.push(performance.now()-now)
    }
    return +times.sort((a,b)=>a-b)[2].toFixed(2)
   }
   state.tabs=Array.from({length:2000},(_,i)=>({id:++next,title:'Tab '+i,url:'https://example.test/'+i,space:state.space,used:i}))
   state.tabs.push(initial)
   commandBar()
   const input=panel.querySelector('input')
   const searchMs=measure(10,j=>{input.value='tab '+j;input.oninput()})
   const top=panel.querySelector('.bar-list button').textContent
   shut();state.tabs=[initial]
   state.bookmarks=Array.from({length:2000},(_,i)=>['A & B <'+i+'>','https://example.test/?i='+i+'&other=1','Folder '+(i%250)+' / Sub'])
   const exportMs=measure(1,()=>exportBookmarks())
   const imported=readBookmarks(exportBookmarks())
   const exact=imported.every(([title,url,path])=>{
    const id=Number(new URL(url).searchParams.get('i'))
    return title==='A & B <'+id+'>'&&path==='Folder '+(id%250)+' / Sub'&&url.endsWith('&other=1')
   })&&new Set(imported.map(e=>e[1])).size===2000
   state.bookmarks=[['Root','https://root.test/'],['Top','https://top.test/','Work'],['Nested','https://deep.test/','Work / R&D'],['Other','https://other.test/','Work / R&D']]
   library('bookmarks')
   const folder=panel.querySelector('.entry button')
   const count=folder.textContent.includes('3 bookmarks')
   folder.click()
   const nested=panel.querySelector('.entry button').textContent.includes('2 bookmarks')
   refile('Work / R&D','Work')
   const moved=allFolders().join()==='Work'&&readBookmarks(exportBookmarks()).filter(b=>b[2]==='Work').length===3
   shut()
   return {searchMs,exportMs,top,count:imported.length,exact,tree:count&&nested&&moved}
  })()`)
  assert.equal(result.count,2000)
  assert(result.exact&&result.tree,'bookmark export, folder counts and moves')
  assert.match(result.top,/Tab 1999/)
  console.log(exe,result)
 }finally{await app.stop()}
}
