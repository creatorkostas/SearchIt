// Check presented pixels and hit testing together. The test only captures
// its own window and posts clicks directly to its Servo child.
import {start} from './ui.mjs'
import {createServer} from 'node:http'
import {once} from 'node:events'
import {inspectWindow} from './servo-window.mjs'
import {setTimeout as delay} from 'node:timers/promises'
import assert from 'node:assert/strict'
const hits=[]
let ready=false
const server=createServer((q,r)=>{
 if(q.url==='/ready'){ready=true;return r.end()}
 if(q.url.startsWith('/hit/')){hits.push(q.url);return r.end()}
 r.setHeader('content-type','text/html')
 r.end(`<!doctype html><title>Motion</title>
 <style>
 body{background:black;margin:0}div{position:absolute;height:25vh;width:25vw;left:12.5vw;top:37.5vh;background:red;animation:slide 2s linear infinite}
 @keyframes slide{0%,30%,100%{opacity:1;transform:translateX(0)}50%,80%{opacity:.5;transform:translateX(200%)}}
 </style><div></div><script>
 const tile=document.querySelector('div')
 document.onclick=e=>fetch('/hit/'+e.target.tagName)
 fetch('/ready')
 </script>`)
}).listen(0,'127.0.0.1')
await once(server,'listening')
const {child,shell,stop}=await start(process.argv[2]||'target/debug/searchit.exe','motion-'+process.pid,{args:['--no-ubo']})
try{
 await shell.js("chooseEngine('servo');fresh('http://127.0.0.1:"+server.address().port+"/')")
 for(let i=0;i<140&&!ready;i++)await delay(100)
 assert(ready,'animation fixture did not load')
 assert(await shell.js('!!active().servo && !active().crashed'),'Servo unavailable')
 const readings=await inspectWindow(child.pid,`$y=($a.B-$a.T)/2;$lastRight=$false;$samples=@()
for($i=0;$i -lt 40;$i++){
$dc=$g.GetHdc()
try{[void][Motion]::PrintWindow($top,$dc,2)}finally{$g.ReleaseHdc($dc)}
$l=$bmp.GetPixel($a.L-$b.L+$w*.25,$a.T-$b.T+$y).R
$r=$bmp.GetPixel($a.L-$b.L+$w*.75,$a.T-$b.T+$y).R
$middle=$bmp.GetPixel($a.L-$b.L+$w*.50,$a.T-$b.T+$y).R
$samples+=,@($l,$r,$middle)
$right=$r -ge 120 -and $r -le 135 -and $l -lt 10
if($right -and !$lastRight){[Motion]::Click($h,($w*.75),$y)}
$lastRight=$right
Start-Sleep -Milliseconds 85
}
ConvertTo-Json -InputObject $samples -Compress`)
 assert(readings.some(([l,r])=>l>230&&r<12),'opaque on left')
 assert(readings.some(([l,r])=>l<12&&r>106&&r<156),'half opacity on right')
 assert(readings.some(([,,middle])=>middle>140&&middle<240),'intermediate frame')
 await delay(500)
 assert(hits.includes('/hit/DIV'),'click missed the moving element')
 console.log('Servo animation opacity, transform and hit testing passed')
}finally{await stop();server.close()}
