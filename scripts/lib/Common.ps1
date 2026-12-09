# Shared helpers for repository scripts. Dot-source this file; do not invoke it.
$projectRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))

function Invoke-CheckedScript {
    param(
        [Parameter(Mandatory)][string]$Path,
        [string[]]$Arguments = @(),
        [hashtable]$Parameters
    )

    # `$?` alone is not enough: a child script can end with `exit N` while the
    # caller still sees a successful script invocation. Clear the inherited
    # native exit code before the call, then require both a successful
    # PowerShell status and an explicit zero exit code.
    $global:LASTEXITCODE = $null
    if ($null -ne $Parameters) {
        & $Path @Parameters
    } else {
        & $Path @Arguments
    }
    $succeeded = $?
    $exitCode = if ($null -eq $LASTEXITCODE) { 0 } else { $LASTEXITCODE }
    if (-not $succeeded -or $exitCode -ne 0) {
        $name = Split-Path -Leaf $Path
        throw "$name failed (exit $exitCode)."
    }
}

function Invoke-NativeCommand {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory)][string]$FilePath,
        [string[]]$Arguments = @(),
        [string]$WorkingDirectory,
        [hashtable]$EnvironmentVariables = @{},
        [ValidateRange(1, 3600)][int]$TimeoutSeconds = 10,
        [int[]]$ExpectedExitCode = @(0),
        [string]$LogDirectory,
        [string]$Name = [IO.Path]::GetFileName($FilePath),
        [switch]$AllowFailure
    )

    $start = [Diagnostics.ProcessStartInfo]::new($FilePath)
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.StandardOutputEncoding = [Text.UTF8Encoding]::new($false)
    $start.StandardErrorEncoding = [Text.UTF8Encoding]::new($false)
    if ($WorkingDirectory) {
        $start.WorkingDirectory = [IO.Path]::GetFullPath($WorkingDirectory)
    }
    foreach ($variable in $EnvironmentVariables.GetEnumerator()) {
        $start.Environment[$variable.Key] = [string]$variable.Value
    }
    foreach ($argument in $Arguments) {
        $start.ArgumentList.Add($argument)
    }

    $process = [Diagnostics.Process]::Start($start)
    try {
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        $timedOut = -not $process.WaitForExit($TimeoutSeconds * 1000)
        if ($timedOut) {
            $process.Kill($true)
            $process.WaitForExit()
        }
        $output = $stdout.GetAwaiter().GetResult()
        $errorOutput = $stderr.GetAwaiter().GetResult()
        if ($LogDirectory) {
            $directory = [IO.Path]::GetFullPath($LogDirectory)
            New-Item -ItemType Directory -Path $directory -Force | Out-Null
            $output | Set-Content -LiteralPath (Join-Path $directory "$Name.stdout.log") -Encoding utf8
            $errorOutput | Set-Content -LiteralPath (Join-Path $directory "$Name.stderr.log") -Encoding utf8
        }

        $exitCode = if ($timedOut) { $null } else { $process.ExitCode }
        $result = [pscustomobject]@{
            Output   = $output
            Error    = $errorOutput
            ExitCode = $exitCode
            TimedOut = $timedOut
        }
        if ($AllowFailure) {
            return $result
        }
        if ($timedOut) {
            throw "$Name timed out after $TimeoutSeconds seconds."
        }
        if ($exitCode -notin $ExpectedExitCode) {
            $detail = if ($errorOutput.Trim()) { $errorOutput.Trim() } else { $output.Trim() }
            if ($detail) { $detail = " $detail" }
            throw "$Name exited $exitCode, expected $($ExpectedExitCode -join ', ').$detail"
        }
        return $result
    } finally {
        $process.Dispose()
    }
}

function New-TemporaryDirectory {
    param(
        [Parameter(Mandatory)][string]$Parent,
        [Parameter(Mandatory)][string]$Prefix
    )
    $parentPath = [IO.Path]::GetFullPath($Parent)
    New-Item -ItemType Directory -Path $parentPath -Force | Out-Null
    $path = Join-Path $parentPath ($Prefix + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $path | Out-Null
    return [IO.Path]::GetFullPath($path)
}

function Remove-TemporaryDirectory {
    param(
        [Parameter(Mandatory)][string]$Path,
        [Parameter(Mandatory)][string]$Parent,
        [Parameter(Mandatory)][string]$Prefix
    )
    $resolved = [IO.Path]::GetFullPath($Path)
    $parentPath = [IO.Path]::GetFullPath($Parent).TrimEnd('\', '/')
    if ((Split-Path -Parent $resolved).TrimEnd('\', '/') -ne $parentPath -or
        (Split-Path -Leaf $resolved) -notmatch ('^' + [regex]::Escape($Prefix) + '[0-9a-f]{32}$')) {
        throw 'Unexpected temporary directory cleanup path.'
    }
    if (Test-Path -LiteralPath $resolved) {
        Remove-Item -LiteralPath $resolved -Recurse -Force
    }
}

function Get-ProductVersion {
    param([string]$ManifestPath = (Join-Path $projectRoot 'Cargo.toml'))
    $manifest = Get-Content -LiteralPath $ManifestPath -Raw
    if ($manifest -notmatch '(?m)^version\s*=\s*"([0-9]+\.[0-9]+\.[0-9]+(?:-[A-Za-z0-9.-]+)?)"') {
        throw 'Cannot read product version'
    }
    return $Matches[1]
}

function Get-VisualStudioInstall {
    param([string]$Requires = 'Microsoft.VisualStudio.Component.VC.Tools.x86.x64')
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    if (-not (Test-Path -LiteralPath $vswhere)) {
        throw 'Visual Studio 2026 C++ Build Tools are required.'
    }
    $install = & $vswhere -latest -products '*' -version '[18.0,19.0)' -requires $Requires -property installationPath
    if ($LASTEXITCODE -ne 0 -or -not $install) {
        throw 'Visual Studio C++ toolchain was not found.'
    }
    return $install.Trim()
}
