param([Parameter(Mandatory=$true)][string]$App)
$ErrorActionPreference='Stop'
$App=(Resolve-Path -LiteralPath $App).Path
if(!(Test-Path "$App\bin\Mirror.exe") -or !(Test-Path "$App\assets")){throw 'Expected a staged Mirror package'}
$work=Join-Path $env:TEMP ('MirrorIcon-'+[guid]::NewGuid())
python "$PSScriptRoot\app_icon.py" $work
if($LASTEXITCODE -ne 0){throw 'Cannot pack Ruby icon'}
rustc --edition=2021 -O "$PSScriptRoot\MirrorLauncher.rs" -C "link-arg=$work\MirrorIcon.o" -o "$App\Mirror.exe"
if($LASTEXITCODE -ne 0){throw 'Cannot build the Windows app'}
