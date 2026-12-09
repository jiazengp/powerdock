# Process/evidence glue and result validation. Sampling belongs to measure-runtime and Hyperfine.
function Invoke-PerformanceCommand {
    param(
        [string]$File, [string[]]$NativeArgs, [string]$LogName,
        [Parameter(Mandatory)][string]$LogDirectory,
        [ValidateRange(1, 300)][int]$TimeoutSeconds = 10,
        [int[]]$ExpectedExit = @(0)
    )
    $start = [Diagnostics.ProcessStartInfo]::new($File)
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    foreach ($argument in $NativeArgs) { $start.ArgumentList.Add($argument) }
    $process = [Diagnostics.Process]::Start($start)
    try {
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        $timedOut = -not $process.WaitForExit($TimeoutSeconds * 1000)
        if ($timedOut) { $process.Kill($true); $process.WaitForExit() }
        $text = $stdout.GetAwaiter().GetResult()
        $text | Set-Content -LiteralPath (Join-Path $LogDirectory "$LogName.stdout.log") -Encoding utf8
        $stderr.GetAwaiter().GetResult() | Set-Content -LiteralPath (Join-Path $LogDirectory "$LogName.stderr.log") -Encoding utf8
        if ($timedOut) { throw "Performance command timed out: $LogName" }
        if ($process.ExitCode -notin $ExpectedExit) {
            throw "$LogName exited $($process.ExitCode), expected $($ExpectedExit -join ', ')."
        }
        return $text
    } finally { $process.Dispose() }
}

function Get-PerformanceNumber {
    param($Value, [string]$Name)
    if ($null -eq $Value -or $Value -isnot [ValueType] -or $Value -is [bool] -or
        -not [double]::IsFinite([double]$Value) -or $Value -lt 0) {
        throw "Invalid performance value: $Name"
    }
    return [double]$Value
}

function Get-IdlePerformanceMetrics {
    param($Result, [int]$MinimumSeconds)
    if ($Result.schema_version -ne 1 -or $Result.sample_interval_seconds -ne 1 -or
        $Result.samples.Count -lt $MinimumSeconds * 0.8 -or
        (Get-PerformanceNumber $Result.measured_seconds 'measured_seconds') -lt $MinimumSeconds -or
        (Get-PerformanceNumber $Result.max_gap_seconds 'max_gap_seconds') -gt 5) {
        throw 'Incomplete runtime sample; no performance verdict is possible.'
    }
    foreach ($sample in $Result.samples) {
        foreach ($name in @('private_bytes', 'working_set_bytes', 'handles', 'threads')) {
            $null = Get-PerformanceNumber $sample.$name $name
        }
    }
    return [ordered]@{
        'idle.cpu_mean_percent_one_core' = Get-PerformanceNumber $Result.core_cpu_percent_single_logical_cpu_mean 'cpu_mean'
        'idle.private_peak_mib' = ($Result.samples.private_bytes | Measure-Object -Maximum).Maximum / 1MB
        'idle.private_growth_mib' = [Math]::Max(0, ($Result.samples[-1].private_bytes - $Result.samples[0].private_bytes) / 1MB)
        'idle.working_set_peak_mib' = ($Result.samples.working_set_bytes | Measure-Object -Maximum).Maximum / 1MB
        'idle.handle_growth' = [Math]::Max(0, $Result.samples[-1].handles - $Result.samples[0].handles)
        'idle.thread_peak' = ($Result.samples.threads | Measure-Object -Maximum).Maximum
    }
}

function Get-CliPerformanceMetrics {
    param($Result, [int]$Runs)
    if ($Result.schema_version -ne 2 -or $Result.metadata.hyperfine_version -ne '2.0.0' -or
        $Result.results.Count -ne 2) {
        throw 'Expected two Hyperfine 2.0.0 benchmarks.'
    }
    $metrics = [ordered]@{}
    foreach ($name in @('version', 'capabilities')) {
        $row = @($Result.results | Where-Object name -CEQ $name)
        if ($row.Count -ne 1 -or $row[0].measurements.Count -ne $Runs -or
            $row[0].summary.time_wall_clock.unit -ne 'second' -or
            $row[0].summary.time_wall_clock.count -ne $Runs) {
            throw "Incomplete Hyperfine benchmark: $name"
        }
        foreach ($measurement in $row[0].measurements) {
            if ($null -eq $measurement.exit_code -or $measurement.exit_code -ne 0) {
                throw "Failed Hyperfine command: $name"
            }
            $null = Get-PerformanceNumber $measurement.time_wall_clock.value "$name sample"
        }
        $metrics["cli.${name}_mean_ms"] = 1000 * (Get-PerformanceNumber $row[0].summary.time_wall_clock.mean $name)
    }
    return $metrics
}

function Get-PerformanceViolations {
    param([Collections.IDictionary]$Metrics, [Collections.IDictionary]$Limits)
    foreach ($key in $Metrics.Keys) {
        if (-not $Limits.Contains($key)) { throw "Missing performance budget: $key" }
        $value = Get-PerformanceNumber $Metrics[$key] $key
        $limit = Get-PerformanceNumber $Limits[$key] "$key limit"
        if ($value -gt $limit) { '{0}: {1:N4} > {2:N4}' -f $key, $value, $limit }
    }
}

function Read-PerformanceBaseline {
    [CmdletBinding()]
    param([string]$Directory, [Collections.IDictionary]$Current)
    if (-not $Directory) { return $null }
    $path = Join-Path $Directory 'summary.json'
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { return $null }
    try {
        $baseline = Get-Content -LiteralPath $path -Raw | ConvertFrom-Json -AsHashtable
        if ($baseline -isnot [Collections.IDictionary] -or $baseline.passed -isnot [bool] -or
            -not $baseline.passed -or $baseline.schema_version -ne 1 -or
            $baseline.scenario_version -cne $Current.scenario_version -or
            $baseline.policy_sha256 -cne $Current.policy_sha256 -or
            $baseline.duration_seconds -ne $Current.duration_seconds -or
            $baseline.metrics -isnot [Collections.IDictionary]) { return $null }
        foreach ($key in $baseline.metrics.Keys) {
            $null = Get-PerformanceNumber $baseline.metrics[$key] "$key baseline"
        }
        return $baseline
    } catch {
        Write-Warning 'Performance baseline is unreadable or invalid; current absolute budgets still apply.'
        return $null
    }
}
