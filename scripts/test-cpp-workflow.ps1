#Requires -Version 7.0
[CmdletBinding()]
param([Parameter(Mandatory)][string]$LlvmDirectory)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'Check-Result.ps1')
$projectRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$targetRoot = Join-Path $projectRoot 'target'
$fixture = Join-Path $targetRoot ('cpp-workflow-tests-' + [guid]::NewGuid().ToString('N'))
$tidier = Join-Path $LlvmDirectory 'clang-tidy.exe'
$compiler = Join-Path $LlvmDirectory 'clang-cl.exe'
try {
    $null = New-Item -ItemType Directory -Path (Join-Path $fixture 'scripts'), (Join-Path $fixture 'ui/include path'), (Join-Path $fixture 'ui/Generated Files')
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'New-CompileCommands.ps1') -Destination (Join-Path $fixture 'scripts')
    $source = Join-Path $fixture 'ui/first.cpp'
    $header = Join-Path $fixture 'ui/include path/probe.h'
    # Root ui/ headers are our code; nested includes also exercise a quoted /I.
    $ownHeader = Join-Path $fixture 'ui/own.h'
    Set-Content -LiteralPath $source -Encoding utf8 -Value @'
#include "probe.h"
#include "own.h"
#include "third_party.h"
inline const char* Label() { return LABEL; }
int First() { return Label()[0]; }
'@
    Set-Content -LiteralPath $header -Value '#pragma once' -Encoding utf8
    Set-Content -LiteralPath $ownHeader -Value 'inline int* Pointer() { return nullptr; }' -Encoding utf8
    Set-Content -LiteralPath (Join-Path $fixture 'ui/Generated Files/third_party.h') -Encoding utf8 -Value @'
#include <cstring>
struct SdkObject {
    virtual ~SdkObject() {}
    void Clear() { std::memset(this, 0, sizeof(*this)); }
};
'@
    $tlog = Join-Path $fixture 'CL.command.1.tlog'
    $command = '/c /TP /W4 /WX /std:c++20 /D"LABEL=\"Power Dock\"" /I"include path\\" /I"Generated Files\\" /Fo"obj path\first.obj" /Yupch.h /Fp"obj path\ui.pch" "' + $source + '"'
    Set-Content -LiteralPath $tlog -Value @("^$source", $command) -Encoding unicode
    $database = Join-Path $fixture 'compile_commands.json'
    Invoke-CheckedScript -Path (Join-Path $fixture 'scripts/New-CompileCommands.ps1') -Parameters @{
        TlogPath = $tlog; OutputPath = $database; CompilerPath = $compiler
    }
    $entries = Get-Content -LiteralPath $database -Raw | ConvertFrom-Json -NoEnumerate
    if ($entries -isnot [array] -or $entries.Count -ne 1 -or $entries[0].arguments[0] -cne $compiler) {
        throw 'The compilation database must be an array with an explicit clang-cl driver.'
    }
    $config = Join-Path $projectRoot '.clang-tidy'
    $nativeArgs = @("--config-file=$config", '--checks=-*,modernize-use-nullptr', '-p', $fixture, $source)
    $output = @(& $tidier @nativeArgs 2>&1)
    if ($LASTEXITCODE -ne 0) { throw "MSVC options, macro quoting or relative include handling failed:`n$($output -join "`n")" }
    Set-Content -LiteralPath $ownHeader -Value 'inline int* Pointer() { return 0; }' -Encoding utf8
    $output = @(& $tidier @nativeArgs 2>&1)
    if ($LASTEXITCODE -eq 0 -or ($output -join "`n") -notmatch 'modernize-use-nullptr') {
        throw 'The project header violation was suppressed or did not fail the analyzer.'
    }
    $global:LASTEXITCODE = 0
    Write-Output 'C++ workflow: compilation database, Windows quoting and header diagnostics passed.'
} finally {
    $resolved = [IO.Path]::GetFullPath($fixture)
    if ((Split-Path -Parent $resolved) -ne $targetRoot -or
        (Split-Path -Leaf $resolved) -notmatch '^cpp-workflow-tests-[0-9a-f]{32}$') {
        throw 'Unexpected C++ workflow cleanup path.'
    }
    if (Test-Path -LiteralPath $resolved) { Remove-Item -LiteralPath $resolved -Recurse -Force }
}
