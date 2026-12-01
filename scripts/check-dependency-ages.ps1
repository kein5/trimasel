<#
.SYNOPSIS
  Lists every crates.io package in a Cargo.lock with its publish date, age,
  and license, and flags versions younger than the 14-day rule in AGENTS.md.

.DESCRIPTION
  Reads only public package metadata from the crates.io API. It sends no
  project data. Exit code 1 means at least one package is younger than
  -MinimumAgeDays.

.EXAMPLE
  pwsh scripts/check-dependency-ages.ps1
  pwsh scripts/check-dependency-ages.ps1 -LockFile tools/protogen/Cargo.lock
#>
param(
    [string]$LockFile = (Join-Path $PSScriptRoot '..\Cargo.lock'),
    [int]$MinimumAgeDays = 14,
    [datetime]$AsOf = (Get-Date).ToUniversalTime()
)

$ErrorActionPreference = 'Stop'
$text = Get-Content -Raw -LiteralPath $LockFile
$packages = [regex]::Matches($text, '(?ms)^\[\[package\]\]\s*\nname = "([^"]+)"\s*\nversion = "([^"]+)"\s*\nsource = "registry\+[^"]+"')
$headers = @{ 'User-Agent' = 'trimasel-dependency-age-check' }
$young = 0
$rows = foreach ($m in $packages) {
    $name = $m.Groups[1].Value
    $version = $m.Groups[2].Value
    $info = Invoke-RestMethod -Headers $headers -Uri "https://crates.io/api/v1/crates/$name/$version"
    Start-Sleep -Milliseconds 300  # be polite to the public API
    $published = ([datetime]$info.version.created_at).ToUniversalTime()
    $age = [math]::Floor(($AsOf - $published).TotalDays)
    $ok = ($AsOf - $published).TotalDays -ge $MinimumAgeDays
    if (-not $ok) { $young++ }
    [pscustomobject]@{
        Crate     = $name
        Version   = $version
        Published = $published.ToString('yyyy-MM-dd')
        AgeDays   = $age
        License   = $info.version.license
        Rule      = if ($ok) { 'pass' } else { 'TOO NEW' }
    }
}
$rows | Sort-Object Crate | Format-Table -AutoSize | Out-String -Width 200
if ($young -gt 0) { exit 1 }
