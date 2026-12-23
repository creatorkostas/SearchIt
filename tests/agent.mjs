import {spawn} from 'node:child_process'
import {createServer} from 'node:http'
import {createInterface} from 'node:readline'
import {mkdirSync,writeFileSync} from 'node:fs'
import assert from 'node:assert/strict'
import {once} from 'node:events'
const server=createServer((req,res)=>{
 if(req.url==='/download'){
  res.setHeader('content-disposition','attachment; filename="test.txt"')
  return res.end('hello')
 }
 res.setHeader('content-type','text/html')
 if(req.url==='/edge')return res.end(`<title>Edge</title><main><p>Start</p><div contenteditable aria-label="Note">old</div><label><input type="checkbox" style="display:none">Agree</label>
  <button disabled>Send</button><button>Save</button><button>Save as</button><button id="twin">Save as</button><select aria-label="Size"><option>Small<option>Large</select>
  <a href="/two" target="_blank">Popup</a><button id="pick">Choose file</button><input type="password" aria-label="Pin" value="secret9"><input aria-label="Fixed" readonly>
  <button id="away">Leave</button><iframe src="http://localhost:${server.address().port}/editor" style="width:300px;height:150px"></iframe><iframe src="/outer" style="width:300px;height:150px"></iframe></main>
  <script>const p=document.querySelector('p');document.querySelector('[contenteditable]').addEventListener('beforeinput',e=>p.textContent='Typed '+e.data)
  document.querySelector('[type=checkbox]').onchange=e=>p.textContent='Agreed '+e.target.checked
  document.querySelector('#pick').onclick=()=>{const f=document.createElement('input');f.type='file';f.click();p.textContent='Picker asked'}
  document.querySelector('#away').onclick=()=>setTimeout(()=>location='/two',60)</script>`)
 if(req.url==='/editor')return res.end('<div contenteditable aria-label="Message">old</div><input aria-label="Code"><p></p><script>const p=document.querySelector("p");document.querySelector("div").addEventListener("beforeinput",e=>p.textContent="Sent "+e.data);document.querySelector("input").onkeydown=e=>p.textContent="Key "+e.key</script>')
 if(req.url==='/outer')return res.end('<iframe src="/inner" style="width:250px;height:100px"></iframe>')
 if(req.url==='/inner')return res.end('<button onclick="this.after(\'Deep done\')">Deep</button>')
 if(req.url==='/two')return res.end('<title>Two</title><main>Second page<a href="/edge">Return</a></main>')
 res.end(`<!doctype html><title>Agent</title><main><h1>News</h1><p>Hello $10</p><form><input aria-label="Name"><button type="button" onclick="document.querySelector('p').textContent='Ready'">Change</button></form>
 <a href="/download" download>Save</a><input type="file" onchange="document.querySelector('p').textContent=this.files[0].name"><table><tr><td>A</td></tr></table></main><script>console.log('hello agent')</script>`)
})
server.listen(0)
await once(server,'listening')
const url='http://127.0.0.1:'+server.address().port+'/'
const dir='target/transfer'
mkdirSync(dir,{recursive:true})
writeFileSync(dir+'/fixture.txt','synthetic')
async function session(options,run){
 const child=spawn(process.argv[2]||'target/debug/searchit.exe',['--mcp',...options],{stdio:['pipe','pipe','inherit']})
 const lines=createInterface({input:child.stdout})[Symbol.asyncIterator]()
 let id=0
 const timeout=setTimeout(()=>child.kill(),55000)
 async function browse(action,params={},fail=false){
  child.stdin.write(JSON.stringify({jsonrpc:'2.0',id:++id,method:'tools/call',params:{name:'browse',arguments:{action,...params}}})+'\n')
  const reply=JSON.parse((await lines.next()).value)
  const {text,data}=reply.result.content[0]
  assert.equal(reply.result.isError,fail,action+' '+text)
  return data||text
 }
 try {await run(browse)}finally{clearTimeout(timeout);child.stdin.end();if(child.exitCode===null)await once(child,'exit')}
}
try {
 await session(['--uploads',dir,'--downloads',dir,'--max-tabs','2'],async b=>{
  await b('open',{url})
  const timing=JSON.parse(await b('timing'))
  assert.equal(timing.host,'127.0.0.1')
  assert.equal(timing.status,200)
  assert.equal(timing.uboEnabled,false)
  const snap=await b('snapshot')
  assert.match(snap,/0 text Name/)
  assert.match(await b('markdown'),/# News/)
  assert.match(await b('search',{text:'hello'}),/Hello/)
  for(const kind of ['links','prices','forms','tables'])assert(JSON.parse(await b('structured',{kind})).length)
  assert((await b('read',{tokens:2})).length<=6)
  assert.match(await b('console'),/hello agent/)
  assert.match(await b('network'),/response/)
  assert.match(await b('metrics'),/JSHeapUsedSize/)
  assert.match(await b('screenshot',{scale:0.25}),/^iVBOR/)
  assert.match(await b('screenshot',{ref:1}),/^iVBOR/)
  assert.match(await b('batch',{steps:[{action:'click',ref:1},{action:'wait',text:'Ready'}]}),/Ready/)
  assert.equal(await b('diff'),'unchanged')
  assert.match(await b('snapshot'),/1 button Change/)
  await b('upload',{ref:3,file:'fixture.txt'})
  await b('wait',{text:'fixture.txt'})
  await b('click',{ref:2})
  let saved=''
  for(let i=0;i<50&&!saved.includes('test.txt');i++){await new Promise(r=>setTimeout(r,200));saved=await b('downloads')}
  assert.match(saved,/test.txt/)
  await b('new',{url})
  assert.equal(JSON.parse(await b('tabs')).length,2)
  await b('new',{},true)
  await b('switch',{tab:1})
  await b('close',{tab:2})
  assert.match(await b('history'),/0 open/)
  assert.equal(await b('replay',{index:0}),url)
 })
 await session(['--popups'],async b=>{
  const edge=url+'edge'
  await b('open',{url:edge})
  const snap=await b('snapshot',{tokens:900})
  assert(!snap.includes('secret9')&&/password Pin filled/.test(snap),snap)
  assert.match(snap,/="Small" of Small\|Large/)
  assert.match(snap,/frame 127.0.0.1:\d+\n\d+ submit Deep/)
  assert.match(await b('snapshot',{text:'nothing like it'}),/No control matches/)
  assert.match(await b('snapshot',{limit:120}),/More controls: filter/)
  await b('fill',{name:'Note',text:'new text'})
  assert.match(await b('read'),/Typed new text new text/)
  assert.match(await b('fill',{name:'Message',text:'framed'}),/Sent framed/)
  assert.match(await b('press',{name:'Code',text:'x'}),/Key x/)
  assert.match(await b('fill',{name:'Note',text:''}),/Typed null/)
  assert.match(await b('click',{name:'Agree'}),/Agreed true/)
  assert.match(await b('click',{name:'Send'},true),/disabled/)
  await b('click',{name:'Save'})
  assert.match(await b('click',{name:'Save as'},true),/2 controls match/)
  assert.match(await b('click',{name:'Missing'},true),/No control named/)
  assert.match(await b('click',{name:'Size'},true),/Use fill/)
  assert.match(await b('fill',{name:'Size',text:'Huge'},true),/Options: Small, Large/)
  await b('fill',{name:'Fixed',text:'x'},true)
  await b('press',{text:'Hyper+x'},true)
  assert.match(await b('click',{name:'Choose file'}),/Picker asked/)
  await b('screenshot',{ref:100000},true)
  assert.match(await b('click',{name:'Deep'}),/Deep done/)
  assert.match(await b('click',{name:'Popup'}),/opened tab 2 .*two/)
  assert.equal(JSON.parse(await b('tabs')).length,2)
  assert.match(await b('click',{name:'Leave'}),/new page\nTwo/)
  assert.match(await b('back'),/new page\nEdge/)
 })
 await session(['--read-only','--allow','127.0.0.1'],async b=>{
  await b('open',{url})
  await b('open',{url:'http://localhost/'},true)
  await b('click',{ref:1},true)
  await b('press',{text:'Enter'},true)
  assert.match(await b('scroll',{text:'bottom'}),/^at /)
  assert.match(await b('read'),/News/)
 })
 console.log('Advanced MCP tests passed')
}finally{server.close()}

