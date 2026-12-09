#Requires -Version 7.0
[CmdletBinding()]
param(
    [string]$Executable = (Join-Path $PSScriptRoot '../../target/release/powerdock.exe'),
    [string]$OutputDirectory = (Join-Path $PSScriptRoot ("../../target/performance-" + [guid]::NewGuid().ToString('N'))),
    [ValidateRange(60, 3600)][int]$DurationSeconds = 60,
    [ValidateSet('all', 'idle', 'cli')][string]$Suite = 'all',
    [string]$BaselineDirectory
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot '../lib/Common.ps1')
. (Join-Path $PSScriptRoot 'Performance-Results.ps1')
$policyPath = Join-Path $projectRoot 'performance-budgets.json'
$policy = Get-Content -LiteralPath $policyPath -Raw | ConvertFrom-Json -AsHashtable
if ($policy.schema_version -ne 1 -or $DurationSeconds -lt $policy.minimum_duration_seconds) {
    throw 'Unsupported performance policy or sample duration.'
}
$exe = Get-Item -LiteralPath $Executable
if ($exe.Name -ine 'powerdock.exe' -or $exe.PSIsContainer) { throw 'Select a Release powerdock.exe.' }
$OutputDirectory = [IO.Path]::GetFullPath($OutputDirectory)
if (Test-Path -LiteralPath $OutputDirectory) { throw "Use a new output directory: $OutputDirectory" }
$null = New-Item -ItemType Directory -Path $OutputDirectory
$metrics = [ordered]@{}
$failure = $null
$hostProcess = $null
$sourceRoot = $projectRoot
$sourceCommit = & git -C $sourceRoot rev-parse HEAD
if ($LASTEXITCODE -ne 0) { throw 'Cannot identify the benchmark source commit.' }
$sourceStatus = @(& git -C $sourceRoot status --porcelain)
if ($LASTEXITCODE -ne 0) { throw 'Cannot identify the benchmark working tree.' }
$metadata = [ordered]@{
    schema_version = 1
    scenario_version = $policy.scenario_version
    suite = $Suite
    started_at_utc = [DateTimeOffset]::UtcNow.ToString('o')
    executable_sha256 = (Get-FileHash -LiteralPath $exe.FullName).Hash.ToLowerInvariant()
    policy_sha256 = (Get-FileHash -LiteralPath $policyPath).Hash.ToLowerInvariant()
    windows_version = [Environment]::OSVersion.VersionString
    cpu = (Get-CimInstance Win32_Processor | Select-Object -First 1).Name
    logical_cpus = [Environment]::ProcessorCount
    duration_seconds = $DurationSeconds
    source_commit = $sourceCommit
    source_status = $sourceStatus
}

