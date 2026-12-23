// Ten everyday jobs on pages that behave like real sites, done through the agent interface.
// Reports calls and tokens (about four characters each, both directions). Loopback only.
// To compare an older build, pass the executable and a module whose default export replaces the steps.
import {spawn} from 'node:child_process';import {createServer} from 'node:http';import {createInterface} from 'node:readline';import {once} from 'node:events';import {pathToFileURL} from 'node:url'
let port
const page=(title,body,script='')=>`<!doctype html><meta charset=utf8><title>${title}</title><style>body{font:16px sans-serif}</style>${body}<script>const $=q=>document.querySelector(q);${script}</script>`
const pages={
 search:()=>page('Shop','<main><input aria-label="Search products"><p id=o></p></main>',`$('input').onkeydown=e=>{if(e.key==='Enter'&&e.isTrusted)location='/found?'+encodeURIComponent(e.target.value)}`),
 found:q=>page('Results',`<main><h1>Results</h1><p>Found for ${decodeURIComponent(q)}: lamp 42 euro</p><a href="/lamp">Lamp</a></main>`),
 login:()=>page('Sign in','<main><input aria-label=Email><input type=password aria-label=Password><button>Sign in</button><p></p></main>',`$('button').onclick=async()=>{await fetch('/slow');$('p').textContent=$('input').value==='ann'&&$('[type=password]').value==='pw'?'Welcome Ann':'Wrong'}`),
 country:()=>page('Address','<main><select aria-label=Country><option value="">Choose<option value=gr>Greece<option value=de>Germany</select><p></p></main>',`$('select').onchange=e=>$('p').textContent='Shipping to '+e.target.value`),
 menu:()=>page('Files','<main><div role=button tabindex=0>Actions</div><div id=m hidden><div role=menuitem>Rename</div><div role=menuitem>Archive</div></div><p></p></main>',`$('[role=button]').onpointerdown=e=>{if(e.isTrusted)$('#m').hidden=false};for(const m of document.querySelectorAll('[role=menuitem]'))m.onpointerup=e=>{if(e.isTrusted)$('p').textContent=m.textContent+'d the file'}`),
 crowded:()=>page('Store','<nav>'+Array.from({length:150},(_,i)=>`<a href="/c${i}">Department number ${i}</a> `).join('')+'</nav><main><button>Go to checkout</button><p></p></main>',`$('button').onclick=()=>$('p').textContent='Checkout opened'`),
 pay:()=>page('Pay',`<main><div style="height:1500px">Your order</div><iframe style="width:400px;height:200px;border:7px solid;padding:9px" src="http://localhost:${port}/card"></iframe></main>`),
 card:()=>page('Card','<input aria-label="Card number"><button>Pay now</button><p></p>',`$('button').onclick=e=>{if(e.isTrusted&&$('input').value.startsWith('4242'))$('p').textContent='Payment accepted'}`),
 consent:()=>page('News','<main><button>Read more</button><p></p></main><div id=h style="position:fixed;inset:0;background:#eee"></div>',`$('main button').onclick=()=>$('p').textContent='Full story';const r=$('#h').attachShadow({mode:'open'});r.innerHTML='<h2>We value your privacy</h2><button>Reject all</button>';r.querySelector('button').onclick=()=>$('#h').remove()`),
 feed:()=>page('Feed','<main></main>',`let n=0;const more=()=>{for(let i=0;i<10;i++){const p=document.createElement('p');p.style.height='120px';p.textContent='Story '+ ++n;$('main').append(p)}};more();addEventListener('scroll',()=>{if(n<20&&scrollY+innerHeight>document.body.scrollHeight-50)setTimeout(more,100)})`),
 hover:()=>page('Menu','<style>ul{display:none}nav:hover ul{display:block}</style><main><nav><button>Products</button><ul><li><a href="#lamps">Lamps</a></ul></nav><p></p></main>',`onhashchange=()=>$('p').textContent='Showing '+location.hash`),
 remove:()=>page('Account','<main><button>Delete draft</button><p>Draft kept</p></main>',`$('button').onclick=()=>$('p').textContent=confirm('Delete this draft?')?'Draft deleted':'Draft kept'`),
}
// A ref given as text stands for the number that the newest listing shows for it.
let tasks=[
 ['search',[['fill',{name:'Search products',text:'lamp'}],['press',{text:'Enter'}],['read']],/lamp 42 euro/],
 ['login',[['fill',{name:'Email',text:'ann'}],['fill',{name:'Password',text:'pw'}],['click',{name:'Sign in'}]],/Welcome Ann/],
 ['country',[['fill',{name:'Country',text:'Germany'}]],/Shipping to de/],
 ['menu',[['click',{name:'Actions'}],['click',{name:'Archive'}]],/Archived the file/],
 ['crowded',[['snapshot',{text:'checkout'}],['click',{ref:'Go to checkout'}]],/Checkout opened/],
 ['pay',[['fill',{name:'Card number',text:'4242424242424242'}],['click',{name:'Pay now'}]],/Payment accepted/],
 ['consent',[['click',{name:'Read more'},/Covered by .*Close it first/],['click',{name:'Reject all'}],['click',{name:'Read more'}]],/Full story/],
 ['feed',[['scroll',{text:'bottom'}]],/Story 11/],
 ['hover',[['hover',{name:'Products'}],['click',{name:'Lamps'}]],/Showing #lamps/],
 ['remove',[['click',{name:'Delete draft'}],['click',{name:'Delete draft',accept:true}]],/Draft deleted/],
]
if(process.argv[3])tasks=(await import(pathToFileURL(process.argv[3]))).default
const server=createServer((q,r)=>{
 const [path,query='']=q.url.slice(1).split('?')
 if(path==='slow')return void setTimeout(()=>r.end('ok'),500)
 r.setHeader('content-type','text/html');r.end(pages[path]?.(query)||page('Other','Other page'))
}).listen(0);await once(server,'listening');port=server.address().port
const child=spawn(process.argv[2]||'target/debug/searchit.exe',['--mcp'],{stdio:['pipe','pipe','inherit']})
const lines=createInterface({input:child.stdout})[Symbol.asyncIterator]()
const timer=setTimeout(()=>child.kill(),90000)
let id=0,calls=0,chars=0,done=0
async function browse(action,params={}){
 const args=JSON.stringify({action,...params})
 child.stdin.write(JSON.stringify({jsonrpc:'2.0',id:++id,method:'tools/call',params:{name:'browse',arguments:JSON.parse(args)}})+'\n')
 const {value}=await lines.next();if(!value)throw Error('SearchIt closed')
 const {isError,content:[{text}]}=JSON.parse(value).result
 calls++;chars+=args.length+text.length
 return [text,isError]
}
const total=[0,0]
try{
 for(const [name,steps,goal] of tasks){
  await browse('open',{url:`http://127.0.0.1:${port}/${name}`});calls=1;chars=0
  const start=Date.now();let seen='',out='',problem=''
  for(const [action,params={},fails] of steps){
   const p={...params}
   if(typeof p.ref==='string')p.ref=+(seen.match(new RegExp(`(?:^|\\n)\\+?(\\d+) [^\\n]*${p.ref}`))?.[1]??-1)
   const [text,error]=await browse(action,p)
   if(process.env.SHOW)console.log(`  ${action} ${JSON.stringify(p)} => ${text}`)
   out=text;seen=text+'\n'+seen
   if(fails?!error||!fails.test(text):error){problem=`${action}: ${text}`;break}
  }
  const good=!problem&&goal.test(out)
  done+=good;total[0]+=calls;total[1]+=chars/4
  console.log(`${good?'ok  ':'FAIL'} ${name.padEnd(9)} ${calls} calls ${String(Math.round(chars/4)).padStart(4)} tokens ${String(Date.now()-start).padStart(5)} ms ${good?'':(problem||out).replaceAll('\n',' / ').slice(0,200)}`)
 }
 console.log(`${done} of ${tasks.length} jobs done, ${total[0]} calls, about ${Math.round(total[1])} tokens`)
 if(done<tasks.length)process.exitCode=1
}finally{clearTimeout(timer);child.stdin.end();if(child.exitCode===null)await once(child,'exit');server.close();server.closeAllConnections()}
