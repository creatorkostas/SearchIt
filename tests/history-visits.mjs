// Run against a local release with both engines. All navigation stays on loopback.
import assert from 'node:assert/strict'
import {once} from 'node:events'
import {createServer} from 'node:http'
import {setTimeout as delay} from 'node:timers/promises'
import {start} from './ui.mjs'

const server=createServer((req,res)=>{
 res.writeHead(200,{'content-type':'text/html','cache-control':'no-store'})
 res.end('<!doctype html><title>'+req.url+'</title><h1>Local page</h1>')
}).listen(0,'127.0.0.1')
await once(server,'listening')
const origin='http://127.0.0.1:'+server.address().port
const failures=[]
async function run(engine){
 const app=await start(process.argv[2]||'target/debug/searchit.exe','visits-'+engine+'-'+process.pid,{args:['--no-ubo']})
 const {js}=app.shell
 async function until(expr){
  for(let n=0;n<100;n++){if(await js(expr))return;await delay(100)}
  assert.fail(expr+' '+JSON.stringify(await js('[state.tabs,peek,state.history.slice(0,5)]')))
 }
 try{
  await js(`state.updates=false;chooseEngine('${engine}')`)
  async function load(path,preview=false){
   const t=preview?'peek':'active()'
   await js(`${preview?'glance':'fresh'}('${origin}${path}')`)
   await until(`${t}?.title==='${path}'&&!${t}.loading&&!!${t}.servo===${engine==='servo'}`)
   return await js(t+'.id')
  }
  const first=await load('/first')
  await until("state.history[0]?.[1]==='"+origin+"/first'")
  await js("matches('first')")
  const second=await load('/second')
  await until("state.history[0]?.[1]==='"+origin+"/second'")
  // Deliver title events in a deterministic order, including a stale title
  // from another tab showing the same URL.
  const result=await js(`(()=>{
   const errors=[],check=(ok,message)=>{if(!ok)errors.push(message)}
   const a=tabById(${first}),b=tabById(${second}),time=state.history[1][2]
   receive(['title',a.id,'Finished later'])
   check(state.history[1][0]==='Finished later'&&state.history[1][2]===time,'late title')
   check(matches('finished later')[0]?.[1]===a.url,'updated search')
   const other={id:++next,title:'Second visit',url:b.url}
   visited(other)
   receive(['title',b.id,'Stale tab'])
   check(state.history[0][0]==='Second visit','older tab overwrote newer visit')
   state.history=[]
   receive(['title',a.id,'Cleared'])
   check(state.history.length===0,'title brought back a cleared visit')
   return errors
  })()`)
  failures.push(...result.map(error=>engine+' '+error))
  const preview=await load('/preview',true)
  await js(`receive(['page',${preview},{url:'${origin}/preview#section',loading:false}])`)
  await js('dismiss();render()')
  if(await js('state.history.length'))failures.push(engine+' preview recorded before keep')
  await js('state.history=[]')
  await load('/kept',true)
  await delay(200)
  await js("$('keep').click()")
  if(!await js(`state.history.length===1&&state.history[0][1]==='${origin}/kept'`))failures.push(engine+' missing kept preview')
  await js(`glance('${origin}/pending');$('keep').click()`)
  await until(`state.history[0]?.[1]==='${origin}/pending'&&active().title==='/pending'`)
  assert.equal(await js("state.history.filter(entry=>entry[1].endsWith('/pending')).length"),1)
  if(engine==='webview'){
   const timing=await js(`(()=>{
    state.history=Array.from({length:2000},(_,i)=>['Page '+i,'https://p'+i+'.test/',i])
    const times=[],t={url:'https://new.test/',title:'Repeated'}
    for(let n=0;n<11;n++){
     const start=performance.now()
     for(let i=0;i<200;i++){
      t.url='https://p'+(i%50)+'.test/'
      visited(t)
     }
     times.push(performance.now()-start)
    }
    return {median:times.sort((a,b)=>a-b)[5],count:state.history.length,unique:new Set(state.history.map(e=>e[1])).size}
   })()`)
   console.log('200 revisits in a 2,000-entry history',timing)
   assert.equal(timing.count,2000)
   assert.equal(timing.unique,2000)
  }
  console.log(engine,'history checks completed')
 }finally{await app.stop()}
}
try{
 for(const engine of ['webview','servo'])await run(engine)
 assert.deepEqual(failures,[])
}finally{server.close();server.closeAllConnections()}
