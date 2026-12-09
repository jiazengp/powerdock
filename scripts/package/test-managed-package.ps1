param([string]$MetadataPath)
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot '../lib/Common.ps1')
$root=$projectRoot
if(-not $MetadataPath){$MetadataPath=Join-Path $root 'target\managed-package.json'}
$meta=Get-Content -LiteralPath $MetadataPath -Raw | ConvertFrom-Json
$destination=New-TemporaryDirectory -Parent (Join-Path $root 'target/validation') -Prefix 'managed-smoke-'
Expand-Archive -LiteralPath $meta.portable -DestinationPath $destination
foreach($relative in @('Update.exe','powerdock.exe','current\powerdock.exe','current\sq.version','current\ui\PowerDockUI.exe','current\ui\PowerDockUI.pri','current\ui\Assets\PowerDock.ico')){
    if(-not(Test-Path -LiteralPath (Join-Path $destination $relative) -PathType Leaf)){throw "Missing managed package file $relative"}
}
$exe=Join-Path $destination 'current\powerdock.exe'
& (Join-Path $PSScriptRoot '../test/test-app-icons.ps1') -Executables @((Join-Path $destination 'powerdock.exe'),$exe,(Join-Path $destination 'current/ui/PowerDockUI.exe')) -IconFile (Join-Path $destination 'current/ui/Assets/PowerDock.ico')
$version=Invoke-NativeCommand -FilePath $exe -Arguments @('--version') -TimeoutSeconds 10 -Name 'Managed version check'
$actualVersion=$version.Output.Trim()
if($actualVersion -cne "powerdock $($meta.version)"){throw "Managed version check failed: $actualVersion $($version.Error)"}
Write-Output $actualVersion
& (Join-Path $PSScriptRoot '../test/test-ui.ps1') -Executable (Join-Path $destination 'current\ui\PowerDockUI.exe')
& (Join-Path $PSScriptRoot '../test/test-agent.ps1') -Executable $exe
& (Join-Path $PSScriptRoot '../test/test-diagnostics.ps1') -Executable $exe
@{version=$meta.version;layout=$true;agent=$true} | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $root 'target\managed-test-results.json') -Encoding utf8
Write-Output 'Managed portable layout and isolated Agent CLI passed.'
Remove-TemporaryDirectory -Path $destination -Parent (Join-Path $root 'target/validation') -Prefix 'managed-smoke-'
