# Sample only the browser launched by servo-playback.mjs and its descendants.
param([int]$OwnerId, [ValidateRange(25,100)][int]$Samples=25)
$ErrorActionPreference = 'Stop'
$browser = Get-Process -Id $OwnerId
$since = $browser.StartTime
Add-Type @'
using System;
using System.Runtime.InteropServices;
public class PlaybackWindow {
    delegate bool Visit(IntPtr h, IntPtr param);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr h, Visit visit, IntPtr param);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] static extern bool IsIconic(IntPtr h);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr h, out Rect r);
    [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr h, ref Point p);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
    struct Rect { public int left, top, right, bottom; }
    struct Point { public int x, y; }
    public static bool Check(IntPtr top, uint renderer, int wheel) {
        if (IsIconic(top) || !IsWindowVisible(top)) return false;
        bool ok = false;
        EnumChildWindows(top, (h, unused) => {
            uint id; GetWindowThreadProcessId(h, out id);
            Rect r;
            if (id != renderer || !IsWindowVisible(h) || !GetClientRect(h, out r)
                || r.right <= 0 || r.bottom <= 0) return true;
            ok = true;
            if (wheel != 0) {
                var p = new Point { x = r.right * 4 / 5, y = r.bottom * 2 / 3 };
                ok = PostMessage(h, 512, IntPtr.Zero, (IntPtr)(p.y << 16 | p.x))
                    && ClientToScreen(h, ref p)
                    && PostMessage(h, 522, (IntPtr)(wheel << 16), (IntPtr)(p.y << 16 | (p.x & 65535)));
            }
            return false;
        }, IntPtr.Zero);
        return ok;
    }
}
'@
function Read-BrowserTree {
    $all = Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId,CreationDate,Name,CommandLine |
        Where-Object CreationDate -ge $since.AddMilliseconds(-20)
    $ids = @($OwnerId)
    do {
        $next = @($all | Where-Object { $_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids } | ForEach-Object ProcessId)
        $ids += $next
    } while ($next.Count)
    return $all | Where-Object ProcessId -In $ids
}
$scrollStart = [math]::Floor(($Samples - 8) / 2)
for ($i=0; $i -lt $Samples; $i++) {
    $browser.Refresh()
    if ($browser.HasExited) { throw 'Browser closed during sampling' }
    $tree = @(Read-BrowserTree)
    $servo = @($tree | Where-Object { $_.ParentProcessId -eq $OwnerId -and $_.Name -eq 'searchit.exe' -and $_.CommandLine -like '*--servo-renderer *' })
    if ($servo.Count -ne 1) { throw 'Expected one Servo renderer' }
    $wheel = if ($i -ge $scrollStart -and $i -lt $scrollStart + 8) {
        if (($i - $scrollStart) % 2) { 120 } else { -120 }
    } else { 0 }
    if (![PlaybackWindow]::Check($browser.MainWindowHandle,$servo[0].ProcessId,$wheel)) {
        throw 'Test window hidden or input failed'
    }
    # Process discovery and performance counters are separate snapshots.
    # Retry a missing counter without repeating the input or counting a partial tree.
    for ($attempt=0; $attempt -lt 4; $attempt++) {
        $ids = @($tree.ProcessId)
        $raw = @(Get-CimInstance Win32_PerfRawData_PerfProc_Process | Where-Object IDProcess -In $ids)
        if ($OwnerId -in $ids -and $servo[0].ProcessId -in $ids -and
            $raw.Count -eq $ids.Count -and !(Compare-Object $ids $raw.IDProcess)) { break }
        Start-Sleep -Milliseconds 150
        $tree = @(Read-BrowserTree)
    }
    if ($attempt -eq 4) { throw 'Incomplete process tree sample' }
    $renderer = $raw | Where-Object IDProcess -eq $servo[0].ProcessId
    $desktop = $raw | Where-Object IDProcess -eq $OwnerId
    [pscustomobject]@{
        t=[DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
        wheel=$wheel
        renderer=$servo[0].ProcessId
        pids=($ids | Sort-Object) -join ','
        privateBytes=($raw | Measure-Object PrivateBytes -Sum).Sum
        residentBytes=($raw | Measure-Object WorkingSetPrivate -Sum).Sum
        rendererResidentBytes=$renderer.WorkingSetPrivate
        desktopResidentBytes=$desktop.WorkingSetPrivate
        cpuSeconds=($raw | Measure-Object PercentProcessorTime -Sum).Sum / 1e7
    } | ConvertTo-Json -Compress
    Start-Sleep -Milliseconds 1500
}
