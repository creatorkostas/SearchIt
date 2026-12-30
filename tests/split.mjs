// Split view with up to four pages, pins that show in every workspace, and going back without a reload.
import {createServer} from 'node:http';import {once} from 'node:events';import {setTimeout as delay} from 'node:timers/promises'
import {start} from './ui.mjs'
const exe=process.argv[2]||'target/debug/searchit.exe'
let failed=false
const ok=(n,v,extra='')=>{if(!v){failed=true;console.error('FAIL',n,extra)}}
const server=createServer((q,r)=>{r.setHeader('content-type','text/html');r.end(`<title>${q.url}</title><h1>${q.url}</h1>`)}).listen(0,'127.0.0.1')
await once(server,'listening');const u=`http://127.0.0.1:${server.address().port}`
let a=await start(exe,'splitTest',{args:['--no-ubo']}),j=a.shell.js
const until=async(n,x)=>{for(let i=0;i<80;i++){if(await j(x))return true;await delay(100)}ok(n,false,x+' '+await j('JSON.stringify([state.tabs,[...living],previousLayout])'));return false}
const same=async(n,x,want)=>{const got=await j(x);ok(n,got===want,`${got} instead of ${want}`)}
const load=async(path,how='fresh')=>{await j(`${how}('${u}${path}')`);await until('load '+path,`active().title==='${path}'&&!active().loading`)}
const names=`shown().map(t=>t.title).join()`,tab=t=>`state.tabs.find(t=>t.title==='${t}')`
// The sizes the pages really have, not the ones the interface asked for.
const sizes=async paths=>{await delay(300);const out=[];for(const p of paths){const c=await a.connect('native-default',t=>t.url===u+p);out.push(await c.js('[innerWidth,innerHeight].map(n=>Math.round(n/10)).join("x")'))}return out}
try{
 await load('/one','open');await (await a.connect('native-default',t=>t.url===u+'/one')).js('window.kept=true');await load('/two','open');await j(`nav('back')`);await until('back',`active().title==='/one'&&!active().loading`);ok('back keeps the page',await (await a.connect('native-default',t=>t.url===u+'/one')).js('window.kept===true'))
 await load('/a','open');for(const p of ['/b','/c','/d','/e'])await load(p)
 await j(`select(${tab('/a')}.id);$('split').onclick()`);await same('two pages',names,'/a,/e')
 await j(`$('split').onclick()`);ok('menu offers the others',await j(`['/b','/c','/d','Another page','Close split view'].every(s=>panel.textContent.includes(s))`));await j('hide()')
 await j(`addPane(${tab('/c')})`);let [x,y,z]=await sizes(['/a','/e','/c']);ok('three pages',y===z&&x.split('x')[0]===y.split('x')[0]&&Math.abs(x.split('x')[1]-2*y.split('x')[1])<3,[x,y,z].join())
 await j(`addPane(${tab('/d')})`);const four=await sizes(['/a','/e','/c','/d']);ok('four equal pages',new Set(four).size===1&&four[0]===y,four.join())
 ok('no fifth page',await j(`!canAdd(${tab('/b')})`));await j(`$('split').onclick()`)
 await same('full split offers layout controls only',`Array.from(panel.querySelectorAll('button'),b=>b.querySelector('span').textContent).join()`,'Swap with next pane,Balance panes,Close split view')
 await j('hide()')
 // Focus moves the toolbar and the outline to that page
 await j(`send('page',{id:${tab('/c')}.id})`);await until('focused page leads',`active().title==='/c'`);await same('split stays',names,'/a,/e,/c,/d')
 ok('outline follows',await j(`(()=>{
  const [panes,regions]=JSON.parse(previousLayout.geometry)
  const [x,y]=regions[panes.find(v=>v[0]===state.active)[1]]
  const ring=$('ring')
  return !ring.hidden&&ring.offsetLeft===Math.round(x-2)&&ring.offsetTop===Math.round(y-2)
 })()`))
 // Another tab shows alone, and the split waits
 await j(`${tab('/d')}.used=1`)
 await j(`select(${tab('/b')}.id)`);await same('other tab alone',names,'/b');ok('no outline',await j(`$('ring').hidden`))
 ok('a just-hidden pane gets the full idle timeout',await j(`!unused(${tab('/d')})&&unused(${tab('/d')},shown(),Date.now()+state.minutes*60000+1000)`))
 await j(`hibernate(${tab('/d')});select(${tab('/a')}.id)`);await same('split comes back',names,'/a,/e,/c,/d');await until('sleeping page wakes',`living.has(${tab('/d')}.id)&&!${tab('/d')}.sleep`)
 await j(`closeTab(state.active)`);await same('closing one keeps the rest',names,'/e,/c,/d')
 await j(`unsplit(${tab('/c')}.id);render()`);await same('remove one',names,'/e,/d')
 await j(`panes=[...base(),next+1];fresh('${u}/f')`);await until('new page joins',`${names}==='/e,/d,/f'`)
 await j(`${tab('/d')}.crashed=true;render()`);await same('crashed page steps aside',names,'/e,/f');await j(`${tab('/d')}.crashed=false;render()`)
 await j('split()');await same('closed',names,'/f')
 // Pins in every workspace
 await j(`pinEverywhere(${tab('/b')});${tab('/c')}.pin=true;space('Work')`);ok('new workspace opens its own tab',await j(`!active().url&&state.space==='Work'`))
 await same('only that pin follows',`local().filter(t=>t.pin).map(t=>t.title).join()`,'/b')
 await j(`select(${tab('/b')}.id)`);await same('workspace stays',`state.space`,'Work');await same('shown as a tile',`$('pins').children.length`,1)
 await load('/work');await j(`select(${tab('/b')}.id);space('Home')`);ok('switching opens the workspace itself',await j(`active()!==${tab('/b')}`));await j(`space('Work')`);await same('and back',`active().title`,'/work')
 // Deleting the workspace the pin came from must not close it
 await j(`space('Home');spaceMenu();[...panel.querySelectorAll('button')].find(b=>/^Delete/.test(b.textContent)).click()`);ok('pin survives its workspace',await j(`state.spaces.join()==='Work'&&!!${tab('/b')}&&local().includes(${tab('/b')})&&!${tab('/c')}`))
 await j(`space('Play');unpin(${tab('/b')});render()`);await same('unpinned here',`${tab('/b')}.space`,'Play')
 await j(`pinEverywhere(${tab('/b')});join(${tab('/b')},'Trip')`);ok('grouping unpins',await j(`!${tab('/b')}.all&&!${tab('/b')}.pin`))
 await j(`pinEverywhere(${tab('/b')});flush()`);await delay(500);await a.stop();await delay(1500)
 a=await start(exe,'splitTest',{keep:true,args:['--no-ubo']});j=a.shell.js;ok('kept after a restart',await j(`state.tabs.some(t=>t.all&&t.pin&&t.title==='/b')`))
}catch(e){failed=true;console.error(e)}finally{await a.stop();server.close();server.closeAllConnections()}
console.log(failed?'Split test failed':'Split test passed');process.exit(failed?1:0)
