// An agent works in a marked tab of the desktop window, asks for each site, and saves a task the user runs.
import {spawn} from 'node:child_process';import {createServer} from 'node:http';import {createInterface} from 'node:readline';import {once} from 'node:events';import {setTimeout as delay} from 'node:timers/promises'
import {start} from './ui.mjs'
const exe=process.argv[2]||'target/debug/searchit.exe',profile='windowTest',task='Test task '+process.pid
let failed=false,last=''
const ok=(n,v,extra='')=>{if(!v){failed=true;console.error('FAIL',n,extra)}}
const server=createServer((q,r)=>{if(q.url.startsWith('/found'))last=q.url;r.setHeader('content-type','text/html')
 r.end(q.url==='/shop'?`<title>Shop</title><main><input aria-label="Search"><button onclick="location='/found?'+document.querySelector('input').value">Go</button><button onclick="document.querySelector('p').textContent=confirm('Buy?')">Go</button><p></p><a href="http://localhost:${port}/other">Elsewhere</a></main>`:`<title>${q.url}</title><main>Page ${q.url} <input autofocus></main>`)}).listen(0)
await once(server,'listening');const port=server.address().port,u=`http://127.0.0.1:${port}`
const a=await start(exe,profile,{args:['--no-ubo']}),j=a.shell.js
const until=async(n,x)=>{for(let i=0;i<100;i++){if(await j(x))return true;await delay(100)}ok(n,false);return false}
const press=async text=>{await until('button '+text,`!!([...$('agent').querySelectorAll('button')].find(b=>b.textContent===${JSON.stringify(text)}))&&!$('agent').hidden`);await j(`[...$('agent').querySelectorAll('button')].find(b=>b.textContent===${JSON.stringify(text)}).click()`)}
let children=[]
function client(){
 const child=spawn(exe,['--mcp','--window','--profile',profile],{stdio:['pipe','pipe','inherit']}),lines=createInterface({input:child.stdout})[Symbol.asyncIterator]();let id=0
 children.push(child)
 return {child,call:async(action,params={})=>{child.stdin.write(JSON.stringify({jsonrpc:'2.0',id:++id,method:'tools/call',params:{name:'browse',arguments:{action,...params}}})+'\n');const r=JSON.parse((await lines.next()).value).result;return (r.isError?'ERROR ':'')+r.content[0].text}}
}
const timer=setTimeout(()=>{console.error('FAIL timeout');process.exit(1)},75000)
try{
 await j(`open('${u}/mine')`);await until('own page',`active().title==='/mine'&&!active().loading`)
 const c=client()
 ok('closed by default',/turn on Settings/.test(await c.call('open',{url:u+'/shop'})))
 await j('state.agents=true;sendAgents()');await delay(300)
 ok('own tabs stay private',/Use open first/.test(await c.call('read')))
 let r=c.call('open',{url:u+'/shop'});await press('Not now');ok('refused',/does not allow 127/.test(await r),await r)
 c.child.stdin.end();await once(c.child,'exit');await delay(300)
 const d=client()
 r=d.call('open',{url:u+'/shop'});await press('Allow once');ok('allowed',(await r)===u+'/shop',await r)
 await until('agent tab titled',`state.tabs.find(t=>t.agent).title==='Shop'`)
 ok('user keeps their tab',await j(`active().title==='/mine'&&state.tabs.filter(t=>t.agent).length===1`))
 ok('second agent waits its turn',/using the window/.test(await client().call('open',{url:u+'/shop'})))
 ok('snapshot',/0 text Search/.test(r=await d.call('snapshot')),r)
 ok('fill',(r=await d.call('fill',{name:'Search',text:'lamp'}))==='ok',r)
 ok('works behind the front tab',/new page[^]*\/found\?lamp/.test(r=await d.call('click',{ref:1})),r)
 ok('front tab unchanged',await j(`active().title==='/mine'`))
 ok('saved',/Saved 3 steps/.test(r=await d.call('save',{name:task})),r)
 await d.call('open',{url:u+'/shop'})
 await j("send('minimize')");await delay(800);ok('works while minimized',/kettle/.test(r=await d.call('fill',{name:'Search',text:'kettle'})+await d.call('click',{ref:1})),r)
 await j("send('maximize')");await d.call('open',{url:u+'/shop'})
 ok('dialog dismissed',/dismissed/.test(r=await d.call('click',{ref:2})),r)
 r=d.call('click',{name:'Elsewhere'});await press('Always');ok('new site asks first',/other/.test(await r),await r)
 ok('always is kept',await j(`state.agentSites.join()==='localhost'`))
 await j(`select(state.tabs.find(t=>t.agent).id)`);await press('Pause');await delay(200);ok('paused',/paused you/.test(r=await d.call('read')),r)
 await press('Continue');ok('continues',/Page \/other/.test(r=await d.call('read')),r)
 await press('Stop');await until('mark removed',`!state.tabs.some(t=>t.agent)&&$('agent').hidden`);ok('stopped',/stopped this session/.test(r=await d.call('read')),r)
 d.child.stdin.end();await once(d.child,'exit');await delay(300)
 // The user runs the saved job
 last='';await j(`state.agentSites=['127.0.0.1'];sendAgents();showTasks()`);await until('task listed',`panel.textContent.includes('${task}')`)
 await j(`hide();runTask('${task}')`);await until('task finished',`$('toast').textContent.includes('finished')`);ok('task did the job',last==='/found?lamp',last)
 ok('task tab shown',await j(`active().title.startsWith('/found')&&!active().agent`))
 await j('state.agents=false;sendAgents()');await delay(300);ok('closed again',/turn on Settings/.test(r=await client().call('open',{url:u+'/shop'})),r)
}catch(e){failed=true;console.error(e)}finally{clearTimeout(timer);await j(`send('agent-forget',{name:'${task}'})`);await delay(300);for(const c of children)c.kill();await a.stop();server.close();server.closeAllConnections()}
console.log(failed?'Window test failed':'Window test passed');process.exit(failed?1:0)
