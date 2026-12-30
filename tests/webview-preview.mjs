import {start} from './ui.mjs'
import {createServer} from 'node:http'
import {setTimeout as delay} from 'node:timers/promises'
import {execFile} from 'node:child_process'
import {promisify} from 'node:util'
import assert from 'node:assert/strict'

const server=createServer((req,res)=>{
 res.setHeader('content-type','text/html')
 res.end('<title>Preview probe</title><style>body{background:#204080}</style>')
}).listen(0)
const app=await start(process.argv[2]||'target/debug/searchit.exe','preview-probe-'+process.pid,{args:['--no-ubo']})
try{
 const j=app.shell.js
 await j(`state.layout='compact';state.previews=false;open('http://127.0.0.1:${server.address().port}/')`)
 for(let n=0;n<100&&!await j("active().title==='Preview probe'&&!active().loading");n++)await delay(60)
 assert.equal(await j("active().title"),'Preview probe')
 // Page scripts still report full size while CDP scales the compositor.
 // Sample the native window itself, including the area outside a 320px preview.
 const sample=promisify(execFile)('powershell',['-NoProfile','-Command',`
 $ErrorActionPreference='Stop'
 Add-Type -AssemblyName System.Drawing
 Add-Type 'using System;using System.Runtime.InteropServices;
 public class PreviewProbe {
 [DllImport("user32.dll")]public static extern bool PrintWindow(IntPtr h,IntPtr dc,uint flags);
 [DllImport("user32.dll")]public static extern bool GetWindowRect(IntPtr h,out Rect r);
 public struct Rect{public int L,T,R,B;}
 }'
 $h=(Get-Process -Id ${app.child.pid}).MainWindowHandle
 $r=New-Object PreviewProbe+Rect
 [void][PreviewProbe]::GetWindowRect($h,[ref]$r)
 $bmp=[Drawing.Bitmap]::new($r.R-$r.L,$r.B-$r.T)
 $g=[Drawing.Graphics]::FromImage($bmp)
 $clock=[Diagnostics.Stopwatch]::StartNew()
 try{
 while($clock.ElapsedMilliseconds -lt 4100){
  $dc=$g.GetHdc()
  try{[void][PreviewProbe]::PrintWindow($h,$dc,2)}finally{$g.ReleaseHdc($dc)}
  $a=$bmp.GetPixel(70,100).Name
  $b=$bmp.GetPixel($bmp.Width-90,$bmp.Height-90).Name
  "$($clock.ElapsedMilliseconds) $a $b"
  Start-Sleep -Milliseconds 10
 }
 }finally{$g.Dispose();$bmp.Dispose()}`])
 await delay(1100)
 let completed=0
 for(let n=0;n<4;n++){
  await j('state.previews=true;forgetThumbnail(active());active().previewToken=++previewToken;send("thumbnail",{id:active().id,token:previewToken,width:active().viewWidth,height:active().viewHeight})')
  await delay(630)
  if(await j('previewCache.has(active().id)'))completed++
 }
 const {stdout}=await sample
 const rows=stdout.trim().split(/\r?\n/).map(line=>line.split(' '))
 assert.equal(completed,4)
 assert.ok(rows.length>10,'No usable window samples')
 const bad=rows.filter(([,a,b])=>a!==b||a!=='ff204080')
 assert.equal(bad.length,0,'Unexpected window colours at ms: '+JSON.stringify(bad.slice(0,5)))
 const size=await j(`(async()=>{const img=new Image();img.src=previewCache.get(active().id).data;await img.decode();return [img.naturalWidth,img.naturalHeight]})()`)
 assert.ok(size[0]>0&&size[0]<=320&&size[1]>0&&size[1]<=400)
 console.log('WebView2 kept its full surface through four previews across',rows.length,'frames')
}finally{await app.stop();server.close()}
