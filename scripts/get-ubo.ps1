$ErrorActionPreference = 'Stop'
$root = Join-Path $PSScriptRoot '..\target'
$zip = Join-Path $root 'ubo.zip'
New-Item -ItemType Directory $root -Force | Out-Null
Invoke-WebRequest 'https://github.com/gorhill/uBlock/releases/download/1.77.4/uBlock0_1.77.4.chromium.zip' -OutFile $zip
if ((Get-FileHash $zip).Hash -ne 'fe5c6ed9c6edfaf0dce1cff875b2629f647be40b8ac571c1a5f8fece8d22e5c4') { throw 'uBlock download hash mismatch' }
Expand-Archive $zip (Join-Path $root 'ubo') -Force
foreach ($mode in 'debug','release') {
    $out = Join-Path $root $mode
    New-Item -ItemType Directory $out -Force | Out-Null
    Copy-Item (Join-Path $root 'ubo\uBlock0.chromium') $out -Recurse -Force
    node (Join-Path $PSScriptRoot 'ubo-resources.mjs') (Join-Path $out 'uBlock0.chromium') (Join-Path $out 'ubo-resources.json')
    if ($LASTEXITCODE) { throw 'The scriptlets were not packed. Node is required.' }
}
