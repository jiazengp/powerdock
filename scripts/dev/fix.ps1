[CmdletBinding()]
param([switch]$Staged)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot '../lib/Common.ps1')

$stagedPaths = @()
if ($Staged) {
    $stagedOutput = @(& git -C $projectRoot diff --cached --name-only -z --diff-filter=ACMRD 2>$null)
    if ($LASTEXITCODE -ne 0) { throw 'git diff --cached failed.' }
    $text = ($stagedOutput -join "`0")
    $stagedPaths = @($text -split "`0" |
        Where-Object { $_ } |
        ForEach-Object { $_.Replace('\', '/') })
}

Push-Location -LiteralPath $projectRoot
try {
    # Regenerate the .resw files first: they are derived from locales/*.json and
    # formatting must never be the reason they drift.
    $resourceInput = -not $Staged -or @($stagedPaths | Where-Object {
            $_ -match '^(locales/|Cargo\.toml$|scripts/build/generate-resources\.ps1$|scripts/lib/(Common|Locales)\.ps1$|build_support/locales\.rs$)'
        }).Count -gt 0
    if ($resourceInput) {
        Invoke-CheckedScript -Path (Join-Path $PSScriptRoot '../build/generate-resources.ps1')
    } else {
        Write-Output 'Generated resources: no staged resource inputs.'
    }

    # `cargo fmt --all` is idempotent and fast locally. Hooks must not rewrite
    # Rust files that are not part of the staged change, so staged mode only
    # verifies them and leaves the fix to an explicit full run.
    $rustFormatFailed = $false
    if ($Staged) {
        $rustInputs = @($stagedPaths | Where-Object {
                $_ -match '\.rs$|^(Cargo\.toml|Cargo\.lock|clippy\.toml|rust-toolchain\.toml)$|^\.cargo/'
            })
        if ($rustInputs.Count -gt 0) {
            & cargo fmt --all -- --check
            if ($LASTEXITCODE -ne 0) {
                Write-Output 'Rust formatting differs. Run scripts/dev/fix.ps1 without -Staged and re-stage the result.'
                $rustFormatFailed = $true
            }
        } else {
            Write-Output 'Rust formatting: no staged Rust inputs.'
        }
    } else {
        & cargo fmt --all
        if ($LASTEXITCODE -ne 0) { throw 'Rust formatting failed.' }
        Write-Output 'Rust formatting applied.'
    }

    if ($Staged) {
        $formatSources = @($stagedPaths | Where-Object {
                $_ -match '^ui/(?!packages/|Generated Files/).+\.(cpp|h)$' -and
                (Test-Path -LiteralPath (Join-Path $projectRoot $_) -PathType Leaf)
            })
        if ($formatSources.Count -gt 0) {
            Invoke-CheckedScript -Path (Join-Path $PSScriptRoot '../build/check-cpp.ps1') `
                -Parameters @{ Fix = $true; FormatSources = $formatSources }
        } else {
            Write-Output 'C++ formatting: no staged C++ files.'
        }
    } else {
        Invoke-CheckedScript -Path (Join-Path $PSScriptRoot '../build/check-cpp.ps1') `
            -Parameters @{ Fix = $true }
    }
    if ($rustFormatFailed) {
        throw 'Rust formatting differs; staged files were not rewritten.'
    }
} finally {
    Pop-Location
}

Write-Output 'Run scripts/dev/check.ps1 to verify the result.'
