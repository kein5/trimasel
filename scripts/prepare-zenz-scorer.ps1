#Requires -Version 7.2
# Run in a dedicated build checkout before Bazel. Only the pinned
# trimasel/v1.1.0 LoadOptions implementation is supported.
param([Parameter(Mandatory)] [string]$ForkSource)
$ErrorActionPreference = 'Stop'
$file = (Resolve-Path -LiteralPath (Join-Path $ForkSource 'zenz_scorer/main.cc')).Path
$source = [IO.File]::ReadAllText($file).Replace("`r`n", "`n")
$bytes = [Text.Encoding]::UTF8.GetBytes($source)
$hash = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes))
if ($hash -ne '4c5a92374ccf404cd795c90a8ef4ac2ba96e5e8f7c77a4cd622e1454df319c4d') {
    throw 'Unexpected scorer source. Use a clean trimasel/v1.1.0 checkout at 3177ca3.'
}
# Never fall back to a model placed beside the executable. Only the host
# supplies a path after verifying the model in the private data folder.
$start = $source.IndexOf("#if !defined(NDEBUG)`n  options.model_path =", [StringComparison]::Ordinal)
$end = $source.IndexOf('  options.api_key = GenerateApiKey();', $start, [StringComparison]::Ordinal)
if ($start -lt 0 -or $end -le $start) { throw 'Missing model selection block.' }
$replacement = '  options.model_path = GetEnvWide(L"TRIMASEL_MOZC_ZENZ_MODEL");'
[IO.File]::WriteAllText($file, $source.Substring(0, $start) + $replacement + "`n`n" + $source.Substring($end))
