// Times a returning user: the profile already has YouTube cookies, cache and compiled uBlock filters.
import {spawn} from 'node:child_process'
import {once} from 'node:events'
import {writeFileSync,rmSync} from 'node:fs'
import {join} from 'node:path'
import {setTimeout as delay} from 'node:timers/promises'
const rounds=Number(process.argv[2]||5)
const exe=process.argv[3]||'target/release/yt-desktop.exe'
const stamp=Date.now()
const profile=ubo=>`PerfReturn${stamp}${ubo?'On':'Off'}`
const args=ubo=>['--profile',profile(ubo),ubo?'--ubo':'--no-ubo']
async function visit(ubo){
 for(const end of ['','-wal','-shm'])rmSync(join(process.env.LOCALAPPDATA,'SearchIt','Desktop-'+profile(ubo),'session.db'+end),{force:true})
 const child=spawn(exe,['--desktop-youtube',...args(ubo)],{stdio:['ignore','pipe','inherit']})
 let out=''
 child.stdout.on('data',s=>out+=s)
 const timer=setTimeout(()=>child.kill(),75000)
 const [code]=await once(child,'exit')
 clearTimeout(timer)
 const rows=out.trim().split(/\r?\n/).filter(Boolean).map(s=>JSON.parse(s))
 if(code!==0||rows.length!==2||rows.some(r=>r.ubo!==ubo||!r.search||!r.paint||r.title!=='YouTube'))throw Error('Incomplete session '+code+out)
 return rows
}
for(const ubo of [false,true])await visit(ubo)
// uBlock saves its compiled filters after about 70 seconds.
const seeds=[false,true].map(ubo=>spawn(exe,args(ubo),{stdio:'ignore'}))
await delay(85000)
for(const s of seeds){const ended=once(s,'exit');spawn('taskkill',['/PID',String(s.pid)]);setTimeout(()=>s.kill(),5000).unref();await ended}
await delay(2000)
const results=[]
for(let round=0;round<rounds;round++)for(const ubo of round%2?[true,false]:[false,true])
 for(const r of await visit(ubo)){results.push({round,light:false,...r});console.log(JSON.stringify(results.at(-1)))}
writeFileSync('target/desktop-returning.json',JSON.stringify(results,null,2))
