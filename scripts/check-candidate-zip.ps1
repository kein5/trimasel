#Requires -Version 7.0
<#
.SYNOPSIS
  Check a portable ZIP against its .sha256 file and, on repeat runs,
  the SHA-256 recorded for the first hardware check. Return the digest.
#>
param(
    [Parameter(Mandatory)] [string]$Zip,
    [ValidatePattern('\A[0-9a-fA-F]{64}\z')] [string]$ExpectedSha256
)
$ErrorActionPreference = 'Stop'
$file = Get-Item -LiteralPath $Zip
if ($file.PSIsContainer -or $file.Extension -ne '.zip' -or !$file.Length) {
    throw 'Expected a nonempty candidate ZIP.'
}
$hash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
$record = [IO.File]::ReadAllLines("$($file.FullName).sha256")
if ($record.Length -ne 1 -or !$record[0].Equals("$hash  $($file.Name)", [StringComparison]::Ordinal)) {
    throw 'The checksum file does not match the candidate ZIP and its name.'
}
if ($ExpectedSha256 -and $ExpectedSha256 -ne $hash) {
    throw 'The candidate changed. Repeat all three hardware checks on the same ZIP.'
}
$hash
