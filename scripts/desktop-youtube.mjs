import {spawn} from 'node:child_process'
import {once} from 'node:events'
import {writeFileSync,readFileSync} from 'node:fs'
const rounds=Number(process.argv[2]||3)
const exe=process.argv[3]||'target/release/yt-desktop.exe'
const tuned=process.argv.includes('--tuned')
const file=tuned?'target/desktop-tuned.json':'target/desktop-youtube.json'
const results=process.argv.includes('--resume')?JSON.parse(readFileSync(file,'utf8')):[]
for(let round=0;round<rounds;round++){
 for(let i=0;i<4;i++){
  const mode=(i+round)%4,ubo=Boolean(mode&1),light=Boolean(mode&2)
  if(tuned&&!ubo)continue
  if(results.some(s=>s.round===round&&s.ubo===ubo&&s.light===light))continue
  const child=spawn(exe,['--desktop-youtube',ubo?'--ubo':'--no-ubo',...(light?['--light-pages']:[])],{stdio:['ignore','pipe','inherit']})
  let out=''
  child.stdout.on('data',s=>out+=s)
  const timer=setTimeout(()=>child.kill(),75000)
  const [code]=await once(child,'exit')
  clearTimeout(timer)
  const rows=out.trim().split(/\r?\n/).filter(Boolean).map(s=>JSON.parse(s))
  if(code!==0||rows.length!==2||rows.some(r=>r.ubo!==ubo||!r.search||!r.paint||r.title!=='YouTube'||(light&&r.dark))){
    console.error('Incomplete session',round,mode,code,rows)
    continue
  }
  for(const row of rows){
    const sample={round,light,...row}
    results.push(sample)
    console.log(JSON.stringify(sample))
  }
  writeFileSync(file,JSON.stringify(results,null,2))
 }
}
if(results.length!==(tuned?4:8)*rounds)process.exitCode=1


