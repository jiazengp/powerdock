#Requires -Version 7.0
[CmdletBinding()]
param(
    [string]$Executable = (Join-Path $PSScriptRoot '../../target/release/ui/PowerDockUI.exe'),
    [string]$OutputDirectory = (Join-Path $PSScriptRoot ("../../target/ui-performance-" + [guid]::NewGuid().ToString('N'))),
    [ValidateSet('light', 'dark')][string]$Theme = 'dark'
)

$ErrorActionPreference = 'Stop'
$exe = Get-Item -LiteralPath $Executable
if ($exe.PSIsContainer -or $exe.Name -ine 'PowerDockUI.exe') { throw 'Select a Release PowerDockUI.exe.' }
$winapp = (Get-Command winapp -CommandType Application -ErrorAction Stop).Source
$OutputDirectory = [IO.Path]::GetFullPath($OutputDirectory)
if (Test-Path -LiteralPath $OutputDirectory) { throw "Use a new output directory: $OutputDirectory" }
$null = New-Item -ItemType Directory -Path $OutputDirectory
$previousTelemetry = $env:WINAPP_CLI_TELEMETRY_OPTOUT
$env:WINAPP_CLI_TELEMETRY_OPTOUT = '1'
$process = $null
$captureId = $null
$stopped = $false
$failure = $null
$metadata = [ordered]@{
    schema_version = 1
    scenario_version = 'settings-navigation-v1'
    theme = $Theme
    rounds = 3
    executable_sha256 = (Get-FileHash -LiteralPath $exe.FullName).Hash.ToLowerInvariant()
    windows_version = [Environment]::OSVersion.VersionString
    started_at_utc = [DateTimeOffset]::UtcNow.ToString('o')
}

function Invoke-ProfileCommand {
    param([string[]]$NativeArgs, [string]$Name)
    # Save partial JSON and stderr even when WinApp returns a nonzero status.
    $output = & $winapp @NativeArgs 2> (Join-Path $OutputDirectory "$Name.stderr.log")
    $code = $LASTEXITCODE
    $output | Set-Content -LiteralPath (Join-Path $OutputDirectory "$Name.json") -Encoding utf8
    if ($code -ne 0) { throw "WinApp $Name failed ($code); partial output retained." }
    return ($output -join "`n" | ConvertFrom-Json)
}

try {
    $version = & $winapp --version
    if ($LASTEXITCODE -ne 0 -or $version.Trim() -cne '0.8.0') { throw 'Install WinApp CLI 0.8.0 for this capture schema.' }
    $metadata['winapp_version'] = $version.Trim()
    $start = [Diagnostics.ProcessStartInfo]::new($exe.FullName)
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    foreach ($argument in @('--preview', '--theme', $Theme, '--page', 'settings')) { $start.ArgumentList.Add($argument) }
    $process = [Diagnostics.Process]::Start($start)
    $ready = [Diagnostics.Stopwatch]::StartNew()
    do {
        $process.Refresh()
        if ($process.HasExited) { throw 'Owned preview exited before UI readiness.' }
        if ($process.MainWindowHandle -ne [IntPtr]::Zero) { break }
        if ($ready.Elapsed.TotalSeconds -ge 15) { throw 'Owned preview window did not appear.' }
        Start-Sleep -Milliseconds 100
    } while ($true)
    $appId = [string]$process.Id
    $null = Invoke-ProfileCommand @('ui', 'wait-for', 'GeneralNav', '--app', $appId, '--timeout', '10000', '--json') 'ready'
    # These are the repository's XAML names; fail if a refactor breaks any selector.
    foreach ($selector in @('GeneralNav', 'NotificationsNav', 'AboutNav')) {
        $null = Invoke-ProfileCommand @('ui', 'inspect', $selector, '--app', $appId, '--json') "selector-$selector"
    }
    $captureDirectory = Join-Path $OutputDirectory 'capture'
    $capture = Invoke-ProfileCommand @('perf', 'start', '--app', $appId, '--output', $captureDirectory,
        '--duration-sec', '120', '--max-size-mib', '256', '--json') 'start'
    $captureId = $capture.id
    if (-not $captureId) { throw 'WinApp returned no capture ID.' }
    $null = Invoke-ProfileCommand @('perf', 'mark', $captureId, '--name', 'scenario-start', '--json') 'mark-start'
    for ($round = 1; $round -le 3; $round++) {
        foreach ($step in @(@('NotificationsNav', 'ThresholdChoice'), @('AboutNav', 'AutoCheckSwitch'), @('GeneralNav', 'LanguageChoice'))) {
            $name = "round-$round-$($step[0])"
            $null = Invoke-ProfileCommand @('ui', 'invoke', $step[0], '--app', $appId, '--json') "$name-invoke"
            $null = Invoke-ProfileCommand @('ui', 'wait-for', $step[1], '--app', $appId, '--timeout', '10000', '--json') "$name-ready"
            Start-Sleep -Milliseconds 250
        }
    }
    $null = Invoke-ProfileCommand @('perf', 'mark', $captureId, '--name', 'scenario-end', '--json') 'mark-end'
    $capture = Invoke-ProfileCommand @('perf', 'stop', $captureId, '--json') 'stop'
    $stopped = $true
    if ($capture.state -ne 'completed' -or $capture.stopReason -ne 'requested') {
        throw 'Capture ended early; retained trace is diagnostic only.'
    }
    $range = @('--from-marker', 'scenario-start', '--to-marker', 'scenario-end', '--json')
    $summary = Invoke-ProfileCommand (@('perf', 'analyze', $captureDirectory, '--view', 'summary') + $range) 'ui-summary'
    $null = Invoke-ProfileCommand (@('perf', 'analyze', $captureDirectory, '--view', 'hotspots', '--limit', '10') + $range) 'ui-hotspots'
    $null = Invoke-ProfileCommand (@('perf', 'analyze', $captureDirectory, '--view', 'resources') + $range) 'ui-resources'
    if ($summary.coverage.complete -ne $true -or $summary.coverage.families.frames -le 0) {
        throw 'Selected range has incomplete WinUI coverage; no performance verdict is possible.'
    }
} catch {
    $failure = $_.Exception.Message
} finally {
    # Stop ETW before closing the target, including on an automation failure.
    if ($captureId -and -not $stopped) {
        try { $null = Invoke-ProfileCommand @('perf', 'stop', $captureId, '--json') 'cleanup-stop' }
        catch { $failure = "$failure; ETW cleanup: $($_.Exception.Message)" }
    }
    if ($process) {
        if (-not $process.HasExited) {
            $null = $process.CloseMainWindow()
            if (-not $process.WaitForExit(5000)) { $process.Kill(); $process.WaitForExit() }
        }
        $process.Dispose()
    }
    $env:WINAPP_CLI_TELEMETRY_OPTOUT = $previousTelemetry
    $metadata['capture_valid'] = $null -eq $failure
    $metadata['failure'] = $failure
    $metadata | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath (Join-Path $OutputDirectory 'metadata.json') -Encoding utf8
}
Write-Output "UI performance artifacts (local only): $OutputDirectory"
if ($failure) { throw $failure }
Write-Output 'Repeated settings navigation captured with complete selected-range coverage. Inspect UI-side elapsed times; this is not an FPS gate.'
