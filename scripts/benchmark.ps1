param([switch]$SleepIdle,[switch]$YouTube,[switch]$NoTrim,[int]$SampleSeconds=5,[switch]$WithView,[switch]$WithUbo,[string]$Exe = "$PSScriptRoot\..\target\release\searchit.exe")
$ErrorActionPreference = 'Stop'
$start = [Diagnostics.ProcessStartInfo]::new((Resolve-Path $Exe).Path, '--mcp')
if ($WithUbo) { $start.Arguments += " --ubo" }
if ($NoTrim) { $start.Arguments += " --no-idle-trim" }
if ($SleepIdle) { $start.Arguments+=" --sleep-idle" }
if ($YouTube) { $WithView=$true }
if ($WithView) {
    if (!$YouTube) { $start.Arguments+=" --private" }
    $start.Arguments+=" --profile BenchPage$([guid]::NewGuid().ToString('N'))"
}
$start.CreateNoWindow = $true
$start.UseShellExecute = $false
$start.RedirectStandardInput = $true
$start.RedirectStandardOutput = $true
$watch = [Diagnostics.Stopwatch]::StartNew()
$proc = [Diagnostics.Process]::Start($start)
try {
    $proc.StandardInput.WriteLine('{"jsonrpc":"2.0","id":1,"method":"ping"}')
    $reply=$proc.StandardOutput.ReadLine()
    if (!$reply) {throw 'No MCP reply'}
    $startup=$watch.ElapsedMilliseconds
    if ($WithView) {
        $proc.StandardInput.WriteLine('{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"browse","arguments":{"action":"tabs"}}}')
        $viewReply=($proc.StandardOutput.ReadLine() | ConvertFrom-Json).result
        if (!$viewReply -or $viewReply.isError) {throw "Could not create WebView"}
    }
    $ready=$watch.ElapsedMilliseconds
    if ($YouTube) {
        Start-Sleep -Milliseconds 3500
        $proc.StandardInput.WriteLine('{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"browse","arguments":{"action":"open","url":"https://www.youtube.com/"}}}')
        $nav=($proc.StandardOutput.ReadLine() | ConvertFrom-Json).result
        if (!$nav -or $nav.isError) {throw "Navigation failed"}
        $done=$false
        for ($i=0; $i -lt 100; $i++) {
            Start-Sleep -Milliseconds 250
            $proc.StandardInput.WriteLine('{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"browse","arguments":{"action":"timing"}}}')
            $state=(($proc.StandardOutput.ReadLine() | ConvertFrom-Json).result.content[0].text | ConvertFrom-Json)
            if ($state.loadMs -gt 0 -and $state.host -eq "www.youtube.com" -and $state.status -eq 200 -and $state.uboEnabled -eq $WithUbo.IsPresent) { $done=$true; break }
        }
        if (!$done) { throw "Expected YouTube load or extension state not observed" }
    }
    Start-Sleep -Seconds 6
    $all=Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'"
    $ids=@($proc.Id)
    do {
        $more=@($all | Where-Object { $_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids } | Select-Object -ExpandProperty ProcessId)
        $ids+=$more
    } while ($more.Count)
    $before=Get-Process -Id $ids -ErrorAction SilentlyContinue
    $cpu=($before | Measure-Object CPU -Sum).Sum
    $watch.Restart()
    Start-Sleep -Seconds $SampleSeconds
    $latest=Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'"
    do {
        $more=@($latest | Where-Object { $_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids } | Select-Object -ExpandProperty ProcessId)
        $ids+=$more
    } while ($more.Count)
    $after=Get-Process -Id $ids -ErrorAction SilentlyContinue
    $delta=($after | Measure-Object CPU -Sum).Sum - $cpu
    $duration=$watch.Elapsed.TotalSeconds
    if ($WithView -and $after.Count -lt 2) {throw "Missing WebView2 processes"}
    $working=($after | Measure-Object WorkingSet64 -Sum).Sum
    $privateBytes=($after | Measure-Object PrivateMemorySize64 -Sum).Sum
    if ($WithView) {
        $watch.Restart()
        $proc.StandardInput.WriteLine('{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"browse","arguments":{"action":"timing"}}}')
        $timing=($proc.StandardOutput.ReadLine() | ConvertFrom-Json).result
        $resume=$watch.ElapsedMilliseconds
        if (!$timing -or $timing.isError -or ($timing.content[0].text | ConvertFrom-Json).ready -ne "complete") { throw "Renderer failed to respond after idle" }
    }
    [pscustomobject]@{
        SleepIdle=$SleepIdle.IsPresent
        Trim=!$NoTrim
        Ubo=$WithUbo.IsPresent
        YouTube=$YouTube.IsPresent
        IdleSeconds=6+$SampleSeconds
        ResumeMs=$resume
        ExeMB=[Math]::Round((Get-Item $Exe).Length/1MB,2)
        PingMilliseconds=$startup
        View=$WithView.IsPresent
        ReadyMilliseconds=$ready
        Processes=$after.Count
        WorkingSetMiB=[Math]::Round($working/1MB,1)
        PrivateMiB=[Math]::Round($privateBytes/1MB,1)
        MachineCpuPercent=[Math]::Round(100*$delta/$duration/[Environment]::ProcessorCount,3)
    }
} finally {
    $proc.StandardInput.Close()
    if (!$proc.WaitForExit(5000)) { $proc.Kill() }
}





