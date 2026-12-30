// Synthetic tab records only. Compare the same pin and group changes on each build.
import assert from 'node:assert/strict'
import {start} from './ui.mjs'
for(const [i,exe] of process.argv.slice(2).entries()){
 const app=await start(exe,'tab-scale-'+process.pid+'-'+i,{args:['--no-ubo']})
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
   const list=Array.from({length:1000},(_,i)=>({id:++next,title:'Tab '+i,url:'',container:'default',space:state.space,
    pin:i%100===0,group:i%100===0?undefined:'Topic '+(i%20),used:(i*753)%1000}))
   state.tabs=[initial,...list]
   renderTabs(false)
   const groupedMs=measure(50,j=>{state.active=list[j].id;renderTabs(false)})
   state.active=initial.id
   for(const t of list)t.url='https://example.test/'+t.id
   const recentMs=measure(50,()=>recent().slice(0,8))
   const ordered=recent().slice(0,8).map(t=>t.used)
   const offline=Array.from({length:4000},(_,i)=>({id:++next,title:'Page '+i,url:'https://example.test/'+i,container:'default',space:'Old',sleep:true}))
   const archiveMs=measure(1,()=>{state.tabs=[initial,...offline];state.archive=[];archive(offline)})
   const first=state.archive[0][0],last=state.archive.at(-1)[0],count=state.archive.length
   state.archive=[]
   return {groupedMs,archiveMs,recentMs,ordered,first,last,count}
  })()`)
  assert.equal(result.first,'Page 3999')
  assert.equal(result.last,'Page 2000')
  assert.equal(result.count,2000)
  assert.deepEqual(result.ordered,[999,998,997,996,995,994,993,992])
  console.log(exe,result)
 }finally{await app.stop()}
}
