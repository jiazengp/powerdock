#Requires -Version 7.0
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'Performance-Results.ps1')
$policy = Get-Content -LiteralPath (Join-Path $PSScriptRoot '../performance-budgets.json') -Raw | ConvertFrom-Json -AsHashtable
$caseCount = 0

function Assert-Rejected {
    param([string]$Name, [scriptblock]$Action)
    $rejected = $false
    try { & $Action | Out-Null } catch { $rejected = $true }
    if (-not $rejected) { throw "Invalid evidence was accepted: $Name" }
    $script:caseCount++
}

# Verify failure semantics with small data fixtures; no sleeping or app launches.
$runtime = @{
    schema_version = 1; measured_seconds = 60; sample_interval_seconds = 1; max_gap_seconds = 1
    core_cpu_percent_single_logical_cpu_mean = 0.02
    samples = @(0..60 | ForEach-Object { @{ private_bytes = 3MB; working_set_bytes = 16MB; handles = 220; threads = 7 } })
}
$idleMetrics = Get-IdlePerformanceMetrics $runtime 60
if (@(Get-PerformanceViolations $idleMetrics $policy.limits).Count -ne 0) { throw 'Healthy runtime was rejected.' }
$caseCount++
$runtime.max_gap_seconds = 9
Assert-Rejected 'missing sampling coverage' { Get-IdlePerformanceMetrics $runtime 60 }
$runtime.max_gap_seconds = 1
$runtime.samples[0].Remove('private_bytes')
Assert-Rejected 'missing memory is not zero' { Get-IdlePerformanceMetrics $runtime 60 }
$runtime.samples[0].private_bytes = 3MB
$runtime.core_cpu_percent_single_logical_cpu_mean = [double]::NaN
Assert-Rejected 'nonfinite CPU' { Get-IdlePerformanceMetrics $runtime 60 }
$runtime.core_cpu_percent_single_logical_cpu_mean = 2
$violations = @(Get-PerformanceViolations (Get-IdlePerformanceMetrics $runtime 60) $policy.limits)
if ($violations.Count -ne 1 -or $violations[0] -notmatch '^idle.cpu_mean_percent_one_core:') { throw 'CPU regression was not rejected.' }
$caseCount++
Assert-Rejected 'missing budget' { Get-PerformanceViolations @{ 'new.metric' = 1 } $policy.limits }
foreach ($key in @('idle.private_peak_mib', 'idle.private_growth_mib', 'idle.handle_growth', 'cli.capabilities_mean_ms')) {
    $atLimit = @{ $key = $policy.limits[$key] }
    if (@(Get-PerformanceViolations $atLimit $policy.limits).Count) { throw "Budget boundary was rejected: $key" }
    $atLimit[$key]++
    if (@(Get-PerformanceViolations $atLimit $policy.limits).Count -ne 1) { throw "Regression was accepted: $key" }
    $caseCount++
}

$cli = @{
    schema_version = 2; metadata = @{ hyperfine_version = '2.0.0' }
    results = @('version', 'capabilities' | ForEach-Object {
        @{
            name = $_
            measurements = @(1..20 | ForEach-Object { @{ exit_code = 0; time_wall_clock = @{ value = 0.05 } } })
            summary = @{ time_wall_clock = @{ unit = 'second'; count = 20; mean = 0.05 } }
        }
    })
}
$cliMetrics = Get-CliPerformanceMetrics $cli 20
if ($cliMetrics['cli.version_mean_ms'] -ne 50 -or @(Get-PerformanceViolations $cliMetrics $policy.limits).Count) {
    throw 'Hyperfine units or healthy result changed.'
}
$caseCount++
$cli.results[0].measurements[0].exit_code = 7
Assert-Rejected 'nonzero measured exit' { Get-CliPerformanceMetrics $cli 20 }
$cli.results[0].measurements[0].exit_code = 0
$cli.results[0].measurements = @($cli.results[0].measurements | Select-Object -First 19)
Assert-Rejected 'incomplete Hyperfine run' { Get-CliPerformanceMetrics $cli 20 }
$cli.schema_version = 1
Assert-Rejected 'unsupported Hyperfine schema' { Get-CliPerformanceMetrics $cli 20 }

# A timed-out tool must retain output emitted before its deadline.
$targetRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../target'))
$fixture = Join-Path $targetRoot ('performance-workflow-tests-' + [guid]::NewGuid().ToString('N'))
try {
    $null = New-Item -ItemType Directory -Path $fixture
    $childScript = Join-Path $fixture 'slow.ps1'
    Set-Content -LiteralPath $childScript -Encoding utf8 -Value @'
[Console]::Out.WriteLine('partial-stdout')
[Console]::Error.WriteLine('partial-stderr')
Start-Sleep -Seconds 10
'@
    $failure = $null
    try {
        $null = Invoke-PerformanceCommand (Join-Path $PSHOME 'pwsh.exe') @('-NoProfile', '-File', $childScript) 'timeout' -LogDirectory $fixture -TimeoutSeconds 2
    } catch { $failure = $_.Exception.Message }
    if ($failure -notmatch 'timed out' -or
        (Get-Content -LiteralPath (Join-Path $fixture 'timeout.stdout.log') -Raw) -notmatch 'partial-stdout' -or
        (Get-Content -LiteralPath (Join-Path $fixture 'timeout.stderr.log') -Raw) -notmatch 'partial-stderr') {
        throw 'Timeout lost the partial tool output or failed to propagate.'
    }
    $caseCount++
    $baselinePath = Join-Path $fixture 'summary.json'
    Set-Content -LiteralPath $baselinePath -Value '{"passed":' -Encoding utf8
    $current = @{ scenario_version = 'test-v1'; policy_sha256 = 'test-policy'; duration_seconds = 60 }
    if ($null -ne (Read-PerformanceBaseline $fixture $current -WarningAction SilentlyContinue)) {
        throw 'A truncated baseline was accepted.'
    }
    $caseCount++
    $baseline = @{
        schema_version = 1; scenario_version = 'test-v1'; policy_sha256 = 'test-policy'
        duration_seconds = 60; passed = $true; metrics = @{ 'cli.version_mean_ms' = 50 }
    }
    $baseline | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $baselinePath -Encoding utf8
    if ($null -eq (Read-PerformanceBaseline $fixture $current)) { throw 'Compatible successful baseline was rejected.' }
    $caseCount++
    $current.duration_seconds = 600
    if ($null -ne (Read-PerformanceBaseline $fixture $current)) { throw 'Different durations were compared.' }
    $caseCount++
} finally {
    $resolved = [IO.Path]::GetFullPath($fixture)
    if ((Split-Path -Parent $resolved) -ne $targetRoot -or
        (Split-Path -Leaf $resolved) -notmatch '^performance-workflow-tests-[0-9a-f]{32}$') {
        throw 'Unexpected performance workflow cleanup path.'
    }
    if (Test-Path -LiteralPath $resolved) { Remove-Item -LiteralPath $resolved -Recurse -Force }
}
Write-Output "Performance workflow: $caseCount validity, units and failure cases passed."
