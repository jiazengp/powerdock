param(
    [ValidateSet('Debug','Release')][string]$Configuration='Release',
    [string]$OutputDirectory,
    [ValidateRange(0,8)][int]$Parallelism=0
)
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot '../lib/Common.ps1')
Invoke-CheckedScript -Path (Join-Path $PSScriptRoot 'generate-resources.ps1')
$install=Get-VisualStudioInstall
$msbuild=Join-Path $install 'MSBuild\Current\Bin\MSBuild.exe'
$output=Join-Path $projectRoot ("target\{0}\ui\" -f $Configuration.ToLowerInvariant())
if($OutputDirectory){$output=[IO.Path]::GetFullPath($OutputDirectory).TrimEnd('\','/')+[IO.Path]::DirectorySeparatorChar}
# The C++/WinRT precompiled header is large; MSVC also reuses the same PCH
# heap per compiler process. Serial CL is the safe default. Callers that know
# their machine has headroom may opt into more workers explicitly.
$parallel=if($PSBoundParameters.ContainsKey('Parallelism') -and $Parallelism -gt 0){$Parallelism}else{1}
$arguments=@((Join-Path $projectRoot 'ui\PowerDockUI.vcxproj'),'/restore',"/m:$parallel","/p:Configuration=$Configuration",'/p:Platform=x64',"/p:OutDir=$output",'/p:RestoreLockedMode=true','/v:minimal','/nologo','/nr:false')
if($parallel -eq 1){$arguments+='/p:MultiProcessorCompilation=false'}
if($OutputDirectory){
    $intermediate=Join-Path ([IO.Path]::GetDirectoryName($output.TrimEnd('\','/'))) 'ui-obj/'
    $generated=Join-Path $intermediate 'Generated Files/'
    $arguments+=@("/p:IntDir=$intermediate","/p:GeneratedFilesDir=$generated")
}
& $msbuild @arguments
if($LASTEXITCODE -ne 0){throw "WinUI build failed ($LASTEXITCODE)."}
$lock=Get-Content -LiteralPath (Join-Path $projectRoot 'ui\packages.lock.json') -Raw | ConvertFrom-Json -AsHashtable
foreach($package in $lock.dependencies['native,Version=v0.0'].GetEnumerator()){
    $packageRoot=Join-Path $projectRoot ("ui\packages\{0}\{1}" -f $package.Key.ToLowerInvariant(),$package.Value.resolved)
    $notices=Get-ChildItem -LiteralPath $packageRoot -File | Where-Object Name -Match '(?i)license|notice|copyright'
    $noticeRoot=Join-Path $output ("licenses\{0}-{1}" -f $package.Key,$package.Value.resolved)
    New-Item -ItemType Directory -Path $noticeRoot -Force | Out-Null
    foreach($notice in $notices){Copy-Item -LiteralPath $notice.FullName -Destination (Join-Path $noticeRoot $notice.Name) -Force}
}
Copy-Item -LiteralPath (Join-Path $projectRoot 'ui\UPSTREAM-LICENSE.txt') -Destination (Join-Path $output 'licenses\Microsoft-WindowsAppSDK-Samples-LICENSE.txt') -Force
$assetOutput=Join-Path $output 'Assets'
New-Item -ItemType Directory -Path $assetOutput -Force | Out-Null
Copy-Item -LiteralPath (Join-Path $projectRoot 'assets/PowerDock.ico') -Destination (Join-Path $assetOutput 'PowerDock.ico') -Force
Copy-Item -LiteralPath (Join-Path $projectRoot 'assets/FLUENT-ICONS-LICENSE.txt') -Destination (Join-Path $output 'licenses/Fluent-System-Icons-LICENSE.txt') -Force
Write-Output "WinUI frontend: $(Join-Path $output 'PowerDockUI.exe')"
