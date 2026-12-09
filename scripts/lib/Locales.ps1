function Get-Placeholders {
    param([string]$Text, [string]$Location)
    $names = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    $offset = 0
    while (($start = $Text.IndexOf('%{', $offset, [StringComparison]::Ordinal)) -ge 0) {
        $end = $Text.IndexOf('}', $start + 2)
        if ($end -lt 0) { throw "${Location}: unclosed placeholder" }
        $name = $Text.Substring($start + 2, $end - $start - 2)
        if ($name -cnotmatch '\A[A-Za-z_][A-Za-z0-9_]*\z') { throw "${Location}: invalid placeholder %{$name}" }
        [void]$names.Add($name)
        $offset = $end + 1
    }
    # Preserve the set even when it is empty or contains one item.
    return ,$names
}

function Get-LocaleCatalog {
    param([Parameter(Mandatory)][string]$Root)

    $catalogs = [ordered]@{}
    $baseline = $null
    foreach ($language in @('en-US', 'zh-CN')) {
        $catalogPath = Join-Path $Root "locales\$language.json"
        $rawCatalog = Get-Content -LiteralPath $catalogPath -Raw -Encoding utf8
        $document = [Text.Json.JsonDocument]::Parse($rawCatalog)
        try {
            $seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
            foreach ($property in $document.RootElement.EnumerateObject()) {
                if (-not $seen.Add($property.Name)) {
                    throw "${language}: duplicate key '$($property.Name)'"
                }
            }
        } finally {
            $document.Dispose()
        }
        $strings = $rawCatalog | ConvertFrom-Json -AsHashtable
        if ($strings -isnot [Collections.IDictionary]) { throw "${language}: expected a JSON object" }
        if ($strings['_version'] -isnot [long] -or $strings['_version'] -ne 1) { throw "${language}: _version must be 1" }
        $keys = @($strings.Keys | Where-Object { $_ -cne '_version' } | Sort-Object -CaseSensitive)
        if (-not $keys.Count) { throw "${language}: catalog has no translations" }
        if ($null -ne $baseline) {
            $difference = @(Compare-Object $baseline $keys -CaseSensitive)
            if ($difference.Count) { throw "${language}: keys differ from en-US: $($difference.InputObject -join ', ')" }
        }
        foreach ($key in $keys) {
            if ($strings[$key] -isnot [string] -or [string]::IsNullOrWhiteSpace($strings[$key])) { throw "${language}/${key}: expected a nonempty string" }
            $names = Get-Placeholders -Text $strings[$key] -Location "$language/$key"
            if ($null -ne $baseline) {
                $expected = Get-Placeholders -Text $catalogs['en-US'][$key] -Location "en-US/$key"
                if (-not $names.SetEquals($expected)) { throw "${language}/${key}: placeholders differ from en-US" }
            }
        }
        $catalogs[$language] = $strings
        if ($null -eq $baseline) { $baseline = $keys }
    }
    return [pscustomobject]@{ Catalogs = $catalogs; Keys = $baseline }
}
