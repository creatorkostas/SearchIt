// Exercise the script, module and CSS loaders across a split UTF-8 code point.
import assert from 'node:assert/strict'
import {once} from 'node:events'
import {createServer} from 'node:http'
import {setTimeout as delay} from 'node:timers/promises'
import {start} from './ui.mjs'

const sources={
 '/classic.js':'window.classic="🌐"',
 '/module.js':'import {word} from "./export.js";window.fromModule=word',
 '/export.js':'export const word="🌐"',
 '/style.css':'#box{--word:🌐;width:123px}'
}
let result
const server=createServer((q,r)=>{
 if(q.url.startsWith('/result?')){
  result=JSON.parse(decodeURIComponent(q.url.slice(8)))
  return r.end()
 }
 if(Object.hasOwn(sources,q.url)){
  r.setHeader('content-type',q.url.endsWith('css')?'text/css;charset=utf-8':'text/javascript;charset=utf-8')
  const body=Buffer.from(sources[q.url]),at=body.indexOf(0xf0)
  if(at<0)return r.end(body)
  r.write(body.subarray(0,at+1))
  return setTimeout(()=>r.end(body.subarray(at+1)),25)
 }
 r.setHeader('content-type','text/html;charset=utf-8')
 r.end(`<!doctype html><title>Source buffers</title><link rel="stylesheet" href="/style.css">
 <script src="/classic.js"></script><script type="module" src="/module.js"></script>
 <div id="box" popover></div><button>Show</button><script>
 onload=()=>{
  const button=document.querySelector('button'),box=document.getElementById('box')
  const style=getComputedStyle(box)
  button.popoverTargetElement=box
  const associated=button.popoverTargetElement===box
  button.setAttribute('popovertarget','missing')
  const cleared=button.popoverTargetElement===null
  button.popoverTargetElement=box
  button.popoverTargetElement=null
  button.nonce='keep'
  const nonce=button.cloneNode().nonce
  fetch('/result?'+encodeURIComponent(JSON.stringify([window.classic,window.fromModule,
    style.getPropertyValue('--word').trim(),style.width,associated,cleared,
    button.popoverTargetElement===null,nonce])))
 }
 </script>`)
}).listen(0,'127.0.0.1')
await once(server,'listening')
const app=await start(process.argv[2]||'target/debug/searchit.exe','source-loader-'+process.pid,{args:['--no-ubo']})
try{
 await app.shell.js("chooseEngine('servo');fresh('http://127.0.0.1:"+server.address().port+"/')")
 for(let i=0;i<300&&!result;i++)await delay(100)
 assert(await app.shell.js('!!active().servo&&!active().crashed'))
 assert.deepEqual(result,['🌐','🌐','🌐','123px',true,true,true,'keep'])
 console.log('Split UTF-8 sources, attribute reflection and nonce cloning passed')
}finally{await app.stop();server.close()}