try {
    if ($Suite -in @('all', 'idle')) {
        $missing = Invoke-PerformanceCommand $exe.FullName @('agent', '--preview', 'status') 'precondition' -LogDirectory $OutputDirectory -ExpectedExit @(0, 4) | ConvertFrom-Json
        if ($missing.error.code -ne 'not_running') { throw 'Another preview is active; close it before benchmarking.' }
        $start = [Diagnostics.ProcessStartInfo]::new($exe.FullName)
        $start.UseShellExecute = $false
        $start.CreateNoWindow = $true
        $start.Environment['POWERDOCK_DIAGNOSTICS_ROOT'] = Join-Path $OutputDirectory 'diagnostics'
        foreach ($argument in @('--preview', '--headless', '--run-for', [string]($DurationSeconds + $policy.warmup_seconds + 30))) {
            $start.ArgumentList.Add($argument)
        }
        $hostProcess = [Diagnostics.Process]::Start($start)
        Start-Sleep -Seconds $policy.warmup_seconds
        if ($hostProcess.HasExited) { throw 'Owned preview exited before measurement.' }
        $status = Invoke-PerformanceCommand $exe.FullName @('agent', '--preview', 'status') 'ready' -LogDirectory $OutputDirectory | ConvertFrom-Json
        if (-not $status.ok -or -not $status.data.demo -or $status.data.devices.Count -ne 4) {
            throw 'Preview did not reach the fixed four-device scenario.'
        }
        & (Join-Path $PSScriptRoot 'measure-runtime.ps1') -CoreProcessId $hostProcess.Id -DurationSeconds $DurationSeconds -SampleIntervalSeconds 1 -OutputPath (Join-Path $OutputDirectory 'idle.json')
        $idle = Get-Content -LiteralPath (Join-Path $OutputDirectory 'idle.json') -Raw | ConvertFrom-Json
        if ($idle.executable_sha256 -cne $metadata.executable_sha256) { throw 'Runtime executable changed during measurement.' }
        $idleMetrics = Get-IdlePerformanceMetrics $idle $DurationSeconds
        foreach ($key in $idleMetrics.Keys) { $metrics[$key] = $idleMetrics[$key] }
        # End only this owned synthetic process, never the user's live core or preview.
        if (-not $hostProcess.HasExited) { $hostProcess.Kill(); $hostProcess.WaitForExit() }
        $hostProcess.Dispose()
        $hostProcess = $null
    }
    if ($Suite -in @('all', 'cli')) {
        $hyperfine = (Get-Command hyperfine -CommandType Application -ErrorAction Stop).Source
        $version = (Invoke-PerformanceCommand $hyperfine @('--version') 'hyperfine-version' -LogDirectory $OutputDirectory).Trim()
        if ($version -cne 'hyperfine 2.0.0') { throw 'Install Hyperfine 2.0.0 for comparable CLI results.' }
        $quotedExe = '"' + $exe.FullName.Replace('\', '/') + '"'
        $nativeArgs = @('--shell=none', '--style', 'basic', '--metrics', 'time', '--output=pipe', '--warmup', [string]$policy.cli_warmup_runs,
            '--runs', [string]$policy.cli_runs, '--export-json', (Join-Path $OutputDirectory 'cli.json'),
            '--export-markdown', (Join-Path $OutputDirectory 'cli.md'), '--command-name', 'version', "$quotedExe --version",
            '--command-name', 'capabilities', "$quotedExe agent capabilities")
        $null = Invoke-PerformanceCommand $hyperfine $nativeArgs 'hyperfine' -LogDirectory $OutputDirectory -TimeoutSeconds 120
        $cliMetrics = Get-CliPerformanceMetrics (Get-Content -LiteralPath (Join-Path $OutputDirectory 'cli.json') -Raw | ConvertFrom-Json) $policy.cli_runs
        foreach ($key in $cliMetrics.Keys) { $metrics[$key] = $cliMetrics[$key] }
    }
    $violations = @(Get-PerformanceViolations $metrics $policy.limits)
    if ($violations.Count) { throw ($violations -join "`n") }
} catch {
    $failure = $_.Exception.Message
} finally {
    if ($hostProcess) {
        if (-not $hostProcess.HasExited) { $hostProcess.Kill(); $hostProcess.WaitForExit() }
        $hostProcess.Dispose()
    }
    $metadata['passed'] = $null -eq $failure
    $metadata['failure'] = $failure
    $metadata['metrics'] = $metrics
    $metadata | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $OutputDirectory 'summary.json') -Encoding utf8
}

$baseline = Read-PerformanceBaseline $BaselineDirectory $metadata
$report = [Collections.Generic.List[string]]::new()
$report.Add('# PowerDock performance')
$report.Add('')
$report.Add("Suite: $Suite. Synthetic preview only; no real-device or whole-app acceptance claim.")
$report.Add("Passed: $($metadata.passed). Binary SHA256: $($metadata.executable_sha256).")
$report.Add('')
$report.Add('Baseline comparisons are advisory on shared runners; absolute budgets determine the exit code.')
if ($baseline) {
    $report.Add("Baseline commit: $($baseline.source_commit); CPU: $($baseline.cpu); Windows: $($baseline.windows_version).")
} else { $report.Add('No compatible successful baseline; this run establishes evidence only.') }
$report.Add('')
$report.Add('| Metric | Current | Budget | Baseline |')
$report.Add('| --- | ---: | ---: | ---: |')
foreach ($key in $metrics.Keys) {
    $previous = if ($baseline -and $baseline.metrics.Contains($key)) { '{0:N4}' -f $baseline.metrics[$key] } else { '-' }
    $report.Add(('| {0} | {1:N4} | {2:N4} | {3} |' -f $key, $metrics[$key], $policy.limits[$key], $previous))
}
if ($failure) { $report.Add(''); $report.Add("Failure: $failure") }
$report | Set-Content -LiteralPath (Join-Path $OutputDirectory 'summary.md') -Encoding utf8
Write-Output "Performance artifacts: $OutputDirectory"
if ($failure) { throw $failure }
Write-Output 'Performance budgets passed.'
