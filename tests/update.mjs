// Updates a copy of the debug build from a local fake GitHub release, restarts it and checks the result.
import {createServer} from 'node:http';import {execFileSync} from 'node:child_process';import {once} from 'node:events'
import {cpSync,createReadStream,existsSync,mkdirSync,mkdtempSync,readFileSync,readdirSync,rmSync,writeFileSync} from 'node:fs'
import {tmpdir} from 'node:os';import {join} from 'node:path';import {setTimeout as delay} from 'node:timers/promises'
import {attach,profileRoot,start} from './ui.mjs'
const root=mkdtempSync(join(tmpdir(),'searchit update Ενημέρωση ')),dir=join(root,'app'),pack=join(root,'pack'),zip=join(root,'r.zip')
for(const d of [dir,pack]){
 mkdirSync(d);cpSync('target/debug/searchit.exe',join(d,'searchit.exe'))
 cpSync('target/debug/uBlock0.chromium',join(d,'uBlock0.chromium'),{recursive:true})
 writeFileSync(join(d,'README.md'),d===dir?'old':'new')
}
writeFileSync(join(dir,'mine.txt'),'keep')
execFileSync('pwsh',['-NoProfile','-c','Compress-Archive -Path (Join-Path $env:PACK *) -DestinationPath $env:ZIP'],{env:{...process.env,PACK:pack,ZIP:zip}})
let broken=true
const server=createServer((q,r)=>{
 if(q.url==='/latest')r.end(JSON.stringify({tag_name:'v99.0.0',assets:[{name:'SearchIt-Windows-x64.zip',browser_download_url:base+'/zip'}]}))
 else if(broken)r.end('not a zip')
 else createReadStream(zip).pipe(r)
}).listen(0);await once(server,'listening')
const base='http://127.0.0.1:'+server.address().port
const readme=()=>readFileSync(join(dir,'README.md'),'utf8')
const until=async(name,f)=>{for(let i=0;i<300;i++){if(await f())return;await delay(100)}throw Error('Timed out: '+name)}
const check=(name,v)=>{if(!v)throw Error(name)}
const a=await start(join(dir,'searchit.exe'),'updateTest',{env:{SEARCHIT_UPDATE_URL:base+'/latest'},args:['--ubo']})
let b
try{
 const j=a.shell.js
 await until('uBlock loaded',()=>existsSync(profileRoot('updateTest'))&&j('!!state.extension'))
 await until('automatic check',()=>j(`update.version==='99.0.0'&&$('toast').textContent.includes('99.0.0 is available')`))
 await j('settings()');await until('settings rows',()=>j(`!!about.version&&$('preferences').textContent.includes('Version 99.0.0 is available')`))
 await j('installUpdate()');await until('bad archive',()=>j('!!update.error'))
 check('A failed update changed files',readme()==='old')
 broken=false
 await j('checkUpdates()');await until('second check',()=>j('!!update.version'))
 await j('installUpdate()');await until('install',()=>j('!!update.ready||!!update.error'));check(await j('update.detail'),await j('!!update.ready'))
 check('Files not replaced',readme()==='new'&&existsSync(join(dir,'mine.txt'))&&existsSync(join(dir,'uBlock0.chromium/manifest.json')))
 await j(`state.bookmarks=[['kept','https://example.org/',0]];hide()`)
 const exit=once(a.child,'exit');await j('restart()');await exit
 await delay(1500);b=await attach('updateTest')
 check('Session lost',await b.shell.js(`state.bookmarks[0]?.[0]==='kept'`))
 await until('cleanup',async()=>!existsSync(join(dir,'update')))
 check('Unexpected files '+readdirSync(dir),readdirSync(dir).filter(n=>!n.startsWith('filters')).length===4)
 console.log('Update test passed')
}catch(e){console.error(e);process.exitCode=1}
finally{
 if(b)await b.shell.js(`send('exit')`);else a.child.kill()
 server.close();server.closeAllConnections();await delay(1500)
 rmSync(root,{recursive:true,force:true,maxRetries:10,retryDelay:300})
}
process.exit()
