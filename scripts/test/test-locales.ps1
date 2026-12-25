[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot '../lib/Common.ps1')
$root = $projectRoot
$targetRoot = Join-Path $root 'target'
$fixture = New-TemporaryDirectory -Parent $targetRoot -Prefix 'locale-tests-'
$null = New-Item -ItemType Directory -Path (Join-Path $fixture 'scripts/build'), (Join-Path $fixture 'scripts/lib'), (Join-Path $fixture 'locales') -Force
Copy-Item -LiteralPath (Join-Path $PSScriptRoot '../build/generate-resources.ps1') -Destination (Join-Path $fixture 'scripts/build/generate-resources.ps1')
Copy-Item -LiteralPath (Join-Path $PSScriptRoot '../lib/Common.ps1') -Destination (Join-Path $fixture 'scripts/lib/Common.ps1')
Copy-Item -LiteralPath (Join-Path $PSScriptRoot '../lib/Locales.ps1') -Destination (Join-Path $fixture 'scripts/lib/Locales.ps1')
$generator = Join-Path $fixture 'scripts/build/generate-resources.ps1'
$outputs = @('ui/Strings/en-US/Resources.resw', 'ui/Strings/zh-CN/Resources.resw', 'ui/Generated Files/ProductVersion.g.h')
$fixtureVersion = '0.0.0-fixture'
$validEn = @{_version=1;Battery='%{name}: %{percent}%';Literal='A & B < C';NoParameters='PowerDock'}
$validZh = @{_version=1;Battery='%{percent}% · %{name} %{name}';Literal='甲 & 乙 < 丙';NoParameters='电量'}
function Write-Fixture {
    param($English, $Chinese, [string]$Version='')
    if (-not $Version) { $Version = $fixtureVersion }
    $English | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $fixture 'locales/en-US.json') -Encoding utf8
    $Chinese | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $fixture 'locales/zh-CN.json') -Encoding utf8
    "[package]`nversion = `"$Version`"" | Set-Content -LiteralPath (Join-Path $fixture 'Cargo.toml') -Encoding utf8
}
function Assert-Rejected {
    param($English, $Chinese, [string]$Expected, [string]$Version='')
    if (-not $Version) { $Version = $fixtureVersion }
    Write-Fixture -English $English -Chinese $Chinese -Version $Version
    foreach ($output in $outputs) {
        $path = Join-Path $fixture $output
        New-Item -ItemType Directory -Path (Split-Path -Parent $path) -Force | Out-Null
        Set-Content -LiteralPath $path -Value 'unchanged output sentinel' -Encoding utf8
    }
    $before = @($outputs | ForEach-Object { (Get-FileHash -LiteralPath (Join-Path $fixture $_)).Hash })
    $failure = $null
    try { & $generator | Out-Null } catch { $failure = $_.Exception.Message }
    if (-not $failure -or $failure -notmatch $Expected) { throw "Expected rejection '$Expected', received '$failure'" }
    $after = @($outputs | ForEach-Object { (Get-FileHash -LiteralPath (Join-Path $fixture $_)).Hash })
    if (Compare-Object $before $after -SyncWindow 0) { throw "Invalid input changed generated output: $failure" }
}
try {
    Write-Fixture -English $validEn -Chinese $validZh
    & $generator
    foreach ($language in @('en-US', 'zh-CN')) {
        [xml]$resw = Get-Content -LiteralPath (Join-Path $fixture "ui/Strings/$language/Resources.resw") -Raw
        $source = if ($language -eq 'en-US') { $validEn } else { $validZh }
        if ($resw.root.data.Count -ne 3) { throw 'Incorrect resource count' }
        foreach ($entry in $resw.root.data) {
            if ($entry.value -cne $source[$entry.name]) { throw "Resource text changed: $language/$($entry.name)" }
        }
    }
    $header = Get-Content -LiteralPath (Join-Path $fixture $outputs[2]) -Raw
    $version = ($fixtureVersion.Split('-')[0]).Split('.')
    $expectedVersion = 'PD_FILE_VERSION {0},{1},{2},0' -f $version[0], $version[1], $version[2]
    if ($header -notmatch 'PD_FILE_FLAGS 0x2L' -or $header -notmatch [regex]::Escape($expectedVersion)) { throw 'Prerelease version metadata changed' }

    $cases = @(
        @{Value=@{_version=1;Other='text'};Expected='zh-CN: keys differ'},
        @{Value=@{_version=1;Battery='%{name}';Literal='text';NoParameters='text'};Expected='zh-CN/Battery: placeholders differ'},
        @{Value=@{_version=1;Battery='   ';Literal='text';NoParameters='text'};Expected='zh-CN/Battery: expected a nonempty string'},
        @{Value=@{_version=1;Battery=15;Literal='text';NoParameters='text'};Expected='zh-CN/Battery: expected a nonempty string'},
        @{Value=@{_version=2;Battery='text'};Expected='zh-CN: _version must be 1'},
        @{Value=@{Battery='text'};Expected='zh-CN: _version must be 1'},
        @{Value=@{_version=1};Expected='zh-CN: catalog has no translations'}
    )
    foreach ($case in $cases) { Assert-Rejected -English $validEn -Chinese $case.Value -Expected $case.Expected }
    foreach ($template in @('%{', '%{name', '%{}', '%{na me}', '%{0name}', '%{%{name}}', "%{name`n}")) {
        $invalid = $validZh.Clone()
        $invalid.Battery = $template
        Assert-Rejected -English $validEn -Chinese $invalid -Expected 'zh-CN/Battery: (unclosed|invalid) placeholder'
    }
    $invalidEnglish = $validEn.Clone()
    $invalidEnglish.Battery = '%{name'
    Assert-Rejected -English $invalidEnglish -Chinese $validZh -Expected 'en-US/Battery: unclosed placeholder'
    Assert-Rejected -English $validEn -Chinese $validZh -Version 'invalid' -Expected 'Cannot read product version'
    @'
{
  "_version": 1,
  "Battery": "%{name}: %{percent}%",
  "Battery": "duplicate"
}
'@ | Set-Content -LiteralPath (Join-Path $fixture 'locales/en-US.json') -Encoding utf8
    $failure = $null
    try { & $generator | Out-Null } catch { $failure = $_.Exception.Message }
    if ($failure -notmatch "en-US: duplicate key 'Battery'") {
        throw "Expected duplicate-key rejection, received '$failure'"
    }
    Write-Output 'Locale generation passed: valid XML, matching parameters, invalid inputs rejected without output changes.'
} finally {
    Remove-TemporaryDirectory -Path $fixture -Parent $targetRoot -Prefix 'locale-tests-'
}
