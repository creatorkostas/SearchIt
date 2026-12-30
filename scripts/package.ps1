param(
    [string]$ReleaseDir = "$PSScriptRoot\..\target\release",
    [string]$OutputDir = "$PSScriptRoot\..\target"
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$release = (Resolve-Path -LiteralPath $ReleaseDir).Path
$output = [IO.Directory]::CreateDirectory($OutputDir).FullName
$archive = Join-Path $output 'SearchIt-Windows-x64.zip'
# A release tagged with another version would be offered as an update forever.
$version = [regex]::Match((Get-Content (Join-Path $root 'Cargo.toml') -Raw), '(?m)^version = "(.+?)"').Groups[1].Value
$built = (Get-Item (Join-Path $release 'searchit.exe')).VersionInfo.FileVersion
if ($built -notin $version, "$version.0") { throw "searchit.exe is version $built but Cargo.toml says $version. Run cargo build --release --locked first." }
$files = @(
    (Join-Path $release 'searchit.exe')
    (Join-Path $release 'uBlock0.chromium')
    (Join-Path $root 'README.md')
    (Join-Path $PSScriptRoot 'SearchIt Fast.cmd')
    (Join-Path $PSScriptRoot 'SearchIt Light Pages.cmd')
)
# searchit.exe compiles the filters when it first needs them, so run it once before packaging.
$blocker = 'filters-full.bin','filters-popups.bin','filters-threats.bin','ubo-resources.json','ubo-scriptlets.js'
foreach ($name in $blocker) {
    $file = Join-Path $release $name
    if (!(Test-Path $file)) { throw "Missing $name. Run scripts\get-ubo.ps1, then node tests/blocking.mjs target/release/searchit.exe." }
    $files += $file
}
$basic = Join-Path $release 'filters-1.77.4.bin'
if (Test-Path $basic) { $files += $basic }
# Build the installer and ZIP from the same fresh directory, without stale files.
$stage = Join-Path $output ('stage-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $stage | Out-Null
Copy-Item -LiteralPath $files -Destination $stage -Recurse
$engine = @()
if (Test-Path -LiteralPath (Join-Path $release 'searchit_servo.dll')) {
    $engine = 'searchit_servo.dll','libEGL.dll','libGLESv2.dll'
    foreach ($name in $engine) {
        Copy-Item -LiteralPath (Join-Path $release $name) -Destination $stage
    }
    $notices = @{
        'Servo-LICENSE.txt' = 'servo\LICENSE'
        'Servo-WHATWG.txt' = 'servo\LICENSE_WHATWG_SPECS'
        'mozangle-LICENSE.txt' = 'servo\third_party\mozangle\LICENSE'
        'ANGLE-LICENSE.txt' = 'servo\third_party\mozangle\gfx\angle\checkout\LICENSE'
    }
    foreach ($name in $notices.Keys) {
        Copy-Item -LiteralPath (Join-Path $root $notices[$name]) -Destination (Join-Path $stage $name)
        $engine += $name
    }
}
$temp = "$stage.zip"
[IO.Compression.ZipFile]::CreateFromDirectory($stage, $temp)
Move-Item -LiteralPath $temp -Destination $archive -Force
$zip = [System.IO.Compression.ZipFile]::OpenRead($archive)
try {
    foreach ($entry in 'searchit.exe','SearchIt Fast.cmd','SearchIt Light Pages.cmd','uBlock0.chromium/manifest.json','uBlock0.chromium/LICENSE.txt','uBlock0.chromium/assets/thirdparties/easylist/easylist.txt','README.md' + $blocker + $engine) {
        if (!$zip.GetEntry($entry)) { throw "Missing $entry" }
    }
    Get-Item $archive | Select-Object FullName,Length
} finally {
    $zip.Dispose()
}
if (!(Test-Path (Join-Path $root 'target\inno\ISCC.exe'))) { & (Join-Path $PSScriptRoot 'get-inno.ps1') }
& (Join-Path $root 'target\inno\ISCC.exe') /Qp "/O$output" "/DVersion=$version" "/DFiles=$stage" (Join-Path $PSScriptRoot 'installer.iss')
if ($LASTEXITCODE) { throw 'The installer did not build' }
$setup = Join-Path $output 'SearchIt-Setup.exe'
Get-Item $setup | Select-Object FullName,Length
$checksums = Join-Path $output 'SHA256SUMS.txt'
Get-FileHash -LiteralPath $setup,$archive -Algorithm SHA256 | ForEach-Object {
    "$($_.Hash.ToLowerInvariant())  $([IO.Path]::GetFileName($_.Path))"
} | Set-Content -LiteralPath $checksums -Encoding ascii
Write-Host "To publish: gh release create v$version `"$archive`" `"$setup`" `"$checksums`" --verify-tag --generate-notes"


