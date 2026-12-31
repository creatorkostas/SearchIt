// Count UTF-8 bytes actually sent to the desktop host. No page traffic is counted.
// Supply the optional older executable first to compare the same local workload.
import {start,profileRoot} from './ui.mjs'
import {createServer} from 'node:http'
import {once} from 'node:events'
import {readFileSync} from 'node:fs'
import {join,resolve} from 'node:path'
import {setTimeout as delay} from 'node:timers/promises'
import assert from 'node:assert/strict'

const server=createServer((q,r)=>{
 r.setHeader('content-type','text/html')
 r.end('<title>Report</title><p>Local test page</p>')
}).listen(0,'127.0.0.1')
await once(server,'listening')
const origin='http://127.0.0.1:'+server.address().port
const builds=process.argv.slice(2)
if(!builds.length)builds.push('target/debug/searchit.exe')
try{
 for(const [index,exe] of builds.entries()){
  const profile='ipc-'+process.pid+'-'+index
  const app=await start(resolve(exe),profile,{args:['--no-ubo']})
  try{
   const {js}=app.shell
   await js("state.updates=false;state.previews=false;fresh('"+origin+"/report?filter="+'x'.repeat(90)+"')")
   for(let i=0;i<100&&!await js("active().title==='Report'&&!active().loading");i++)await delay(100)
   assert(await js("active().title==='Report'"))
   const result=await js(`(()=>{
    const stringify=JSON.stringify,encoder=new TextEncoder()
    const bytes={save:0,layout:0},count={save:0,layout:0}
    const width=innerWidth
    const savedWidth=Object.getOwnPropertyDescriptor(window,'innerWidth')
    state.history=Array.from({length:2000},(_,i)=>['Page '+i,'https://p.example/'+i,1700000000000+i])
    state.bookmarks=state.history.slice(0,40).map(row=>row.slice(0,2))
    state.icons=Object.fromEntries(Array.from({length:40},(_,i)=>['example'+i,'a'.repeat(1500)]))
    state.toDelete='temporary'
    for(let i=0;i<100;i++)state.tabs.push({id:++next,space:state.space,container:'default',title:'Tab '+i,url:'https://example.test/'+i,sleep:true})
    flush();layout()
    JSON.stringify=function(value,...args){
     const text=stringify(value,...args)
     if(value?.op==='layout'||value?.op==='save'){
      bytes[value.op]+=encoder.encode(text).length
      count[value.op]++
     }
     return text
    }
    try{
     for(let i=0;i<24;i++){
      Object.defineProperty(window,'innerWidth',{configurable:true,value:width-i-1})
      layout()
     }
     for(let i=0;i<10;i++){
      active().used=1700000000000+i
      state.activeMarker=i
      if(i===1){state.tabs.at(-1).used=1700000000100;state.history.unshift(state.history.splice(1500,1)[0])}
      if(i===2){state.history.unshift(['New','https://new.example/',1710000000000]);state.history.pop()}
      if(i===3)state.history[0][0]='New 🌐 "quoted"'
      if(i===4)state.history.splice(18,1,['Another','https://changed.example/',1710000000001])
      if(i===5)state.bookmarks.splice(7,1)
      if(i===6)state.bookmarks[0][0]='Revised'
      if(i===7)delete state.toDelete
      if(i===8)state.tabs.splice(0,1)
      if(i===9){
       delete state.icons.example0
       state.icons.example1='updated'
       state.icons.newHost='b'.repeat(1500)
      }
      flush()
     }
     const before=count.save
     flush()
     return {bytes,count,unchanged:count.save-before}
    }finally{
     JSON.stringify=stringify
     Object.defineProperty(window,'innerWidth',savedWidth)
    }
   })()`)
   console.log(exe,result)
   let saved
   for(let i=0;i<200;i++){
    try{saved=JSON.parse(readFileSync(join(profileRoot(profile),'session.json'),'utf8'))}catch{}
    if(saved?.activeMarker===9)break
    await delay(25)
   }
   assert.equal(saved?.activeMarker,9)
   assert.equal(saved.history.length,2000)
   assert.equal(saved.history[0][0],'New 🌐 "quoted"')
   assert.equal(saved.history[1][0],'Page 1500')
   assert.equal(saved.history[18][0],'Another')
   assert.equal(saved.bookmarks.length,39)
   assert.equal(saved.bookmarks[0][0],'Revised')
   assert.equal(saved.tabs[0].id,saved.active)
   assert.equal(saved.tabs.length,101)
   assert.equal(saved.tabs.at(-1).used,1700000000100)
   assert.equal(Object.keys(saved.icons).length,40)
   assert(!('example0' in saved.icons))
   assert.equal(saved.icons.example1,'updated')
   assert.equal(saved.icons.newHost,'b'.repeat(1500))
   assert(!('toDelete' in saved))
   assert.equal(result.count.layout,24)
   if(index===builds.length-1){
    assert.equal(result.unchanged,0)
    assert(result.bytes.save<10000&&result.bytes.layout<3000)
   }
  }finally{await app.stop()}
 }
}finally{server.close();server.closeAllConnections()}
