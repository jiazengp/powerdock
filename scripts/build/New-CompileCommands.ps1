[CmdletBinding()]
param(
    [string]$TlogPath,
    [string]$OutputPath,
    [string]$CompilerPath = 'clang-cl.exe'
)

# Generates compile_commands.json for clang-tidy from MSBuild's CL.command.1.tlog.
#
# MSBuild 17.8+ has a native `ClangTidy` target, but its default analyzer set
# reports third-party C++/WinRT headers and it does not expose the changed-TU
# selection used by this repository. This adapter deliberately stays small: it
# reuses the exact command lines produced by the real build instead of adding a
# second build system or maintaining a hand-written compilation database.

$ErrorActionPreference = 'Stop'
$projectRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
if (-not $TlogPath) {
    $TlogPath = Join-Path $projectRoot 'ui\obj\x64\Release\PowerDockUI.tlog\CL.command.1.tlog'
}
if (-not $OutputPath) {
    $OutputPath = Join-Path $projectRoot 'target\clang-tidy\compile_commands.json'
}
if (-not (Test-Path -LiteralPath $TlogPath)) {
    throw "MSBuild command log not found: $TlogPath. Run scripts/build/build-ui.ps1 first."
}

if (-not ('PowerDock.CompileCommandLine' -as [type])) {
    # Use Windows' own quoting rules, including escaped quotes in /D values.
    Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
namespace PowerDock {
    public static class CompileCommandLine {
        [DllImport("shell32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        private static extern IntPtr CommandLineToArgvW(string text, out int count);
        [DllImport("kernel32.dll")]
        private static extern IntPtr LocalFree(IntPtr memory);
        public static string[] Split(string text) {
            IntPtr memory = CommandLineToArgvW(text, out int count);
            if (memory == IntPtr.Zero) throw new Win32Exception();
            try {
                var arguments = new string[count];
                for (int i = 0; i < count; i++)
                    arguments[i] = Marshal.PtrToStringUni(Marshal.ReadIntPtr(memory, i * IntPtr.Size));
                return arguments;
            } finally { LocalFree(memory); }
        }
    }
}
'@
}

$root = [IO.Path]::GetFullPath($projectRoot).TrimEnd('\')
$lines = (Get-Content -LiteralPath $TlogPath -Raw) -split "`r?`n"
$entries = [Collections.Generic.List[object]]::new()
for ($index = 0; $index -lt $lines.Count; $index++) {
    if (-not $lines[$index].StartsWith('^')) {
        continue
    }
    $source = $lines[$index].Substring(1).Trim()
    if (-not $source.StartsWith($root, [StringComparison]::OrdinalIgnoreCase)) {
        continue
    }
    $relative = $source.Substring($root.Length).TrimStart('\')
    if ($relative -notmatch '^ui\\(?!(Generated Files|packages|obj|x64)\\)(?:[^\\]+\\)*[^\\]+\.(cpp|cxx)$' -or
        -not (Test-Path -LiteralPath (Join-Path $root $relative) -PathType Leaf)) {
        continue
    }
    $command = $lines[++$index]
    $kept = [Collections.Generic.List[string]]::new()
    $kept.Add($CompilerPath)
    $arguments = [PowerDock.CompileCommandLine]::Split('clang-cl.exe ' + $command)
    # clang-cl understands MSVC's /I, /D, /std, /W4 and /WX. Only remove
    # build outputs, MSVC-only options and the incompatible MSVC PCH.
    for ($argumentIndex = 1; $argumentIndex -lt $arguments.Count; $argumentIndex++) {
        $argument = $arguments[$argumentIndex]
        if ($argument -match '^/(Fo|Fd|Fp|FU|sourceDependencies)(.*)$') {
            if (-not $Matches[2]) { $argumentIndex++ }
            continue
        }
        if ($argument -match '^/(Yu|Yc).*|^/(c|GL|Gm-|Zm\d+|analyze[+-]|nologo|FC|showIncludes)$|^/diagnostics:') {
            continue
        }
        if ($argument -match '^/external:' -and $argument -notmatch '^/external:(I|W\d)') {
            continue
        }
        if ($argument -match '^/I(.*)$') {
            $include = $Matches[1]
            if (-not $include) { $include = $arguments[++$argumentIndex] }
            $resolvedInclude = [IO.Path]::GetFullPath($include, (Join-Path $root 'ui'))
            $generated = [IO.Path]::GetFullPath((Join-Path $root 'ui/Generated Files'))
            $packages = [IO.Path]::GetFullPath((Join-Path $root 'ui/packages'))
            # clang diagnostics must treat generated/NuGet headers like SDK
            # headers, while handwritten ui/*.h remain user code.
            if ($resolvedInclude.Equals($generated, [StringComparison]::OrdinalIgnoreCase) -or
                $resolvedInclude.StartsWith($generated + '\', [StringComparison]::OrdinalIgnoreCase) -or
                $resolvedInclude.Equals($packages, [StringComparison]::OrdinalIgnoreCase) -or
                $resolvedInclude.StartsWith($packages + '\', [StringComparison]::OrdinalIgnoreCase)) {
                $argument = "/external:I$include"
            } else { $argument = "/I$include" }
        }
        [void]$kept.Add($argument)
    }
    $entries.Add([ordered]@{
        directory = (Join-Path $root 'ui')
        file      = (Join-Path $root $relative)
        arguments = $kept.ToArray()
    })
}
if ($entries.Count -eq 0) {
    throw "No project source files found in $TlogPath. Run scripts/build/build-ui.ps1 first."
}

$directory = Split-Path -Parent $OutputPath
New-Item -ItemType Directory -Path $directory -Force | Out-Null
ConvertTo-Json -InputObject $entries.ToArray() -Depth 5 |
    Set-Content -LiteralPath $OutputPath -Encoding utf8
Write-Output "clang-tidy database: $OutputPath ($($entries.Count) sources)"
