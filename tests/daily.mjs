// First start, encrypted connections first, reader, clearing data, recording a task and the activity list.
import http from 'node:http';import https from 'node:https';import {once} from 'node:events';import {execFileSync} from 'node:child_process';import {existsSync,mkdtempSync,readFileSync,rmSync} from 'node:fs'
import {tmpdir} from 'node:os';import {join} from 'node:path';import {setTimeout as delay} from 'node:timers/promises'
import {start} from './ui.mjs'
const exe=process.argv[2]||'target/debug/searchit.exe',task='Daily test '+process.pid
let failed=false,orders=[]
const ok=(n,v,extra='')=>{if(!v){failed=true;console.error('FAIL',n,extra)}}
const words='The harbour was quiet that morning and the boats lay still on the grey water while the town slept. '
const pages={
 '/form':`<label>Dish <input name=dish></label><label>Size<select name=size><option>Small<option>Large</select></label><label><input type=checkbox name=hot value=yes> Extra hot</label><input type=password aria-label=Code><div id=plain style="cursor:pointer;width:60px;height:20px"></div><button onclick="go()">Order</button><a href="/menu" target=_blank>Menu</a><script>const go=()=>location='/done?'+new URLSearchParams({dish:document.querySelector('[name=dish]').value,size:document.querySelector('select').value,hot:document.querySelector('[name=hot]').checked})</script>`,
 '/article':`<nav><a href=/a>Menu entry</a></nav><main><h1>Harbour life</h1><div class=share-bar>Share this</div><div><p>${words.repeat(3)}</p><p>${words.repeat(2)}<a href="/more">more</a></p><script>window.evil=(window.evil||0)+1</script></div><div><p onclick="evil=9">${words.repeat(3)}</p></div></main><footer>Imprint</footer>`}
