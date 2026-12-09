[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$projectRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$lefthook = Get-Command lefthook -ErrorAction SilentlyContinue
if (-not $lefthook) {
    throw 'lefthook is required. Install it with: winget install --id evilmartians.lefthook'
}

Push-Location -LiteralPath $projectRoot
try {
    & $lefthook.Source install
    if ($LASTEXITCODE -ne 0) {
        throw 'lefthook install failed. If core.hooksPath is already configured, keep the existing manager and integrate lefthook run pre-commit/pre-push there, or run scripts/check.ps1 manually. See STYLE.md section 2.1.'
    }
    Write-Output 'Installed lefthook using the native installer.'
} finally {
    Pop-Location
}
