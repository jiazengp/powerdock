# Shared failure handling for scripts invoked from other repository scripts.
#
# `$?` alone is not enough: a child script can end with `exit N` while the
# caller still sees a successful script invocation. Clear the inherited native
# exit code before the call, then require both a successful PowerShell status
# and an explicit zero exit code.

function Invoke-CheckedScript {
    param(
        [Parameter(Mandatory)][string]$Path,
        [string[]]$Arguments = @(),
        [hashtable]$Parameters
    )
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
