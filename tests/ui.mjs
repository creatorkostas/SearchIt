// Starts the desktop window and connects to its interface through DevTools.
import {spawn} from 'node:child_process';import {readFileSync,rmSync} from 'node:fs';import {join} from 'node:path';import {DatabaseSync} from 'node:sqlite';import {once} from 'node:events';import {setTimeout as delay} from 'node:timers/promises'
export const profileRoot=profile=>join(process.env.LOCALAPPDATA,'SearchIt','Desktop-'+profile)
// The session as SearchIt would load it.
export function savedSession(profile){
 const db=new DatabaseSync(join(profileRoot(profile),'session.db'),{readOnly:true,timeout:1000})
 try{
  db.exec('BEGIN')
  const out={};for(const r of db.prepare('SELECT name,data FROM field').all())out[r.name]=JSON.parse(r.data)
  for(const r of db.prepare('SELECT name,data FROM list ORDER BY name,pos').all())(out[r.name]??=[]).push(JSON.parse(r.data))
  const icons=db.prepare('SELECT host,data FROM icon ORDER BY age').all()
  if(icons.length)out.icons=Object.fromEntries(icons.map(r=>[r.host,JSON.parse(r.data)]))
  return out
 }finally{db.close()}
}
export async function attach(profile){
 const root=profileRoot(profile)
 const connect=async(dir,pick)=>{
  for(let i=0;i<150;i++){await delay(100);
   try{
    const port=readFileSync(join(root,dir,'EBWebView/DevToolsActivePort'),'utf8').split('\n')[0];
    const t=(await(await fetch('http://127.0.0.1:'+port+'/json')).json()).filter(t=>t.type==='page').find(pick);
    if(t){
     const w=new WebSocket(t.webSocketDebuggerUrl);await once(w,'open');
     let id=0;const m=new Map();w.onmessage=e=>{const d=JSON.parse(e.data);m.get(d.id)?.(d.result);m.delete(d.id)};
     const cdp=(method,params={})=>new Promise(r=>{m.set(++id,r);w.send(JSON.stringify({id,method,params}))});
     return {cdp,js:async x=>{const r=await cdp('Runtime.evaluate',{expression:x,awaitPromise:true,returnByValue:true});if(r?.exceptionDetails)console.log('JS',r.exceptionDetails.exception?.description);return r?.result?.value}}
    }
   }catch{}
  }
  throw Error('no '+dir)}
 const shell=await connect('shell',()=>true)
 for(let i=0;i<100&&!await shell.js("typeof active==='function'&&!!active()");i++)await delay(100);await delay(300)
 return {shell,connect}
}
export async function start(exe,profile,{keep=false,args=[],env={},flags='',welcome=false}={}){
 if(!keep)rmSync(profileRoot(profile),{recursive:true,force:true})
 const child=spawn(exe,[...args,'--profile',profile],{stdio:'ignore',env:{...process.env,...env,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--remote-debugging-port=0 '+flags}})
 const ui=await attach(profile)
 // The first start greets the user, which most tests do not want.
 if(!welcome&&!keep)await ui.shell.js(`if(!panel.hidden&&panel.dataset.view==='welcome')hide()`)
 return {child,...ui,stop:async()=>{const e=once(child,'exit');child.kill();await e}}
}
