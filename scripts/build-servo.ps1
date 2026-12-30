# Builds the optional Servo engine and puts it beside searchit.exe. The first build takes a while.
# -Quick is for trying your own changes: later builds end sooner and pages run a little slower.
# engine\servo.profdata.br records what real pages use most, and the compiler makes that part faster. Code you
# changed since is built the usual way. It fits Servo built in D:\projects\SearchIt with Rust 1.100: elsewhere the
# compiler gives its functions other names, and only the libraries gain. If a newer compiler cannot read the file,
# delete it.
param([switch]$Quick)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
if (!(Test-Path (Join-Path $root 'servo\Cargo.toml'))) { git -C $root submodule update --init servo }
# Servo generates code with Python.
if (!$env:PYTHON3) { $env:PYTHON3 = uv python find 3.13 }
if (!$env:PYTHON3) { throw 'Python 3 is required: uv python install 3.13' }
# So do its bindings to C++, with Clang's library.
if (!$env:LIBCLANG_PATH) {
    $clang = Join-Path $root 'target\libclang'
    if (!(Test-Path "$clang\clang\native\libclang.dll")) { uv pip install --quiet --python $env:PYTHON3 --target $clang 'libclang==18.1.1' }
    $env:LIBCLANG_PATH = "$clang\clang\native"
    # Visual Studio's headers ask for a newer Clang than they need here.
    $env:BINDGEN_EXTRA_CLANG_ARGS = '-D_ALLOW_COMPILER_AND_STL_VERSION_MISMATCH -D__builtin_verbose_trap(a,b)=__builtin_trap()'
}
# The build fetches 90 MB with a plain curl, which would give up at the first interruption.
$env:CURL_HOME = Join-Path $root 'target'
Set-Content "$env:CURL_HOME\.curlrc" 'retry = 8', 'retry-all-errors', 'continue-at = -'
$queue = [Threading.Mutex]::new($false, 'Local\SearchItServoBuild') # One Servo build at a time, they need much memory.
try { [void]$queue.WaitOne() } catch [Threading.AbandonedMutexException] {}
Push-Location (Join-Path $root 'engine')
$build = '--profile', ($Quick ? 'quick' : 'release')
$out = Join-Path $root "target\servo\$($build[1])"
$packed = Join-Path $root 'engine\servo.profdata.br'
$flags = $env:CARGO_ENCODED_RUSTFLAGS
if (!$Quick -and (Test-Path $packed)) {
    # Cargo sees a new name, not new contents.
    $record = Join-Path $root "target\servo\$((Get-FileHash $packed).Hash.Substring(0, 12)).profdata"
    if (!(Test-Path $record)) {
        New-Item -ItemType Directory -Force (Split-Path $record) | Out-Null
        $from = [IO.Compression.BrotliStream]::new([IO.File]::OpenRead($packed), [IO.Compression.CompressionMode]::Decompress)
        $to = [IO.File]::Create($record)
        try { $from.CopyTo($to) } finally { $to.Dispose(); $from.Dispose() }
    }
    # With a target named, build scripts and macros stay out of it.
    $build += '--target', 'x86_64-pc-windows-msvc'
    $out = Join-Path $root 'target\servo\x86_64-pc-windows-msvc\release'
    $env:CARGO_ENCODED_RUSTFLAGS = "-Ctarget-cpu=x86-64-v2$([char]31)-Cprofile-use=$record"
}
try { cargo build @build --jobs ([math]::Max(2, [Environment]::ProcessorCount - 3)) } finally { $env:CARGO_ENCODED_RUSTFLAGS = $flags; Pop-Location; $queue.ReleaseMutex() }
if ($LASTEXITCODE) { throw 'Servo did not build' }
# ANGLE, which turns the engine's OpenGL into Direct3D. Its build leaves the two libraries in its own folder.
$angle = Get-ChildItem "$out\build\mozangle*\*\out\libGLESv2.dll", "$out\build\mozangle-*\out\libGLESv2.dll" -ErrorAction Ignore | Sort-Object LastWriteTime | Select-Object -Last 1
if (!$angle) { throw 'libGLESv2.dll is missing from the Servo build' }
$files = "$out\searchit_servo.dll", $angle.FullName, (Join-Path $angle.DirectoryName 'libEGL.dll')
foreach ($mode in 'debug','release') {
    $to = Join-Path $root "target\$mode"
    if (Test-Path $to) { Copy-Item $files $to -Force }
}
