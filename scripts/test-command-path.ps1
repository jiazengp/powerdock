[CmdletBinding()]
param([Parameter(Mandatory)][string]$Executable)
$ErrorActionPreference='Stop'
$Executable=(Resolve-Path -LiteralPath $Executable).Path
$projectRoot=[IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$scratch=Join-Path $projectRoot ('target/validation/command-path-'+[guid]::NewGuid().ToString('N'))
$directory=Join-Path $scratch 'CLI 路径 with spaces'
New-Item -ItemType Directory -Path $directory -Force | Out-Null
$copy=Join-Path $directory 'powerdock.exe'
Copy-Item -LiteralPath $Executable -Destination $copy
$runner=Join-Path $scratch 'resolve-command.ps1'
@'
$ErrorActionPreference='Stop'
# A console-free PowerShell may otherwise emit the JSON path using the ANSI code page.
[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
$command=Get-Command powerdock -CommandType Application -ErrorAction Stop
$start=[Diagnostics.ProcessStartInfo]::new($command.Source)
$start.UseShellExecute=$false
$start.CreateNoWindow=$true
$start.RedirectStandardOutput=$true
$start.RedirectStandardError=$true
$start.StandardOutputEncoding=[Text.UTF8Encoding]::new($false)
$start.StandardErrorEncoding=[Text.UTF8Encoding]::new($false)
$start.ArgumentList.Add('agent')
$start.ArgumentList.Add('capabilities')
$process=[Diagnostics.Process]::Start($start)
try {
    $stdout=$process.StandardOutput.ReadToEndAsync()
    $stderr=$process.StandardError.ReadToEndAsync()
    if(-not $process.WaitForExit(10000)){$process.Kill();$process.WaitForExit();throw 'Resolved command timed out'}
    $value=$stdout.GetAwaiter().GetResult() | ConvertFrom-Json
    if($process.ExitCode -ne 0 -or -not $value.ok){throw "Resolved command failed: $($stderr.GetAwaiter().GetResult())"}
    @{source=$command.Source;ok=$value.ok;schema_version=$value.schema_version} | ConvertTo-Json -Compress
} finally {$process.Dispose()}
'@ | Set-Content -LiteralPath $runner -Encoding utf8
$before=[Environment]::GetEnvironmentVariable('Path','User')
$start=[Diagnostics.ProcessStartInfo]::new((Get-Command pwsh.exe).Source)
$start.UseShellExecute=$false
$start.CreateNoWindow=$true
$start.RedirectStandardOutput=$true
$start.RedirectStandardError=$true
$start.WorkingDirectory=$scratch
$start.StandardOutputEncoding=[Text.UTF8Encoding]::new($false)
$start.StandardErrorEncoding=[Text.UTF8Encoding]::new($false)
$start.Environment['PATH']=$directory+';'+$env:PATH
foreach($argument in @('-NoProfile','-File',$runner)){$start.ArgumentList.Add($argument)}
$process=[Diagnostics.Process]::Start($start)
try {
    $stdout=$process.StandardOutput.ReadToEndAsync()
    $stderr=$process.StandardError.ReadToEndAsync()
    if(-not $process.WaitForExit(15000)){$process.Kill();$process.WaitForExit();throw 'PATH resolution test timed out'}
    $output=$stdout.GetAwaiter().GetResult()
    if($process.ExitCode -ne 0){throw "PATH resolution test failed: $($stderr.GetAwaiter().GetResult())"}
    $result=$output | ConvertFrom-Json
    if(-not $result.ok -or $result.schema_version -ne 1 -or -not $result.source.Equals($copy,[StringComparison]::OrdinalIgnoreCase)){throw "PowerShell resolved '$($result.source)', expected '$copy'; ok=$($result.ok), schema=$($result.schema_version)"}
    if([Environment]::GetEnvironmentVariable('Path','User') -cne $before){throw 'Isolated command test modified the user PATH'}
    Write-Output 'PowerShell resolves PowerDock from another directory, including spaces and Unicode, without changing the user PATH.'
} finally {$process.Dispose()}
