// Building a task by hand: blanks, optional steps, repeats, waiting, pictures, page text and the user's own part.
import {createServer} from 'node:http';import {once} from 'node:events';import {existsSync,readFileSync,readdirSync,rmSync} from 'node:fs';import {join} from 'node:path';import {inflateSync} from 'node:zlib';import {execFileSync} from 'node:child_process';import {setTimeout as delay} from 'node:timers/promises'
import {start} from './ui.mjs'
const exe=process.argv[2]||'target/debug/searchit.exe',task='Test build '+process.pid
let failed=false,hits=[]
const ok=(n,v,extra='')=>{if(!v){failed=true;console.error('FAIL',n,extra)}}
const server=createServer((q,r)=>{hits.push(q.url);r.setHeader('content-type','text/html;charset=utf-8')
 r.end(`<title>${q.url}</title><style>body{margin:0}div{height:2000px;background:rgb(255,0,0)}div+div{background:rgb(0,0,255)}form{position:fixed;top:40px;left:40px;background:#fff}</style><div></div><div></div><form onsubmit="return false"><input aria-label=Dish><input type=password aria-label=Password><button onclick="fetch('/more?'+document.querySelector('input').value+'-'+document.querySelector('[type=password]').value)">More</button><h1>Menu Größe</h1><p>${'Long text. '.repeat(1500)}</p></form>`.replace('<p>','<p style="height:1px;overflow:hidden">'))}).listen(0,'127.0.0.1')
