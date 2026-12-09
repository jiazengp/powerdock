[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot '../lib/Common.ps1')
. (Join-Path $PSScriptRoot '../lib/Locales.ps1')
$root = $projectRoot
$locale = Get-LocaleCatalog -Root $root
$catalogs = [Collections.Generic.Dictionary[string, Collections.Generic.HashSet[string]]]::new(
    [StringComparer]::Ordinal)
foreach ($language in $locale.Catalogs.Keys) {
    $strings = $locale.Catalogs[$language]
    $keys = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    foreach ($key in $strings.Keys) {
        if ($key -cne '_version') {
            [void]$keys.Add($key)
        }
    }
    $catalogs[$language] = $keys
}

# Static references that the WinUI frontend resolves through Text/Format or
# ApplyLabels. Dynamic keys are deliberately not guessed: this check only
# enforces literals that must exist in both catalogs.
$patterns = @(
    'Tag\s*=\s*"loc:(?<key>[A-Za-z][A-Za-z0-9_]*)"',
    '\bText\(\s*L"(?<key>[A-Za-z][A-Za-z0-9_]*)"\s*\)',
    '\bFormat\(\s*L"(?<key>[A-Za-z][A-Za-z0-9_]*)"',
    '\bappend\(\s*L"[^"]*"\s*,\s*L"(?<key>[A-Za-z][A-Za-z0-9_]*)"'
)
$sources = @(Get-ChildItem -LiteralPath (Join-Path $root 'ui') -Recurse -File |
    Where-Object {
        $_.Extension -in '.xaml', '.cpp', '.h' -and
        $_.FullName -notmatch '[\\/](Generated Files|packages)[\\/]'
    } | Sort-Object FullName)
if ($sources.Count -eq 0) {
    throw 'No WinUI sources were found for the resource-key check.'
}

$references = [Collections.Generic.List[object]]::new()
foreach ($source in $sources) {
    $lines = @(Get-Content -LiteralPath $source.FullName)
    for ($lineNumber = 0; $lineNumber -lt $lines.Count; $lineNumber++) {
        foreach ($pattern in $patterns) {
            foreach ($match in [regex]::Matches($lines[$lineNumber], $pattern)) {
                $references.Add([pscustomobject]@{
                        Key  = $match.Groups['key'].Value
                        File = $source.FullName.Substring($root.Length + 1)
                        Line = $lineNumber + 1
                    })
            }
        }
    }
}

$failures = [Collections.Generic.List[string]]::new()
foreach ($reference in $references) {
    foreach ($language in @('en-US', 'zh-CN')) {
        if (-not $catalogs[$language].Contains($reference.Key)) {
            $failures.Add(
                "$($reference.File):$($reference.Line): $language has no '$($reference.Key)'")
        }
    }
}
if ($failures.Count -gt 0) {
    $failures | Sort-Object -Unique | ForEach-Object { Write-Output $_ }
    throw "WinUI resource literals must exist in both locale catalogs ($($failures.Count) missing)."
}
Write-Output "WinUI resource keys: $($references.Count) literal references, all present in both catalogs."