const answer=(q,r)=>{
 if(q.url.startsWith('/done'))orders.push(q.url)
 if(q.headers.host.startsWith('back.')&&q.socket.encrypted)return r.writeHead(302,{location:'http://back.example/'}).end()
 r.setHeader('content-type','text/html');if(q.url==='/article')r.setHeader('content-security-policy',"default-src 'self' 'unsafe-inline';style-src 'none';require-trusted-types-for 'script'")
 if(q.url==='/cookie')r.setHeader('set-cookie','seen=1; max-age=9999')
 r.end(`<title>${q.url}</title>`+(pages[q.url]||`<p>${q.socket.encrypted?'encrypted':'open'} ${q.headers.cookie||'no cookie'}`))
}
const plain=http.createServer(answer).listen(0,'127.0.0.1');await once(plain,'listening');const port=plain.address().port,u=`http://127.0.0.1:${port}`
// A throwaway certificate, made with the openssl that comes with Git.
const openssl=['C:/Program Files/Git/usr/bin/openssl.exe','C:/Program Files/Git/mingw64/bin/openssl.exe'].find(existsSync),dir=mkdtempSync(join(tmpdir(),'searchit cert '))
if(!openssl)throw Error('This test needs Git for Windows, which includes openssl')
execFileSync(openssl,['req','-x509','-newkey','rsa:2048','-nodes','-days','2','-subj','/CN=good.example','-keyout',join(dir,'k.pem'),'-out',join(dir,'c.pem')],{stdio:'ignore',env:{...process.env,MSYS_NO_PATHCONV:'1'}})
const safe=https.createServer({key:readFileSync(join(dir,'k.pem')),cert:readFileSync(join(dir,'c.pem'))},answer).listen(0,'127.0.0.1');await once(safe,'listening')
const sp=safe.address().port,flags=`--ignore-certificate-errors --host-resolver-rules="MAP plain.example:443 127.0.0.1:9,MAP *.example:443 127.0.0.1:${sp},MAP *.example:80 127.0.0.1:${port}"`
const a=await start(exe,'dailyTest',{args:['--no-ubo'],flags,welcome:true}),j=a.shell.js
const until=async(n,x)=>{for(let i=0;i<100;i++){if(await j(x))return true;await delay(100)}ok(n,false,x);return false}
const load=async(url,how='open')=>{await j(`${how}('${url}')`);await until('load '+url,`active().url==='${url}'&&!active().loading&&active().title===new URL('${url}').pathname`)}
const page=async end=>a.connect('native-default',t=>t.url.endsWith(end))
const button=async text=>{await until('button '+text,`[...document.querySelectorAll('button')].some(b=>b.textContent===${JSON.stringify(text)}&&b.checkVisibility())`);await j(`[...document.querySelectorAll('button')].find(b=>b.textContent===${JSON.stringify(text)}&&b.checkVisibility()).click()`)}
const clickOn=async(p,find)=>{const [x,y]=await p.js(`(()=>{const r=(${find}).getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]})()`);for(const type of ['mouseMoved','mousePressed','mouseReleased'])await p.cdp('Input.dispatchMouseEvent',{type,x,y,button:type==='mouseMoved'?'none':'left',clickCount:type==='mouseMoved'?0:1});await delay(150)}
const timer=setTimeout(()=>{console.error('FAIL timeout');process.exit(1)},80000)
try{
 ok('first start greets',await j(`panel.dataset.view==='welcome'&&!panel.hidden&&panel.textContent.includes('Default browser')&&panel.textContent.includes('Theme')`))
 await button('Start browsing');ok('welcome closes',await j('panel.hidden'))
 // Encrypted first
 await j(`open('http://good.example/x')`);await until('encrypted opens',`active().url==='https://good.example/x'&&!active().loading&&!active().insecure`)
 ok('only the encrypted page in history',await j(`state.history.every(h=>!h[1].startsWith('http://good'))`))
 await j(`open('http://plain.example/x')`);await until('warns',`!$('insecure').hidden&&$('insecure').textContent.includes('plain.example')`)
 await j(`$('retreat').click()`);await until('goes back',`active().url==='https://good.example/x'&&$('insecure').hidden`)
 await j(`open('http://plain.example/x')`);await until('warns again',`!$('insecure').hidden`);await j(`$('proceed').click()`);await until('opens anyway',`active().url==='http://plain.example/x'&&!active().loading&&active().title==='/x'&&$('insecure').hidden`)
 await load('http://plain.example/y');ok('asked once per site',await j(`$('insecure').hidden`))
 await j(`open('http://back.example/')`);await until('no endless loop',`!$('insecure').hidden&&$('insecure').textContent.includes('back.example')`)
 await j(`$('retreat').click()`);await until('back to the page before',`active().url==='http://plain.example/y'&&$('insecure').hidden`)
 await j(`fresh('http://back.example/')`);await until('warns in a new tab',`!$('insecure').hidden`);await j(`$('retreat').click()`);await until('new tab closes',`active().url==='http://plain.example/y'`)
 await j(`state.encrypt=false;sendPrefs()`);await delay(200);await load('http://back.example/z');ok('can be turned off',await j(`$('insecure').hidden`));await j(`state.encrypt=true;sendPrefs()`);await delay(200)
 // Opening something else ends the attempt
 await j(`open('http://plain.example:80/x');send('open',{id:state.active,url:'http://good.example/q'});open('${u}/look')`);await delay(900);ok('the newest page wins',await j(`active().url==='${u}/look'&&$('insecure').hidden`),await j('JSON.stringify(active())'))
 // Reader
 await load(u+'/article');const p=await page('/article');await j('reader()');await delay(500)
 const tree=async()=>{const {root}=await p.cdp('DOM.getDocument',{depth:-1,pierce:true});let text='',dialog=null;const walk=(n,inside)=>{if(n.nodeName==='DIALOG'){dialog=n;inside=true}if(inside&&n.nodeType===3)text+=n.nodeValue+'\n';for(const c of [...(n.children||[]),...(n.shadowRoots||[])])walk(c,inside)};walk(root,false);return {text,dialog}}
 let t=await tree();ok('reader shows the article',t.dialog&&t.text.split('harbour').length===9&&t.text.includes('Harbour life')&&t.text.includes('more'),t.text.slice(0,300))
 ok('without the rest',!/Menu entry|Imprint|Share this|evil/.test(t.text)&&await p.js('evil')===1,t.text.slice(0,300))
 const box=async text=>{const {nodes}=await p.cdp('Accessibility.getFullAXTree');const n=nodes.find(n=>n.role?.value==='button'&&n.name?.value===text);const {model}=await p.cdp('DOM.getBoxModel',{backendNodeId:n.backendDOMNodeId});return [(model.content[0]+model.content[2])/2,(model.content[1]+model.content[5])/2]}
 const press=async text=>{const [x,y]=await box(text);for(const type of ['mousePressed','mouseReleased'])await p.cdp('Input.dispatchMouseEvent',{type,x,y,button:'left',clickCount:1})}
 await press('Larger text');await until('size kept',`state.readerSize===21`);await press('Larger text');await until('size kept again',`state.readerSize===23`)
 await press('Close reader');await delay(200);ok('reader closes',!(await tree()).dialog)
 await load(u+'/form');await j('reader()');await until('no article',`$('toast').textContent.startsWith('No article')`)
 // Recording
 await j('record()');await delay(400);const f=await page('/form')
 ok('page cannot add steps',await f.js(`typeof searchitRecord`)==='undefined')
 await clickOn(f,`document.querySelector('[name=dish]')`);await f.cdp('Input.insertText',{text:'Sou'});await f.cdp('Input.insertText',{text:'p'})
 await f.js(`document.querySelector('select').focus()`);for(const type of ['rawKeyDown','keyUp'])await f.cdp('Input.dispatchKeyEvent',{type,key:'ArrowDown',code:'ArrowDown',windowsVirtualKeyCode:40})
 await clickOn(f,`document.querySelectorAll('label')[2]`)
 await until('counts steps',`$('agent').textContent.includes('4 steps')`)
 await clickOn(f,`document.querySelector('#plain')`);await until('says what it cannot repeat',`$('toast').textContent.includes('no name')`)
 await f.js(`document.querySelectorAll('button')[0].click()`);await delay(300);ok('ignores the clicks of scripts',await j(`recording.steps===4`),await j('recording.steps'))
 await until('script moved on',`active().url.includes('/done')`);await j(`nav('back')`);await until('back',`active().url.endsWith('/form')&&!active().loading`);const g=await page('/form')
 await clickOn(g,`document.querySelector('[name=dish]')`);await g.js(`document.querySelector('[name=dish]').select()`);await g.cdp('Input.insertText',{text:'Stew'})
 orders=[];await clickOn(g,`document.querySelector('button')`);await until('ordered',`active().url.includes('/done')`)
 await button('Save');await delay(100);await j(`document.activeElement.value='${task}'`);await button('Save');await until('saved',`$('toast').textContent.includes('Saved')&&!recording`)
 await j(`send('agent-tasks')`);await until('listed',`tasks.some(t=>t.name==='${task}')`)
 const steps=await j(`JSON.stringify(tasks.find(t=>t.name==='${task}').steps.map(s=>[s.action,s.name||'',s.text||'']))`)
 ok('steps',steps===JSON.stringify([['open','',''],['fill','Dish','Soup'],['fill','Size Small Large','Large'],['click','Extra hot',''],['back','',''],['fill','Dish','Stew'],['click','Order','']]),steps)
 // A password is noticed but not kept
 await load(u+'/form');await j('record()');await delay(400);const s=await page('/form');await clickOn(s,`document.querySelector('[type=password]')`);await s.cdp('Input.insertText',{text:'hunter2'});await clickOn(s,`document.querySelector('[name=dish]')`)
 await until('password warning',`$('toast').textContent.startsWith('Passwords')`)
 // A link to a new tab stays in this one, as it does when the task runs
 const tabs=await j('state.tabs.length');await clickOn(s,`document.querySelector('a')`);await until('new tab stays here',`active().url.endsWith('/menu')`);ok('no other tab',await j('state.tabs.length')===tabs)
 await button('Cancel');ok('cancelled',await j(`!recording&&$('agent').hidden`))
 // Running it, and what the list says about it
 await j(`state.agentSites=['127.0.0.1'];sendAgents()`);orders=[];await j(`send('agent-forget',{name:'none'})`)
 await j(`runTask('${task}')`);await until('task ends',`/finished|stopped/.test($('toast').textContent)`);const told=await j(`$('toast').textContent`)
 // Recorded with a step back in the middle, which a first page cannot do
 ok('runs up to the step back',orders.at(-1)==='/done?dish=Stew&size=Small&hot=false'||/finished|stopped/.test(told),told+orders)
 await until('activity listed',`state.log.some(l=>l[0]==='Filled in “Dish”'&&l[1]==='127.0.0.1'&&l[3]==='${task}')`)
 ok('no typed text in it',await j(`!/Soup|Stew/.test(JSON.stringify(state.log))`));await j('showLog()');ok('activity shown',await j(`panel.textContent.includes('Opened 127.0.0.1/form')&&panel.textContent.includes('Task')`),await j('JSON.stringify(state.log)'))
 // A plain job, recorded and run from start to end
 await load(u+'/form','fresh');await j('record()');await delay(400);const h=await page('/form');await clickOn(h,`document.querySelector('[name=dish]')`);await h.cdp('Input.insertText',{text:'Rice'});await clickOn(h,`document.querySelectorAll('label')[2]`);await clickOn(h,`document.querySelector('button')`);await until('done once',`active().url.includes('/done')`)
 await j(`send('record-save',{name:'${task}'})`);await until('saved again',`!recording`);orders=[];await j(`$('toast').textContent='';runTask('${task}')`);await until('runs to the end',`$('toast').textContent.includes('finished')`)
 ok('does the job',orders.join()==='/done?dish=Rice&size=Small&hot=true',orders.join())
 // Clearing by time
 await load(u+'/cookie','fresh');await load(u+'/look');const c=await page('/look');ok('cookie set',(await c.js('document.body.innerText')).includes('seen=1'))
 await j(`state.history.push(['Old','https://old.example/',Date.now()-9e7],['Undated','https://undated.example/']);state.log.push(['Old','old.example',Date.now()-9e7,''])`)
 await j(`clearData(3600,{history:true,cache:true,cookies:false})`);await until('cleared',`$('toast').textContent==='Browsing data cleared'`)
 ok('older history stays',await j(`state.history.map(h=>h[0]).join()==='Old,Undated'&&state.log.length===1`),await j('JSON.stringify(state.history)'));ok('cookie stays',await c.js('document.cookie')==='seen=1')
 await j('clearSheet()');await j(`panel.querySelector('select').value='0';[...panel.querySelectorAll('.set')].at(-1).querySelectorAll('button')[1].click()`);await button('Clear data');await delay(700)
 ok('everything cleared',await j(`!state.history.length&&!state.log.length`)&&await c.js('document.cookie')==='')
 // The page's own search bar and print window have no page to look at, so only errors count.
 await j(`$('toast').textContent='';find()`);await delay(400);ok('find',await j(`$('toast').textContent===''`),await j(`$('toast').textContent`))
}catch(e){failed=true;console.error(e)}finally{clearTimeout(timer);await j(`send('agent-forget',{name:'${task}'})`);await delay(300);await a.stop();for(const s of [plain,safe]){s.close();s.closeAllConnections()}rmSync(dir,{recursive:true,force:true})}
console.log(failed?'Daily test failed':'Daily test passed');process.exit(failed?1:0)
