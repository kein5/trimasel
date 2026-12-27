# Run only on a disposable, clean checkout of google/mozc 3.35.6354.
param([Parameter(Mandatory)][string]$Checkout)
$ErrorActionPreference = 'Stop'
$rev = git -C $Checkout rev-parse HEAD
if ($LASTEXITCODE -or $rev -ne '0136c35782536cb43d710575c311cd4185982738') {
    throw 'Expected google/mozc 3.35.6354.'
}
$changes = git -C $Checkout status --porcelain --untracked-files=all
if ($LASTEXITCODE -or $changes) { throw 'Use a fresh Mozc checkout.' }

function Replace-Once([string]$Text, [string]$Old, [string]$New) {
    $pos = $Text.IndexOf($Old, [StringComparison]::Ordinal)
    if ($pos -lt 0 -or $pos -ne $Text.LastIndexOf($Old, [StringComparison]::Ordinal)) {
        throw "Missing or ambiguous source pattern $Old"
    }
    return $Text.Replace($Old, $New)
}

$src = Join-Path (Resolve-Path $Checkout) 'src'
$tools = Join-Path $PSScriptRoot '../tools/upstream-mozc'
$constants = Join-Path $src 'base/const.h'
$system = Join-Path $src 'base/system_util.cc'
$build = Join-Path $src 'server/BUILD.bazel'
$launcher = Join-Path $src 'server/trimasel_launcher.cc'
if (Test-Path $launcher) { throw 'Launcher already exists.' }

$names = [IO.File]::ReadAllText($constants)
foreach ($kind in 'event', 'mutex') {
    $names = Replace-Once $names "Local\\Mozc.$kind." "Local\\Trimasel.Mozc.$kind."
}
$names = Replace-Once $names 'pipe\\mozc.' 'pipe\\trimasel.mozc.'
$names = Replace-Once $names 'Software\\Mozc Project\\Mozc"' 'Software\\TRIMASEL\\Mozc"'
$names = Replace-Once $names 'Policies\\Mozc Project\\Mozc' 'Policies\\TRIMASEL\\Mozc'

# Never fall back to the desktop IME profile if the parent omitted the path.
$profile = @'
    constexpr auto name = L"TRIMASEL_MOZC_PROFILE_DIR";
    const DWORD size = ::GetEnvironmentVariableW(name, nullptr, 0);
    if (size < 2) ::ExitProcess(ERROR_INVALID_PARAMETER);
    std::wstring path(size, L'\0');
    if (::GetEnvironmentVariableW(name, path.data(), size) != size - 1) {
      ::ExitProcess(ERROR_INVALID_PARAMETER);
    }
    path.pop_back();
    return win32::WideToUtf8(path);
'@
$code = [IO.File]::ReadAllText($system)
$start = $code.IndexOf('    const std::optional<std::string>& local_app_data =', [StringComparison]::Ordinal)
$end = $code.IndexOf('#elif defined(TARGET_OS_OSX)', [StringComparison]::Ordinal)
if ($start -lt 0 -or $end -le $start) { throw 'Missing Windows profile block.' }
$code = $code.Substring(0, $start) + $profile + [Environment]::NewLine + $code.Substring($end)
$rules = Replace-Once ([IO.File]::ReadAllText($build)) 'static_crt = False' 'static_crt = True'
$rules += [Environment]::NewLine + [IO.File]::ReadAllText((Join-Path $tools 'launcher.bazel'))
[IO.File]::Copy((Join-Path $tools 'launcher.cc'), $launcher)
[IO.File]::WriteAllText($constants, $names)
[IO.File]::WriteAllText($system, $code)
[IO.File]::WriteAllText($build, $rules)
