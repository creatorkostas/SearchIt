// Verify the actual first request after a switch, including HttpOnly cookies.
import assert from 'node:assert/strict'
import {once} from 'node:events'
import {createServer} from 'node:http'
import {setTimeout as delay} from 'node:timers/promises'
import {start,profileRoot} from './ui.mjs'
import {readFileSync,existsSync} from 'node:fs'
import {join} from 'node:path'

const requests=[]
const server=createServer((req,res)=>{
 const engine=/Servo/.test(req.headers['user-agent'])?'servo':'web'
 const cookie=req.headers.cookie||''
 res.setHeader('content-type','text/html')
 res.setHeader('cache-control','no-store')
 if(req.url==='/login'||req.url==='/other-login'){
  res.setHeader('set-cookie',[
   'session='+(req.url==='/login'?'synthetic-one':'synthetic-other')+'; HttpOnly; SameSite=Lax; Path=/mail',
   'prefs=blue; Max-Age=600; Path=/',
   'remember=yes; Max-Age=600; HttpOnly; Path=/mail',
   'private=other-path; Path=/elsewhere'
  ])
  res.writeHead(302,{location:req.url==='/login'?'/mail/inbox':'/mail/other'});return res.end()
 }
 if(req.url==='/mail/inbox'&&engine==='servo'&&cookie.includes('session=synthetic-one'))
  res.setHeader('set-cookie','session=synthetic-two; HttpOnly; SameSite=Lax; Path=/mail')
 if(req.url==='/mail/logout')res.setHeader('set-cookie',[
  'session=; HttpOnly; Path=/mail; Max-Age=0',
  'remember=; HttpOnly; Path=/mail; Max-Age=0'
 ])
 if(!req.url.startsWith('/mail/'))return res.end()
 const n=requests.push({engine,path:req.url,cookie})
 res.end(`<title>request ${n}</title><h1>Mail</h1>
 <script>if(document.cookie.includes('session='))document.title='HttpOnly lost'</script>`)
}).listen(0,'127.0.0.1')
await once(server,'listening')
const origin='http://127.0.0.1:'+server.address().port
const profile='engine-sessions-'+process.pid
let app
try{
 app=await start(process.argv[2]||'target/debug/searchit.exe',profile,{args:['--no-ubo']})
 const {js}=app.shell
 const visit=async(action,engine,path,expected)=>{
  const n=requests.length+1
  await js(action)
  for(let i=0;i<150;i++){
   if(await js(`active().title==="request ${n}"&&!active().loading`))break
   await delay(100)
  }
  assert.deepEqual(requests[n-1]&&{...requests[n-1],cookie:requests[n-1].cookie.split('; ').filter(Boolean).sort()},
   {engine,path,cookie:expected},action)
  assert.equal(await js('active().title'),'request '+n,action)
  assert.equal(requests.length,n,'single navigation')
 }
 const first=['prefs=blue','remember=yes','session=synthetic-one']
 const second=['prefs=blue','remember=yes','session=synthetic-two']
 await visit(`fresh('${origin}/login')`,'web','/mail/inbox',first)
 await js("Promise.all([chooseEngine('servo'),chooseEngine('webview')])")
 await delay(350)
 assert.equal(await js("!active().servo&&handoffs.size===0"),true)
 assert.equal(requests.length,1,'canceled switch kept the original page')
 await visit("chooseEngine('servo')",'servo','/mail/inbox',first)
 await visit('useWeb(active())','web','/mail/inbox',second)
 const web=await app.connect('native-default',t=>t.url===origin+'/mail/inbox')
 const {cookies}=await web.cdp('Network.getCookies',{urls:[origin+'/mail/inbox']})
 const session=cookies.find(c=>c.name==='session')
 assert.equal(session.httpOnly,true)
 assert.equal(session.path,'/mail')
 assert.equal(session.sameSite,'Lax')
 assert.equal(session.session,true)
 assert.equal(cookies.find(c=>c.name==='prefs').session,false)
 await visit('useServo(active())','servo','/mail/inbox',second)
 await visit(`fresh('${origin}/mail/inbox','other')`,'servo','/mail/inbox',[])
 await js('closeTab(active().id)')
 await visit(`open('${origin}/mail/logout')`,'servo','/mail/logout',second)
 await visit("chooseEngine('webview')",'web','/mail/logout',['prefs=blue'])
 await visit(`open('${origin}/mail/inbox')`,'web','/mail/inbox',['prefs=blue'])
 const jar=join(profileRoot(profile),'servo-default/cookie_jar.json')
 for(let i=0;i<50&&!existsSync(jar);i++)await delay(100)
 assert.ok(existsSync(jar),'Servo shut down and saved its own jar')
 assert.doesNotMatch(readFileSync(jar,'utf8'),/blue/)
 for(const name of ['session.json','debug.log','servo-default/cookie_jar.json']){
  const file=join(profileRoot(profile),name)
  if(existsSync(file))assert.doesNotMatch(readFileSync(file,'utf8'),/synthetic-(one|two)/)
 }
 // Start a new sign-in in Servo, then move both halves of a split together.
 await visit("chooseEngine('servo')",'servo','/mail/inbox',['prefs=blue'])
 const other=['prefs=blue','remember=yes','session=synthetic-other']
 await visit(`fresh('${origin}/other-login','other')`,'servo','/mail/other',other)
 await js("panes=state.tabs.filter(t=>t.url).map(t=>t.id);render()")
 for(const [setting,engine] of [['webview','web'],['servo','servo']]){
  const before=requests.length
  await js(`chooseEngine('${setting}')`)
  for(let i=0;i<150;i++){
   if(requests.length>=before+2&&await js('shown().length===2&&shown().every(t=>!t.loading)'))break
   await delay(100)
  }
  const seen=requests.slice(before).sort((a,b)=>a.path.localeCompare(b.path))
  assert.equal(seen.length,2,JSON.stringify(seen))
  assert.deepEqual(seen.map(r=>[r.engine,r.path,r.cookie.split('; ').sort()]),[
   [engine,'/mail/inbox',['prefs=blue']],[engine,'/mail/other',other]
  ])
 }
 console.log('Engine switches preserved HttpOnly sessions, rotation, scope, isolation and logout')
}finally{
 await app?.stop()
 server.close()
}