await once(server,'listening');const u=`http://127.0.0.1:${server.address().port}`
const a=await start(exe,'builderTest',{args:['--no-ubo']}),j=a.shell.js
const pictures=execFileSync('pwsh',['-NoProfile','-c',"[Environment]::GetFolderPath('MyPictures')"]).toString().trim(),dir=join(pictures,'SearchIt',task)
const until=async(n,x)=>{for(let i=0;i<150;i++){if(await j(x))return true;await delay(100)}ok(n,false,await j(`$('toast').textContent+' | '+$('agent').textContent`));return false}
const button=(text,where='panel')=>j(`(()=>{const b=[...${where}.querySelectorAll('button')].find(b=>b.textContent===${JSON.stringify(text)});b?.click();return !!b})()`)
// Fills a field or list in a step of the editor, as a person would.
const set=(step,label,value)=>j(`(()=>{const e=[...panel.querySelectorAll('.step')[${step}].querySelectorAll('input,select')].find(e=>e.getAttribute('aria-label')===${JSON.stringify(label)});e.value=${JSON.stringify(value)};e.dispatchEvent(new Event(e.localName==='select'?'change':'input'));return true})()`)
const add=async(kind,values={})=>{await button('Add step');const n=await j('draft.steps.length')-1;await set(n,'Step '+(n+1),kind);for(const [k,v] of Object.entries(values))await set(n,k,v)}
// Width, height and the colour of one pixel of an 8-bit PNG.
const png=(file,x,y)=>{
 const b=readFileSync(file),w=b.readUInt32BE(16),h=b.readUInt32BE(20),n=b[25]===6?4:3,data=[];for(let p=8;p<b.length;p+=12+b.readUInt32BE(p))if(b.toString('latin1',p+4,p+8)==='IDAT')data.push(b.subarray(p+8,p+8+b.readUInt32BE(p)))
 const raw=inflateSync(Buffer.concat(data)),row=w*n+1;let up=Buffer.alloc(row),now
 for(let l=0;l<=y;l++){now=Buffer.from(raw.subarray(l*row,l*row+row));for(let i=1;i<row;i++){const A=i>n?now[i-n]:0,B=up[i],C=i>n?up[i-n]:0,p=A+B-C,d=[A,B,C].map(v=>Math.abs(p-v));now[i]+=[0,A,B,A+B>>1,d[0]<=d[1]&&d[0]<=d[2]?A:d[1]<=d[2]?B:C][now[0]]}up=now}
 return {w,h,at:[...now.subarray(1+x*n,4+x*n)].join()}
}
const guard=setTimeout(()=>{console.error('FAIL timeout');process.exit(1)},85000)
try{
 await j(`open('${u}/mine');state.agentSites=['127.0.0.1'];sendAgents();showTasks()`);await until('own page',`active().title==='/mine'`)
 await button('Build a task');ok('starts with the page',await j(`draft.steps[0].url.endsWith('/mine')`))
 await set(0,'https://',u+'/shop?day={{Day}}')
 await add('click',{'Text on the button or link':'Accept cookies'});await j(`panel.querySelectorAll('.step')[1].querySelector('[type=checkbox]').click()`)
 await add('fill',{'Name of the field':'Dish','Text or option':'{{Dish}}'})
 await add('click',{'Text on the button or link':'more'});await add('repeat',{'steps above,':1,'more times':2})
 await add('scroll',{Scroll:'bottom'});await add('screenshot');await add('screenshot',{'Take a screenshot':'true'});await add('collect')
 await add('handover',{'What to do, such as Sign in':'Type the password'});await add('pause',{seconds:1});await add('click',{'Text on the button or link':'More'})
 // Nothing is lost on the way
 await button('Save');ok('asks for a name',await j(`$('toast').textContent.includes('name')&&!!draft`));await j(`hide();showTasks()`);await until('draft offered',`panel.textContent.includes('Unsaved changes')`);await button('Continue')
 await j(`(()=>{const e=panel.querySelector('.body>input');e.value='${task}';e.oninput()})()`)
 await add('press',{'Enter, Tab, Control+a':'Nonsense'});await button('Save');await until('wrong step named',`$('toast').textContent.startsWith('Step 13 needs a key')`);ok('editor stays',await j(`panel.dataset.view==='editor'`))
 await j(`panel.querySelectorAll('.step')[12].querySelector('[aria-label^=Remove]').click()`);await button('Save');await until('saved',`!draft&&panel.dataset.view==='tasks'&&panel.textContent.includes('${task}')`)
 // Run
 hits=[];await j(`runTask('${task}')`);ok('asks for the blanks',await j(`[...panel.querySelectorAll('input')].map(e=>e.placeholder).join()`)==='Day,Dish')
 await j(`(()=>{const [d,e]=panel.querySelectorAll('input');d.value='1&2';d.oninput();e.value='Soup';e.oninput()})()`);await button('Run')
 await until('hands over',`$('agent').textContent.includes('Type the password. Press Continue')`)
 ok('blank in the address',hits.includes('/shop?day=1%262'),hits.join());ok('repeats',hits.filter(h=>h==='/more?Soup-').length===3,hits.join())
 const page=await a.connect('native-default',t=>t.url.includes('/shop'));await page.js(`document.querySelector('[type=password]').value='secret'`)
 await delay(700);ok('waits for the user',!hits.includes('/more?Soup-secret'));await button('Continue',`$('agent')`)
 await until('finished',`$('toast').textContent.includes('finished. Saved 3 files')`);ok('goes on after the user',hits.includes('/more?Soup-secret'),hits.join())
 const files=existsSync(dir)?readdirSync(dir).sort():[];ok('files',files.length===3,files.join())
 const seen=png(join(dir,files.find(f=>f.endsWith(' 1.png'))),5,5),whole=png(join(dir,files.find(f=>f.endsWith(' 2.png'))),5,5),text=readFileSync(join(dir,files.find(f=>f.endsWith('.txt'))),'utf8')
 ok('picture of what is visible',seen.at==='0,0,255'&&seen.h<2000,JSON.stringify(seen));ok('picture of the whole page',whole.at==='255,0,0'&&whole.h>=4000,JSON.stringify(whole))
 ok('all of the text',text.includes('# Menu Größe')&&text.split('Long text.').length===1501,JSON.stringify([text.length,text.split('Long text.').length,text.slice(0,30),text.slice(-20),text.slice(7990,8010)]))
 // Behind another tab, and stopped while it waits
 await j(`send('agent-edit',{old:'${task}',name:'${task}',steps:[{action:'open',url:'${u}/back'},{action:'pause',seconds:2},{action:'screenshot'},{action:'pause',seconds:600}]})`);await until('changed',`tasks.find(t=>t.name==='${task}')?.steps.length===4`)
 await j(`hide();runTask('${task}')`);await until('waiting',`$('agent').textContent.includes('step 2 of 4')`);await j(`select(state.tabs.find(t=>!t.agent).id)`)
 await until('takes a picture in the background',`state.tabs.find(t=>t.agent)?.note?.includes('step 4')`);ok('picture saved',readdirSync(dir).filter(f=>f.endsWith('.png')).length===3)
 await j(`send('agent-stop')`);await until('stops at once',`$('toast').textContent.includes('stopped')&&!state.tabs.some(t=>t.agent)`)
 // A picture while recording
 await j(`record()`);await delay(400);await button('Add screenshot',`$('agent')`);await until('counted',`recording.steps===2`);await j(`send('record-save',{name:'${task}'})`);await until('recorded',`tasks.find(t=>t.name==='${task}')?.steps.at(-1).action==='screenshot'`)
}catch(e){failed=true;console.error(e)}finally{clearTimeout(guard);await j(`send('agent-forget',{name:'${task}'})`);await delay(300);await a.stop();server.close();server.closeAllConnections();rmSync(dir,{recursive:true,force:true})}
console.log(failed?'Builder test failed':'Builder test passed');process.exit(failed?1:0)
