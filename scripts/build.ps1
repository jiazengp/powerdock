[CmdletBinding()]
param(
    [string]$TargetDirectory,
    [switch]$SkipTidy,
    [switch]$Full
)

$ErrorActionPreference = 'Stop'
$projectRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
. (Join-Path $PSScriptRoot 'Check-Result.ps1')

$checkParameters = @{}
if ($Full) { $checkParameters.Full = $true }
Invoke-CheckedScript -Path (Join-Path $PSScriptRoot 'check.ps1') -Parameters $checkParameters

Push-Location -LiteralPath $projectRoot
try {
    $buildArguments = @('build', '--locked', '--release')
    if ($TargetDirectory) {
        $TargetDirectory = [IO.Path]::GetFullPath($TargetDirectory)
        $buildArguments += @('--target-dir', $TargetDirectory)
    }
    & cargo @buildArguments
    if ($LASTEXITCODE -ne 0) { throw 'Rust release build failed.' }
} finally {
    Pop-Location
}

$uiArguments = @{ Configuration = 'Release' }
if ($TargetDirectory) { $uiArguments.OutputDirectory = Join-Path $TargetDirectory 'release/ui' }
Invoke-CheckedScript -Path (Join-Path $PSScriptRoot 'build-ui.ps1') -Parameters $uiArguments
Invoke-CheckedScript -Path (Join-Path $PSScriptRoot 'collect-licenses.ps1')

if ($SkipTidy) {
    return
}

# MSBuild's command log is the only reliable source of this project's exact
# compiler arguments. A full pass is required for shared inputs; a local pass
# may select the changed ui/*.cpp files. CI and -Full always run every TU.
$forceFull = $Full.IsPresent -or [bool]($env:CI -and $env:CI -ne '0' -and $env:CI -ne 'false')
$tidyParameters = @{}
if ($TargetDirectory) {
    $tidyParameters.TlogPath = Join-Path $TargetDirectory 'release/ui-obj/PowerDockUI.tlog/CL.command.1.tlog'
}
if (-not $forceFull) {
    # `git diff HEAD` includes staged and unstaged edits. Untracked sources are
    # added separately. A deleted translation unit is kept in the list so the
    # missing-path check below chooses a full pass.
    $changes = @(& git -C $projectRoot diff HEAD --name-only --diff-filter=ACMRD 2>$null)
    if ($LASTEXITCODE -ne 0) {
        throw 'git diff failed; refusing to guess which translation units changed.'
    }
    $untracked = @(& git -C $projectRoot ls-files --others --exclude-standard 2>$null)
    if ($LASTEXITCODE -ne 0) {
        throw 'git ls-files failed; refusing to guess which translation units changed.'
    }
    $allChanges = @(@($changes) + @($untracked))
    $uiChanges = @($allChanges |
        Where-Object { $_ -match '^ui/' } |
        ForEach-Object { $_.Replace('\', '/') } |
        Sort-Object -Unique)
    $tidyConfigChanges = @($allChanges | Where-Object {
            $_ -eq '.clang-tidy' -or
            $_ -match '^scripts/(build|build-ui|check-cpp|Check-Result|New-CompileCommands)\.ps1$' -or
            $_ -match '^Directory\.Build\.(props|targets)$'
        })
    $globalChange = @($uiChanges | Where-Object {
            $_ -notmatch '^ui/[^/]+\.cpp$' -or
            -not (Test-Path -LiteralPath (Join-Path $projectRoot $_) -PathType Leaf)
        }).Count -gt 0
    if ($uiChanges.Count -eq 0 -and $tidyConfigChanges.Count -eq 0) {
        Write-Output '[skip] clang-tidy: no ui/ or lint changes since HEAD (use -Full to force)'
        return
    }
    if ($tidyConfigChanges.Count -gt 0) {
        $forceFull = $true
    } elseif (-not $globalChange) {
        $tidyParameters.TidySources = $uiChanges
    }
}

$stopwatch = [Diagnostics.Stopwatch]::StartNew()
Invoke-CheckedScript -Path (Join-Path $PSScriptRoot 'check-cpp.ps1') -Parameters $tidyParameters
$stopwatch.Stop()
Write-Output ("[ ok ] clang-tidy: {0:N1}s" -f $stopwatch.Elapsed.TotalSeconds)
