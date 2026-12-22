$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$release = Join-Path $root 'target\release'
$archive = Join-Path $root 'target\SearchIt-Windows-x64.zip'
$files = @(
    (Join-Path $release 'searchit.exe')
    (Join-Path $release 'uBlock0.chromium')
    (Join-Path $root 'README.md')
    (Join-Path $PSScriptRoot 'SearchIt Fast.cmd')
    (Join-Path $PSScriptRoot 'SearchIt Light Pages.cmd')
)
$cache=Join-Path $release 'filters-1.77.4.bin'
if (Test-Path $cache) { $files+=$cache }
Compress-Archive -LiteralPath $files -DestinationPath $archive -Force
$zip = [System.IO.Compression.ZipFile]::OpenRead($archive)
try {
    foreach ($entry in 'searchit.exe','SearchIt Fast.cmd','SearchIt Light Pages.cmd','uBlock0.chromium/manifest.json','uBlock0.chromium/LICENSE.txt','uBlock0.chromium/assets/thirdparties/easylist/easylist.txt','README.md') {
        if (!$zip.GetEntry($entry)) { throw "Missing $entry" }
    }
    Get-Item $archive | Select-Object FullName,Length
} finally {
    $zip.Dispose()
}


