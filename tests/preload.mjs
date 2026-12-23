// Hovers real links through DevTools and checks which pages the server is asked for.
import {spawn} from 'node:child_process'
import {createServer} from 'node:http'
import {once} from 'node:events'
import {readFileSync,rmSync} from 'node:fs'
import {join} from 'node:path'
import {setTimeout as delay} from 'node:timers/promises'
import assert from 'node:assert/strict'
const exe=process.argv[2]||'target/debug/searchit.exe'
const seen=[]
const server=createServer(async(req,res)=>{
 seen.push([req.url,req.headers['sec-purpose']||''])
 if(req.url==='/next')await delay(400)
 res.setHeader('content-type','text/html')
 res.end(`<title>${req.url}</title><style>a{display:block;height:40px}body{margin:0}</style><a href="/next">Next</a><a href="/account/Logout">Leave</a><a href="/file" download>File</a><a href="http://localhost:${server.address().port}/other">Other site</a><a href="/out?to=https%3A%2F%2Fexample.test">Redirect</a>`)
})
server.listen(0,'127.0.0.1')
await once(server,'listening')
const url=`http://127.0.0.1:${server.address().port}/`
async function run(args,folder){
 seen.length=0
 const root=join(process.env.LOCALAPPDATA,'SearchIt',folder)
 rmSync(root,{recursive:true,force:true})
 const child=spawn(exe,['--no-ubo',...args],{stdio:'ignore',env:{...process.env,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--remote-debugging-port=0'}})
 const exited=once(child,'exit')
 try{
  // The page that warms the browser process closes again, so take one that stays for a second.
  let page,found,same=0
  for(let i=0;i<150&&!page;i++){
   await delay(100)
   try{
    const port=readFileSync(join(root,'native-default/EBWebView/DevToolsActivePort'),'utf8').split('\n')[0]
    const now=(await(await fetch(`http://127.0.0.1:${port}/json`)).json()).find(t=>t.type==='page')
    same=now&&now.id===found?same+1:0;found=now?.id
    if(same>=10)page=now
   }catch{}
  }
  assert(page,'site view not found')
  const socket=new WebSocket(page.webSocketDebuggerUrl)
  await once(socket,'open')
  let id=0;const waiting=new Map()
  socket.onmessage=e=>{const m=JSON.parse(e.data);waiting.get(m.id)?.(m.result);waiting.delete(m.id)}
  const cdp=(method,params={})=>new Promise(r=>{waiting.set(++id,r);socket.send(JSON.stringify({id,method,params}))})
  const mouse=(type,y,extra)=>cdp('Input.dispatchMouseEvent',{type,x:30,y,...extra})
  const title=async()=>(await cdp('Runtime.evaluate',{expression:'document.title'}))?.result?.value
  await cdp('Page.navigate',{url})
  while(await title()!=='/')await delay(50)
  await delay(500)
  for(const y of [60,100,140,180,20]){await mouse('mouseMoved',y);await delay(1000)}
  const hovered=seen.filter(r=>r[0]!=='/'&&r[0]!=='/favicon.ico').map(r=>r.join(' '))
  const start=performance.now()
  await mouse('mousePressed',20,{button:'left',clickCount:1})
  await mouse('mouseReleased',20,{button:'left',clickCount:1})
  while(await title()!=='/next'&&performance.now()-start<5000)await delay(5)
  const click=Math.round(performance.now()-start)
  socket.close()
  return {hovered,click,total:seen.filter(r=>r[0]==='/next').length}
 }finally{child.kill();await exited}
}
const guard=setTimeout(()=>{console.error('Timed out');process.exit(1)},60000)
try{
 const normal=await run(['--profile','preloadTest'],'Desktop-preloadTest')
 console.log('Normal',normal)
 const secret=await run(['--private','--profile','preloadTest'],'Private-preloadTest')
 console.log('Private',secret)
 assert.deepEqual(normal.hovered,['/next prefetch'])
 assert.equal(normal.total,1,'click reuses the hovered page')
 assert(normal.click<350,'click is faster than the 400 ms response')
 assert.deepEqual(secret.hovered,[])
 assert.equal(secret.total,1)
 console.log('Preload test passed')
}finally{clearTimeout(guard);server.close()}
