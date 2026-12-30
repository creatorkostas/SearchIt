// Capture only the test browser window. Coordinates are relative to its Servo child.
import {execFile} from 'node:child_process'
import {promisify} from 'node:util'

export async function inspectWindow(owner,script){
 const {stdout}=await promisify(execFile)('powershell',['-NoProfile','-Command',`$ErrorActionPreference='Stop'
$owner=${owner}
Add-Type -AssemblyName System.Drawing
Add-Type 'using System;using System.Runtime.InteropServices;public class Motion {
public delegate bool F(IntPtr h,IntPtr l);
[DllImport("user32.dll")]public static extern bool EnumChildWindows(IntPtr h,F f,IntPtr l);
[DllImport("user32.dll")]public static extern uint GetWindowThreadProcessId(IntPtr h,out uint p);
[DllImport("user32.dll")]public static extern bool PostMessage(IntPtr h,uint m,IntPtr w,IntPtr l);
[DllImport("user32.dll")]public static extern bool PrintWindow(IntPtr hwnd,IntPtr dc,uint flags);
[DllImport("user32.dll")]public static extern bool GetWindowRect(IntPtr h,out Rect r);
public struct Rect{public int L,T,R,B;}
public static IntPtr Find(IntPtr top,uint want){IntPtr target=IntPtr.Zero;EnumChildWindows(top,(h,l)=>{
 uint id;GetWindowThreadProcessId(h,out id);if(id!=want)return true;target=h;return false;},IntPtr.Zero);return target;}
public static void Click(IntPtr h,int x,int y){var pt=(IntPtr)(y<<16|x);
PostMessage(h,512,IntPtr.Zero,pt);PostMessage(h,513,(IntPtr)1,pt);PostMessage(h,514,IntPtr.Zero,pt);}
}'
$renderer=Get-CimInstance Win32_Process -Filter "Name='searchit.exe' AND CommandLine LIKE '%--servo-renderer %' and ParentProcessId=$owner"
$top=(Get-Process -Id $owner).MainWindowHandle
$h=[Motion]::Find($top,$renderer.ProcessId)
$a=New-Object Motion+Rect
$b=New-Object Motion+Rect
if(!$h -or ![Motion]::GetWindowRect($h,[ref]$a) -or ![Motion]::GetWindowRect($top,[ref]$b)){throw 'no window'}
$bmp=[System.Drawing.Bitmap]::new($b.R-$b.L,$b.B-$b.T)
$g=[System.Drawing.Graphics]::FromImage($bmp)
$w=$a.R-$a.L;$height=$a.B-$a.T
try{
${script}
}finally{$g.Dispose();$bmp.Dispose()}`])
 return JSON.parse(stdout)
}
