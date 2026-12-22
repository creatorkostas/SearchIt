import {spawn} from 'node:child_process'
import {once} from 'node:events'
import {createInterface} from 'node:readline'
import {writeFileSync} from 'node:fs'

import {setTimeout as delay} from 'node:timers/promises'

const exe=process.argv[2]||'target/release/searchit.exe'
const pairs=Number(process.argv[3]||5)
const results=[]
const compare=process.argv[4]
const modes=compare?["baseline","standard","fast"]:["standard"]
async function trial(on,index,mode){
 const profile='BenchYT'+Date.now()
 const child=spawn(mode==='baseline'?compare:exe,['--mcp','--profile',profile,...(on?['--ubo']:[]),...(mode==='fast'?['--fast']:[])],{stdio:['pipe','pipe','inherit']})
 const lines=createInterface({input:child.stdout})[Symbol.asyncIterator]()
 let id=0
 const watchdog=setTimeout(()=>child.kill(),45000)
 async function call(action,args={}){
  child.stdin.write(JSON.stringify({jsonrpc:'2.0',id:++id,method:'tools/call',params:{name:'browse',arguments:{action,...args}}})+'\n')
  const line=await lines.next()
  if(line.done)throw Error('Browser exited')
  const {result}=JSON.parse(line.value)
  if(result.isError)throw Error(result.content[0].text)
  return result.content[0].text
 }
 try{
  await call('tabs')
  await delay(3500)
  const before=JSON.parse(await call('timing'))
  if(before.uboEnabled!==on) throw Error('Extension state mismatch '+before.uboEnabled)
  const start=performance.now()
  const dest=await call('open',{url:'https://www.youtube.com/'})
  const openMs=Math.round(performance.now()-start)
  let timing
  do {
   await delay(150)
   timing=JSON.parse(await call('timing'))
  }while((!timing.loadMs || timing.ready!=='complete') && performance.now()-start<30000)
  const elapsed=Math.round(performance.now()-start)
  const {origin,pathname}=new URL(dest)
  const sample={index,on,mode,openMs,elapsed,...timing,home:origin==='https://www.youtube.com'&&pathname==='/'&&timing.host==='www.youtube.com'}
  if(!sample.home || sample.status!==200 || sample.ready!=='complete'||!sample.loadMs||sample.uboEnabled!==on)sample.invalid=true
  return sample
 }finally{
  clearTimeout(watchdog)
  child.stdin.end()
  if(child.exitCode===null&&child.signalCode===null)await once(child,'exit')
 }
}
for(let i=0;i<pairs;i++){
 for(const on of i%2?[true,false]:[false,true]){
  for(let n=0;n<modes.length;n++){
   const mode=modes[(i+n+Number(on))%modes.length]
   const sample=await trial(on,i,mode).catch(e=>({on,index:i,mode,invalid:true,error:e.message}))
   console.log(JSON.stringify(sample))
   results.push(sample)
   writeFileSync(compare?'target/speed-youtube.json':'target/youtube-final.json',JSON.stringify(results,null,2))
  }
 }
 if(results.every(s=>s.invalid))break
}
for(const on of [false,true])for(const mode of modes){
 const rows=results.filter(s=>s.on===on&&s.mode===mode&&!s.invalid)
 for(const key of ['openMs','loadMs','elapsed']){
  const values=rows.map(s=>s[key]).sort((a,b)=>a-b)
  const mid=Math.floor(values.length/2)
  console.log({on,mode,key,values,median:values.length%2?values[mid]:(values[mid-1]+values[mid])/2})
 }
}

