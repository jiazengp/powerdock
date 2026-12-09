[CmdletBinding()]
param(
    [switch]$Full,
    [switch]$Staged,
    [switch]$SkipCpp,
    [switch]$SkipDependencies
)

# Fast language checks are cheap enough that local runs do not need a
# fingerprint cache. Dependency policy may fetch the RustSec advisory database
# on first use; clang-tidy is the only check filtered by changed translation
# unit because it takes minutes.

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot '../lib/Common.ps1')

$continuousIntegration = [bool]($env:CI -and $env:CI -ne '0' -and $env:CI -ne 'false')
if ($Full -and $Staged) { throw '-Full and -Staged cannot be combined.' }
$useStagedInputs = $Staged -and -not $continuousIntegration
if ($Full -or $continuousIntegration) {
    Write-Output 'Checks: full pass.'
} else {
    Write-Output 'Checks: local pass.'
}

$rustPaths = @()
$cppPaths = @()
$cppCheckPaths = @()
$contractPaths = @()
$localePaths = @()
$dependencyPaths = @()
$workflowPaths = @()
$fullCppFormat = $false
if ($useStagedInputs) {
    $stagedOutput = @(& git -C $projectRoot diff --cached --name-only -z --diff-filter=ACMRD 2>$null)
    if ($LASTEXITCODE -ne 0) { throw 'git diff --cached failed.' }
    $text = ($stagedOutput -join "`0")
    $all = @($text -split "`0" | Where-Object { $_ } | ForEach-Object { $_.Replace('\', '/') })
    $rustPaths = @($all | Where-Object { $_ -match '^(src/|build\.rs$|build_support/|Cargo\.toml$|Cargo\.lock$|clippy\.toml$|\.?rustfmt\.toml$|rust-toolchain\.toml$|\.cargo/|locales/)' })
    $cppPaths = @($all | Where-Object {
            $_ -match '^ui/(?!packages/|Generated Files/).+\.(cpp|h)$' -and
            (Test-Path -LiteralPath (Join-Path $projectRoot $_) -PathType Leaf)
        })
    $cppConfigurationPaths = @($all | Where-Object { $_ -match '^(\.clang-format|scripts/build/check-cpp\.ps1)$' })
    $cppCheckPaths = @($cppPaths) + @($cppConfigurationPaths)
    $fullCppFormat = $cppConfigurationPaths.Count -gt 0
    $contractPaths = @($all | Where-Object { $_ -match '^ui/.*\.(cpp|h)$' })
    $localePaths = @($all | Where-Object { $_ -match '^(locales/|ui/.*\.(xaml|cpp|h)$|Cargo\.toml$|scripts/(build/generate-resources|test/(test-locales|test-ui-strings)|lib/(Common|Locales))\.ps1$|build_support/locales\.rs$)' })
    $dependencyPaths = @($all | Where-Object { $_ -match '^(Cargo\.toml$|Cargo\.lock$|deny\.toml$|THIRD_PARTY_NOTICES\.md$|vendor/)' })
    $workflowPaths = @($all | Where-Object { $_ -match '^(lefthook\.yml|performance-budgets\.json|\.github/workflows/ci\.yml|scripts/(dev/(check|fix|install-hooks)|build/(build|check-cpp|New-CompileCommands)|lib/Common|test/(test-check-workflow|test-performance-workflow)|performance/(test-performance|Performance-Results|measure-runtime|profile-ui))\.ps1)$' })
}

function Test-RunGroup {
    param([string]$Name, [string[]]$Paths)
    if (-not $useStagedInputs) { return $true }
    if ($Paths.Count -eq 0) {
        # Keep status text out of the return value: `if (Test-RunGroup ...)`
        # treats any emitted string as a truthy result.
        Write-Host "[skip] ${Name}: no staged inputs"
        return $false
    }
    return $true
}

Push-Location -LiteralPath $projectRoot
try {
    if (Test-RunGroup -Name 'workflow' -Paths $workflowPaths) {
        Invoke-CheckedScript -Path (Join-Path $PSScriptRoot '../test/test-check-workflow.ps1')
        Invoke-CheckedScript -Path (Join-Path $PSScriptRoot '../test/test-performance-workflow.ps1')
    }

    if (Test-RunGroup -Name 'locales' -Paths $localePaths) {
        $stopwatch = [Diagnostics.Stopwatch]::StartNew()
        Invoke-CheckedScript -Path (Join-Path $PSScriptRoot '../test/test-locales.ps1')
        Invoke-CheckedScript -Path (Join-Path $PSScriptRoot '../test/test-ui-strings.ps1')
        Write-Output ("[ ok ] locales: {0:N1}s" -f $stopwatch.Elapsed.TotalSeconds)
    }

    if (Test-RunGroup -Name 'rust' -Paths $rustPaths) {
        $stopwatch = [Diagnostics.Stopwatch]::StartNew()
        & cargo fmt --check
        if ($LASTEXITCODE -ne 0) { throw 'Rust formatting check failed.' }
        & cargo clippy --locked --all-targets -- -D warnings
        if ($LASTEXITCODE -ne 0) { throw 'Rust static analysis failed.' }
        & cargo test --locked
        if ($LASTEXITCODE -ne 0) { throw 'Rust tests failed.' }
        Write-Output ("[ ok ] rust: {0:N1}s" -f $stopwatch.Elapsed.TotalSeconds)
    } elseif ($contractPaths.Count -gt 0) {
        & cargo test --locked frontend_json_reads_match_the_host_paths_and_types
        if ($LASTEXITCODE -ne 0) { throw 'Rust/WinUI JSON contract check failed.' }
        Write-Output '[ ok ] rust-contract: frontend JSON paths and types'
    }

    if ($SkipCpp) {
        Write-Output '[skip] cpp-format: -SkipCpp'
    } elseif (Test-RunGroup -Name 'cpp-format' -Paths $cppCheckPaths) {
        $stopwatch = [Diagnostics.Stopwatch]::StartNew()
        $cppParameters = @{ SkipTidy = $true }
        if ($useStagedInputs -and -not $fullCppFormat) {
            $cppParameters.FormatSources = @($cppPaths)
        }
        Invoke-CheckedScript -Path (Join-Path $PSScriptRoot '../build/check-cpp.ps1') `
            -Parameters $cppParameters
        Write-Output ("[ ok ] cpp-format: {0:N1}s" -f $stopwatch.Elapsed.TotalSeconds)
    }

    if ($SkipDependencies) {
        Write-Output '[skip] dependencies: -SkipDependencies'
    } elseif (Test-RunGroup -Name 'dependencies' -Paths $dependencyPaths) {
        $stopwatch = [Diagnostics.Stopwatch]::StartNew()
        $deny = Get-Command cargo-deny -ErrorAction SilentlyContinue
        if (-not $deny) {
            # `cargo install` writes here even when the shell PATH omits it.
            $installed = Join-Path $env:USERPROFILE '.cargo\bin\cargo-deny.exe'
            if (Test-Path -LiteralPath $installed) { $deny = $installed }
        }
        if (-not $deny) {
            throw 'cargo-deny is required. Install it with: cargo install cargo-deny --version 0.22.3 --locked'
        }
        $denyVersion = (& $deny --version) -join ' '
        if ($LASTEXITCODE -ne 0 -or $denyVersion -notmatch '\b0\.22\.3\b') {
            throw "cargo-deny 0.22.3 is required (found: $denyVersion). Install it with: cargo install cargo-deny --version 0.22.3 --locked --force"
        }
        $denyArguments = @('--locked')
        if ($useStagedInputs) {
            $denyArguments += '--offline'
            Write-Output 'Dependency policy: cached advisory database; pre-push/CI refresh it online.'
        }
        $denyArguments += 'check'
        & $deny @denyArguments
        if ($LASTEXITCODE -ne 0) { throw 'Dependency policy check failed.' }
        Write-Output ("[ ok ] dependencies: {0:N1}s" -f $stopwatch.Elapsed.TotalSeconds)
    }
} finally {
    Pop-Location
}
