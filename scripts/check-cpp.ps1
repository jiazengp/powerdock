[CmdletBinding()]
param(
    [switch]$SkipTidy,
    [switch]$Fix,
    [string]$TlogPath,
    [string[]]$TidySources,
    [string[]]$FormatSources
)

$ErrorActionPreference = 'Stop'
$projectRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
. (Join-Path $PSScriptRoot 'Check-Result.ps1')
Push-Location -LiteralPath $projectRoot
try {
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    if (-not (Test-Path -LiteralPath $vswhere)) {
        throw 'Visual Studio 2026 C++ Build Tools are required.'
    }
    $install = & $vswhere -latest -products '*' -version '[18.0,19.0)' `
        -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    if ($LASTEXITCODE -ne 0 -or -not $install) {
        throw 'Visual Studio C++ toolchain was not found.'
    }
    $install = $install.Trim()
    $llvm = Join-Path $install 'VC\Tools\Llvm\x64\bin'
    $formatter = Join-Path $llvm 'clang-format.exe'
    $tidier = Join-Path $llvm 'clang-tidy.exe'
    if (-not (Test-Path -LiteralPath $formatter)) {
        throw "clang-format was not found: $formatter"
    }

    $nativeSources = @(Get-ChildItem -LiteralPath (Join-Path $projectRoot 'ui') -Recurse -File |
        Where-Object {
            $_.Extension -in '.cpp', '.h' -and
            $_.FullName -notmatch '[\\/](Generated Files|packages|build\.log)[\\/]'
        } | Sort-Object FullName)
    if ($nativeSources.Count -eq 0) {
        throw 'No native frontend sources were found under ui/.'
    }

    # Formatting is cheap and must always be enforced. Hooks may pass only the
    # staged files; full checks still format the whole ui/ tree.
    $formatFiles = if ($PSBoundParameters.ContainsKey('FormatSources')) {
        $requestedFormatFiles = @($FormatSources | ForEach-Object { $_ -split ',' } |
                ForEach-Object { $_.Trim() } | Where-Object { $_ })
        if ($requestedFormatFiles.Count -eq 0) {
            throw 'FormatSources must contain at least one ui/*.cpp or ui/*.h file.'
        }
        foreach ($relative in $requestedFormatFiles) {
            $full = [IO.Path]::GetFullPath((Join-Path $projectRoot $relative))
            $relativePath = [IO.Path]::GetRelativePath($projectRoot, $full)
            if ($relativePath -match '^\.\.([\\/]|$)' -or
                $relativePath -notmatch '^ui[\\/](?!packages[\\/]|Generated Files[\\/]).+\.(cpp|h)$' -or
                -not (Test-Path -LiteralPath $full -PathType Leaf)) {
                throw "clang-format source must be an existing ui/*.cpp or ui/*.h file: $relative"
            }
            Get-Item -LiteralPath $full
        }
    } else {
        $nativeSources
    }
    $formatFiles = @($formatFiles | Sort-Object FullName -Unique)

    $drifted = @()
    foreach ($source in $formatFiles) {
        if ($Fix) {
            & $formatter -i --style=file $source.FullName
            if ($LASTEXITCODE -ne 0) {
                throw "clang-format failed: $($source.Name)"
            }
        } else {
            & $formatter --dry-run --Werror --style=file $source.FullName 2>&1 | Out-Null
            if ($LASTEXITCODE -ne 0) {
                $drifted += $source.FullName
            }
        }
    }
    if ($drifted.Count -gt 0) {
        $drifted | ForEach-Object { Write-Output "format: $($_.Substring($projectRoot.Length + 1))" }
        throw "C++ formatting differs in $($drifted.Count) file(s). Run scripts/fix.ps1."
    }
    if ($Fix) {
        Write-Output "C++ formatting applied: $($formatFiles.Count) files."
        return
    }
    Write-Output "C++ formatting: $($formatFiles.Count) files clean."

    # A NOLINT without a reason is a silent suppression. Require exactly one
    # "NOLINT(rule): reason" or "NOLINTNEXTLINE(rule): reason" form per line.
    # The reason is the rest of the line, so reject another suppression in it:
    # otherwise the second NOLINT escapes the reason requirement.
    $unexplained = [Collections.Generic.List[string]]::new()
    foreach ($source in $nativeSources) {
        $lines = @(Get-Content -LiteralPath $source.FullName)
        for ($lineNumber = 0; $lineNumber -lt $lines.Count; $lineNumber++) {
            $line = $lines[$lineNumber]
            if ($line -notmatch '\bNOLINT') {
                continue
            }
            $suppressions = @([regex]::Matches(
                    $line,
                    '\bNOLINT(?:NEXTLINE)?(?:\(([^)]*)\))?(?::\s*([^/]*))?'))
            if ($suppressions.Count -ne 1) {
                $relative = $source.FullName.Substring($projectRoot.Length + 1)
                $unexplained.Add("${relative}:$($lineNumber + 1): one suppression per line required")
                continue
            }
            $rules = $suppressions[0].Groups[1].Value.Trim()
            $reason = $suppressions[0].Groups[2].Value.Trim()
            if (-not $rules -or
                $rules -notmatch '^[A-Za-z0-9_.-]+(?:,[A-Za-z0-9_.-]+)*$' -or
                -not $reason) {
                $relative = $source.FullName.Substring($projectRoot.Length + 1)
                $unexplained.Add("${relative}:$($lineNumber + 1): $($line.Trim())")
            }
        }
    }
    if ($unexplained.Count -gt 0) {
        $unexplained | ForEach-Object { Write-Output $_ }
        throw "NOLINT needs a reason in the form NOLINT(rule): reason ($($unexplained.Count) place(s)). See STYLE.md section 3.6."
    }

    if ($SkipTidy) {
        return
    }
    if (-not (Test-Path -LiteralPath $tidier)) {
        throw "clang-tidy was not found: $tidier"
    }

    $TidySources = @($TidySources |
        ForEach-Object { $_ -split ',' } |
        ForEach-Object { $_.Trim() } |
        Where-Object { $_ })
    $selectedSources = if ($PSBoundParameters.ContainsKey('TidySources')) {
        if ($TidySources.Count -eq 0) {
            throw 'TidySources must contain at least one ui/*.cpp file.'
        }
        foreach ($relative in $TidySources) {
            $full = [IO.Path]::GetFullPath((Join-Path $projectRoot $relative))
            $relativePath = $full.Substring($projectRoot.Length).TrimStart('\', '/')
            if (-not $relativePath.StartsWith('ui\', [StringComparison]::OrdinalIgnoreCase) -or
                [IO.Path]::GetExtension($full) -ne '.cpp' -or
                -not (Test-Path -LiteralPath $full -PathType Leaf)) {
                throw "clang-tidy source must be an existing ui/*.cpp file: $relative"
            }
            Get-Item -LiteralPath $full
        }
    } else {
        @($nativeSources | Where-Object Extension -eq '.cpp')
    }
    $selectedSources = @($selectedSources | Sort-Object FullName -Unique)
    Write-Output "clang-tidy: $($selectedSources.Count) of $(@($nativeSources | Where-Object Extension -eq '.cpp').Count) translation units selected."
    if ($selectedSources.Count -eq 0) {
        return
    }
    Invoke-CheckedScript -Path (Join-Path $PSScriptRoot 'test-cpp-workflow.ps1') `
        -Parameters @{ LlvmDirectory = $llvm } | Out-Host
    # clang-tidy runs after the WinUI build, because MSBuild's command log is the
    # only available source of exact compiler arguments for this project.
    $databaseParameters = @{ CompilerPath = (Join-Path $llvm 'clang-cl.exe') }
    if ($TlogPath) { $databaseParameters.TlogPath = $TlogPath }
    Invoke-CheckedScript -Path (Join-Path $PSScriptRoot 'New-CompileCommands.ps1') `
        -Parameters $databaseParameters | Out-Host
    $diagnostics = [Collections.Generic.List[string]]::new()
    $toolFailed = $false
    foreach ($source in $selectedSources) {
        Write-Output "clang-tidy: checking $($source.Name)"
        $output = @(& $tidier -p (Join-Path $projectRoot 'target\clang-tidy') `
                --extra-arg=-D_XM_NO_INTRINSICS_ $source.FullName 2>&1)
        $exitCode = $LASTEXITCODE
        # clang-tidy can exit 0 while printing a diagnostic, and driver errors
        # can be top-level ("error: ...") rather than "file:line: ...". Match
        # the diagnostic prefix itself; the "N warnings generated" summary and
        # "Suppressed ..." footer are normal output, not findings.
        $findings = @($output | Where-Object {
                "$_" -match '(?i)(^|\s)(warning|error):\s|clang-diagnostic-'
            })
        if ($exitCode -ne 0 -or $findings.Count -gt 0) {
            $toolFailed = $true
            $diagnostics.Add("$($source.Name): clang-tidy exited $exitCode")
            $output | ForEach-Object { $diagnostics.Add($_) }
        }
    }
    if ($toolFailed) {
        $diagnostics | ForEach-Object { Write-Output $_ }
        throw 'clang-tidy reported findings or failed to run. See STYLE.md for the policy.'
    }
    Write-Output 'clang-tidy: no findings.'
} finally {
    Pop-Location
}
