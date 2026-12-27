<#
.SYNOPSIS
  Assembles TRIMASEL's conversion bundle from binaries built from source.

.DESCRIPTION
  Copies only binaries that were built from source:
    - mozc_server.exe (built as mozc_server_win.exe), mozc_zenz_scorer.exe,
      and trimasel_mozc_launcher.exe from the Bazel output of TRIMASEL's
      Mozkey fork (branch trimasel/v1.4.0), and
    - llama-server.exe from TRIMASEL's own llama.cpp build.

  Mozkey commits a prebuilt llama-server.exe and a Zenz GGUF model to its
  repository. TRIMASEL keeps those files in its fork (decision on Issue #5,
  2026-12-01) and excludes them here: this script refuses any source file
  that lies inside the fork's source tree, so a committed binary can never
  enter the bundle. The Zenz model is not bundled (D2); pass -ModelForTests
  only to build a local test bundle. Use a new or empty output folder.

.EXAMPLE
  pwsh scripts/assemble-mozc-bundle.ps1 -BazelOut <bazel-out> -ForkSource <fork>\src `
       -LlamaServer <llama build>\bin\llama-server.exe -Out <dir>
#>
param(
    # Bazel's bazel-out folder of the fork build (`bazel info output_path`).
    # Targets with a configuration transition (mozc_server_win) land in a
    # `*-ST-*` subfolder, so each binary is searched for by name; the newest
    # copy wins.
    [Parameter(Mandatory)] [string]$BazelOut,
    [Parameter(Mandatory)] [string]$ForkSource,
    [string]$LlamaServer,
    [string]$ModelForTests,
    [Parameter(Mandatory)] [string]$Out
)

$ErrorActionPreference = 'Stop'
$forkRoot = (Resolve-Path -LiteralPath $ForkSource).Path.TrimEnd([IO.Path]::DirectorySeparatorChar) + [IO.Path]::DirectorySeparatorChar

function Resolve-Built([string]$Source) {
    $full = (Resolve-Path -LiteralPath $Source).Path
    if ($full.StartsWith($forkRoot, [StringComparison]::OrdinalIgnoreCase)) {
        throw "Refusing $full`: files committed in the fork's source tree are never bundled."
    }
    if (!(Test-Path -LiteralPath $full -PathType Leaf)) { throw "Expected a file: $full" }
    $full
}

# Reusing a test bundle would silently retain its model and stale binaries.
if (Test-Path -LiteralPath $Out) {
    if (!(Test-Path -LiteralPath $Out -PathType Container) -or
        (Get-ChildItem -LiteralPath $Out -Force | Select-Object -First 1)) {
        throw "$Out is not empty. Choose a new or empty bundle folder."
    }
}

function Find-Built([string]$Name) {
    $hit = Get-ChildItem -LiteralPath $BazelOut -Recurse -Filter $Name -File -ErrorAction SilentlyContinue |
        Where-Object { $_.FullName.Replace('\', '/') -match '/x64_windows-opt[^/]*/bin/' } |
        Sort-Object LastWriteTime -Descending | Select-Object -First 1
    if (-not $hit) { throw "$Name not found under $BazelOut" }
    $hit.FullName
}

# Validate every input first so a corrected build can reuse the empty folder.
$files = [ordered]@{
    'mozc_server.exe' = Resolve-Built (Find-Built 'mozc_server_win.exe')
    'mozc_zenz_scorer.exe' = Resolve-Built (Find-Built 'mozc_zenz_scorer.exe')
    'trimasel_mozc_launcher.exe' = Resolve-Built (Find-Built 'trimasel_mozc_launcher.exe')
}
if ($LlamaServer) {
    $files['llama-server.exe'] = Resolve-Built $LlamaServer
}
if ($ModelForTests) {
    $files['models\zenz-v3.2-small-Q5_K_M.gguf'] = Resolve-Built $ModelForTests
}

if (!(Test-Path -LiteralPath $Out)) {
    New-Item -ItemType Directory -Path $Out | Out-Null
}
if ($ModelForTests) {
    New-Item -ItemType Directory -Path (Join-Path $Out 'models') | Out-Null
}
$manifest = foreach ($name in $files.Keys) {
    $dest = Join-Path $Out $name
    Copy-Item -LiteralPath $files[$name] -Destination $dest
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $dest).Hash
    [pscustomobject]@{ File = $name; Bytes = (Get-Item -LiteralPath $dest).Length; SHA256 = $hash }
}
$manifest | Format-Table -AutoSize | Out-String -Width 200
