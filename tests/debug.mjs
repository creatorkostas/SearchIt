// Check site-only logging, disabling the log and clearing history.
import http from 'node:http';import assert from 'node:assert/strict';import {setTimeout as delay} from 'node:timers/promises';import {existsSync,readFileSync,rmSync,statSync} from 'node:fs';import {join,resolve} from 'node:path'
import {spawn} from 'node:child_process';import {once} from 'node:events'
import {attach,start,profileRoot} from './ui.mjs'
const exe=resolve(process.argv[2]),profile='debug-test',file=join(profileRoot(profile),'debug.log')
const server=http.createServer((q,r)=>{
 r.setHeader('content-type','text/html;charset=utf-8')
 r.end('<!doctype html><title>secret title</title><h1>Local page</h1>')
}).listen(0)
const site='127.0.0.1:'+server.address().port,url=`http://${site}/private?token=1`
const read=()=>existsSync(file)?readFileSync(file,'utf8').trim().split('\n').map(l=>JSON.parse(l)):[]
const until=async(what,test,tries=150)=>{for(let i=0;i<tries;i++){if(await test())return;await delay(100)}throw Error('Timed out: '+what+'\n'+JSON.stringify(read(),null,1))}
const {shell,stop}=await start(exe,profile)
const open=()=>shell.js(`fresh(${JSON.stringify(url)})`)
try{
 await open();await until('a page in WebView2',()=>read().some(e=>e.loaded===site&&e.engine==='webview'&&e.ms>0))
 assert(!/token|private|secret/.test(readFileSync(file,'utf8')),'only the names of sites')
 // Off means that nothing more is written, not even by pages that are open.
 await shell.js(`state.debug=false;sendPrefs();0`);await delay(1000);const size=statSync(file).size
 await open();await delay(2000);assert.equal(statSync(file).size,size)
 await shell.js(`state.debug=true;sendPrefs();0`);await open();await until('entries again',()=>statSync(file).size>size)
 await shell.js(`clearData(0,{history:true,cache:false,cookies:false});for(const t of [...state.tabs])closeTab(t.id);0`)
 await until('the log to go with the history',()=>!read().some(e=>e.loaded))
}finally{await stop();server.close()}
// Private windows keep nothing. Their folder is named Private-, not Desktop-.
const hidden='/../Private-'+profile,window=spawn(exe,['--private','--profile',profile],{stdio:'ignore',env:{...process.env,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--remote-debugging-port=0'}})
try{const ui=await attach(hidden);await ui.shell.js(`fresh(${JSON.stringify('data:text/html,<h1>A private page</h1>')})`);await delay(2000);assert(!existsSync(join(profileRoot(hidden),'debug.log')))}finally{const end=once(window,'exit');window.kill();await end}
await delay(1000);for(const p of [profile,hidden])rmSync(profileRoot(p),{recursive:true,force:true,maxRetries:5,retryDelay:500})
console.log('ok: debug')
process.exit()
