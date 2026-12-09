[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$projectRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$fixture = Join-Path $projectRoot ('target/check-workflow-tests-' + [guid]::NewGuid().ToString('N'))
$previousCi = $env:CI
$previousExitCode = $global:LASTEXITCODE
$caseCount = 0

function Assert-CheckSelection {
    param(
        [string]$Name,
        [string[]]$StagedPaths,
        [string[]]$Expected,
        [string[]]$Forbidden = @(),
        [switch]$Ci,
        [string]$FailCommand
    )

    function git {
        $global:LASTEXITCODE = 0
        $StagedPaths -join "`0"
    }
    function cargo {
        $command = 'cargo ' + ($args -join ' ')
        Write-Output $command
        $global:LASTEXITCODE = if ($command -eq $FailCommand) { 7 } else { 0 }
    }
    function cargo-deny {
        $global:LASTEXITCODE = 0
        if ($args -contains '--version') {
            Write-Output 'cargo-deny 0.22.3'
        } else {
            Write-Output ('cargo-deny ' + ($args -join ' '))
        }
    }

    $env:CI = if ($Ci) { 'true' } else { 'false' }
    $failure = $null
    $output = [Collections.Generic.List[string]]::new()
    try {
        & (Join-Path $fixture 'scripts/check.ps1') -Staged 6>&1 |
            ForEach-Object { $output.Add("$_") }
    } catch {
        $failure = $_.Exception.Message
    }
    $text = $output -join "`n"
    foreach ($pattern in $Expected) {
        if ($text -notmatch "(?m)$pattern") { throw "${Name}: missing '$pattern' in output:`n$text" }
    }
    foreach ($pattern in $Forbidden) {
        if ($text -match "(?m)$pattern") { throw "${Name}: unexpected '$pattern' in output:`n$text" }
    }
    if ($FailCommand) {
        if ($failure -ne 'Rust/WinUI JSON contract check failed.') {
            throw "${Name}: contract failure was not propagated: $failure"
        }
    } elseif ($failure) {
        throw "${Name}: $failure"
    }
    $script:caseCount++
}

try {
    New-Item -ItemType Directory -Path (Join-Path $fixture 'scripts'), (Join-Path $fixture 'ui') -Force | Out-Null
    foreach ($name in @('check.ps1', 'Check-Result.ps1')) {
        Copy-Item -LiteralPath (Join-Path $PSScriptRoot $name) -Destination (Join-Path $fixture "scripts/$name")
    }
    foreach ($name in @('test-locales', 'test-ui-strings', 'test-check-workflow', 'test-performance-workflow')) {
        Set-Content -LiteralPath (Join-Path $fixture "scripts/$name.ps1") -Value "Write-Output '$name fixture'" -Encoding utf8
    }
    Set-Content -LiteralPath (Join-Path $fixture 'ui/ContractReader.cpp') -Value '' -Encoding utf8
    Set-Content -LiteralPath (Join-Path $fixture 'scripts/check-cpp.ps1') -Encoding utf8 -Value @'
param([switch]$SkipTidy, [string[]]$FormatSources)
if ($PSBoundParameters.ContainsKey('FormatSources')) {
    Write-Output ('cpp-format selected ' + ($FormatSources -join ','))
} else {
    Write-Output 'cpp-format all'
}
'@

    Assert-CheckSelection -Name 'documentation skips tools' -StagedPaths README.md -Expected '\[skip\] rust:' -Forbidden '^cargo |cargo-deny |cpp-format (all|selected)'
    Assert-CheckSelection -Name 'performance policy checks workflow only' -StagedPaths performance-budgets.json -Expected 'test-performance-workflow fixture' -Forbidden '^cargo |cargo-deny |cpp-format (all|selected)'
    Assert-CheckSelection -Name 'format configuration checks all C++' -StagedPaths .clang-format -Expected '^cpp-format all' -Forbidden '^cargo |cargo-deny |cpp-format selected'
    Assert-CheckSelection -Name 'C++ analyzer script checks all C++' -StagedPaths scripts/check-cpp.ps1 -Expected '^cpp-format all', 'test-check-workflow fixture' -Forbidden 'cpp-format selected'
    Assert-CheckSelection -Name 'frontend checks its JSON contract' -StagedPaths ui/ContractReader.cpp -Expected 'cargo test --locked frontend_json_reads_match_the_host_paths_and_types', 'cpp-format selected ui/ContractReader.cpp' -Forbidden 'cargo clippy|cargo fmt|cargo-deny '
    Assert-CheckSelection -Name 'Rust checks include all tests once' -StagedPaths src/main.rs -Expected 'cargo fmt --check', 'cargo clippy --locked --all-targets (?:-- )?-D warnings', 'cargo test --locked' -Forbidden 'cargo test --locked frontend_json_reads_match_the_host_paths_and_types|cargo-deny '
    Assert-CheckSelection -Name 'rustfmt configuration checks Rust' -StagedPaths rustfmt.toml -Expected 'cargo fmt --check', 'cargo test --locked' -Forbidden 'cpp-format (all|selected)|cargo-deny '
    Assert-CheckSelection -Name 'staged dependency policy stays offline' -StagedPaths deny.toml -Expected 'cargo-deny --locked --offline check' -Forbidden '^cargo |cpp-format (all|selected)'
    Assert-CheckSelection -Name 'CI ignores staged selection' -StagedPaths README.md -Ci -Expected 'test-check-workflow fixture', 'cargo clippy --locked --all-targets (?:-- )?-D warnings', 'cpp-format all', 'cargo-deny --locked check' -Forbidden 'cargo-deny --locked --offline'
    Assert-CheckSelection -Name 'contract failure stops checking' -StagedPaths ui/ContractReader.cpp -Expected 'cargo test --locked frontend_json_reads_match_the_host_paths_and_types' -Forbidden 'cpp-format selected|cargo-deny ' -FailCommand 'cargo test --locked frontend_json_reads_match_the_host_paths_and_types'
    Write-Output "Check workflow: $caseCount selection and failure cases passed."
} finally {
    $env:CI = $previousCi
    $global:LASTEXITCODE = $previousExitCode
    $resolved = [IO.Path]::GetFullPath($fixture)
    $expectedParent = [IO.Path]::GetFullPath((Join-Path $projectRoot 'target'))
    if ((Split-Path -Parent $resolved) -ne $expectedParent -or
        (Split-Path -Leaf $resolved) -notmatch '^check-workflow-tests-[0-9a-f]{32}$') {
        throw 'Unexpected check workflow cleanup path.'
    }
    if (Test-Path -LiteralPath $resolved) {
        Remove-Item -LiteralPath $resolved -Recurse -Force
    }
}
