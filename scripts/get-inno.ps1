# Unpacks Inno Setup into target\inno, which builds the installer. Nothing is installed on this PC.
$ErrorActionPreference = 'Stop'
$target = Join-Path $PSScriptRoot '..\target'
$setup = Join-Path $target 'innosetup.exe'
$dir = [IO.Path]::GetFullPath((Join-Path $target 'inno'))
Invoke-WebRequest 'https://github.com/jrsoftware/issrc/releases/download/is-7_1_1/innosetup-7.1.1-x64.exe' -OutFile $setup
if ((Get-FileHash $setup -Algorithm SHA256).Hash -ne '8a5a6711c3766a6e5fb74f280ba0e3551e719ce94538d901fdbd1f8f9920b3f0') { throw 'Inno Setup checksum mismatch' }
Start-Process $setup "/PORTABLE=1 /CURRENTUSER /VERYSILENT /SUPPRESSMSGBOXES /DIR=`"$dir`"" -Wait
if (!(Test-Path (Join-Path $dir 'ISCC.exe'))) { throw 'Inno Setup did not unpack' }
