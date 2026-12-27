#Requires -Version 7.0
# Use only stand-in files. Never run a conversion server.
param([Parameter(Mandatory)] [string]$WorkDir)
$ErrorActionPreference = 'Stop'
$root = Join-Path $WorkDir ([guid]::NewGuid().ToString('N'))
$script = Join-Path $PSScriptRoot 'assemble-mozc-bundle.ps1'
$inputs = @{
    BazelOut = Join-Path $root 'bazel-out'
    ForkSource = Join-Path $root 'src'
    LlamaServer = Join-Path $root 'src-build/llama-server.exe'
}
$bin = Join-Path $inputs.BazelOut 'x64_windows-opt-ST-test/bin/server'
New-Item -ItemType Directory -Path $bin, $inputs.ForkSource, (Join-Path $root 'src-build') | Out-Null
foreach ($name in 'mozc_server_win.exe', 'mozc_zenz_scorer.exe', 'trimasel_mozc_launcher.exe') {
    Set-Content -LiteralPath (Join-Path $bin $name) -Value $name
}
Set-Content -LiteralPath $inputs.LlamaServer -Value 'built'
$model = Join-Path $root 'sample.gguf'
Set-Content -LiteralPath $model -Value 'test'
$test = Join-Path $root 'test'
& $script @inputs -ModelForTests $model -Out $test
$stored = Join-Path $test 'models/zenz-v3.2-small-Q5_K_M.gguf'
if ((Get-Content -LiteralPath $stored) -ne 'test') { throw 'Missing test model.' }

function Assert-Refused([string]$Destination, [string]$Reason) {
    try { & $script @inputs -Out $Destination }
    catch {
        if ($_.Exception.Message.Contains($Reason)) { return }
        throw
    }
    throw "Expected rejection: $Reason"
}

$server = Join-Path $test 'mozc_server.exe'
Set-Content -LiteralPath $server -Value 'keep'
Assert-Refused $test 'not empty'
if ((Get-Content -LiteralPath $server) -ne 'keep' -or (Get-Content -LiteralPath $stored) -ne 'test') {
    throw 'Existing bundle changed.'
}
$clean = Join-Path $root 'clean [x64]'
New-Item -ItemType Directory -Path $clean | Out-Null
$report = & $script @inputs -Out $clean
foreach ($file in Get-ChildItem -LiteralPath $clean -File) {
    $name = [regex]::Escape($file.Name)
    $hash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash
    if ($report -notmatch "(?m)^$name\s+$($file.Length)\s+$hash\s*$") {
        throw "Incorrect size or hash for $($file.Name)."
    }
}
if ((Get-ChildItem -LiteralPath $clean -Force).Count -ne 4 -or
    (Get-Content -LiteralPath (Join-Path $clean 'mozc_server.exe')) -ne 'mozc_server_win.exe') {
    throw 'Unexpected production bundle.'
}
$inputs.LlamaServer = Join-Path $inputs.ForkSource 'llama-server.exe'
Set-Content -LiteralPath $inputs.LlamaServer -Value 'prebuilt'
Assert-Refused (Join-Path $root 'invalid') 'source tree'
Write-Host 'Conversion bundle checks passed.'
