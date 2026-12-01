<#
.SYNOPSIS
  Assembles TRIMASEL's conversion bundle from binaries built from source.

.DESCRIPTION
  Copies only binaries that were built from source:
    - mozc_server.exe (built as mozc_server_win.exe), mozc_zenz_scorer.exe,
      and trimasel_mozc_launcher.exe from the Bazel output of TRIMASEL's
      Mozkey fork (branch trimasel/v1.1.0), and
    - llama-server.exe from TRIMASEL's own llama.cpp build.

  Mozkey commits a prebuilt llama-server.exe and a Zenz GGUF model to its
  repository. TRIMASEL keeps those files in its fork (decision on Issue #5,
  2026-12-01) and excludes them here: this script refuses any source file
  that lies inside the fork's source tree, so a committed binary can never
  enter the bundle. The Zenz model is not bundled (D2); pass -ModelForTests
  only to build a local test bundle.

.EXAMPLE
  pwsh scripts/assemble-mozc-bundle.ps1 -BazelOut <bazel-out> -ForkSource <fork>\src `
       -LlamaServer <llama build>\bin\llama-server.exe -VcRuntimeDir <redist dir> -Out <dir>
#>
param(
    # Bazel's bazel-out folder of the fork build (`bazel info output_path`).
    # Targets with a configuration transition (mozc_server_win) land in a
    # `*-ST-*` subfolder, so each binary is searched for by name; the newest
    # copy wins.
    [Parameter(Mandatory)] [string]$BazelOut,
    [Parameter(Mandatory)] [string]$ForkSource,
    [string]$LlamaServer,
    [string]$VcRuntimeDir,
    [string]$ModelForTests,
    [Parameter(Mandatory)] [string]$Out
)

$ErrorActionPreference = 'Stop'
$forkRoot = (Resolve-Path -LiteralPath $ForkSource).Path.TrimEnd('\') + '\'

function Copy-Built([string]$Source, [string]$Name) {
    $full = (Resolve-Path -LiteralPath $Source).Path
    if ($full.StartsWith($forkRoot, [StringComparison]::OrdinalIgnoreCase)) {
        throw "Refusing $full`: files committed in the fork's source tree are never bundled."
    }
    Copy-Item -LiteralPath $full -Destination (Join-Path $Out $Name) -Force
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $Out $Name)).Hash
    [pscustomobject]@{ File = $Name; Bytes = (Get-Item (Join-Path $Out $Name)).Length; SHA256 = $hash }
}

New-Item -ItemType Directory -Force -Path $Out | Out-Null
$manifest = @()
function Find-Built([string]$Name) {
    $hit = Get-ChildItem -LiteralPath $BazelOut -Recurse -Filter $Name -File -ErrorAction SilentlyContinue |
        Where-Object { $_.FullName -match '\\x64_windows-opt[^\\]*\\bin\\' } |
        Sort-Object LastWriteTime -Descending | Select-Object -First 1
    if (-not $hit) { throw "$Name not found under $BazelOut" }
    $hit.FullName
}

$manifest += Copy-Built (Find-Built 'mozc_server_win.exe') 'mozc_server.exe'
$manifest += Copy-Built (Find-Built 'mozc_zenz_scorer.exe') 'mozc_zenz_scorer.exe'
$manifest += Copy-Built (Find-Built 'trimasel_mozc_launcher.exe') 'trimasel_mozc_launcher.exe'
if ($LlamaServer) {
    $manifest += Copy-Built $LlamaServer 'llama-server.exe'
}
if ($VcRuntimeDir) {
    foreach ($dll in 'msvcp140.dll', 'vcruntime140.dll', 'vcruntime140_1.dll') {
        $manifest += Copy-Built (Join-Path $VcRuntimeDir $dll) $dll
    }
}
if ($ModelForTests) {
    New-Item -ItemType Directory -Force -Path (Join-Path $Out 'models') | Out-Null
    $manifest += Copy-Built $ModelForTests 'models\zenz-v3.2-small-Q5_K_M.gguf'
}
$manifest | Format-Table -AutoSize | Out-String -Width 200
