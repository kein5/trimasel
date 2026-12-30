#Requires -Version 7.0
<#
.SYNOPSIS
  Assembles TRIMASEL's Windows beta package (portable ZIP archive).

.DESCRIPTION
  Package layout:

    TRIMASEL-<Version>-windows-x64\
      trimasel.exe
      LICENSE                  TRIMASEL's MIT license
      NOTICE.md                third-party notices
      USER-GUIDE.md            English and Japanese user guide
      MANIFEST.txt             SHA-256, size, and path of every other file
      mozc\                    made by scripts/assemble-mozc-bundle.ps1; trimasel.exe
                               looks for the conversion bundle in this folder
        mozc_server.exe, mozc_zenz_scorer.exe, trimasel_mozc_launcher.exe,
        llama-server.exe

  The package holds no user data. Settings, conversion learning, the user
  dictionary, and downloaded models live under %LOCALAPPDATA%\trimasel, so
  replacing the package folder with a newer one keeps them, and deleting
  the folder removes only the program. Nothing is written to
  %LOCALAPPDATA%\Mozc or to the Windows IME settings.

  The script refuses to build when:
    - the conversion bundle holds anything but the files above, including a
      Zenz model (*.gguf or a models folder; D2: the model is downloaded
      only after you agree) or a Qt library (LGPL-3.0, excluded by V1);
    - NOTICE.md still has a pending marker. Write "[PENDING:" in uppercase
      at the start of a line or after a hyphen and whitespace. Mixed case
      and Turkish variants of I also prevent release.
      -AllowPendingNotices builds a test package named
      "...-not-for-release" instead;
    - the embedded LICENSE or NOTICE.md is missing or differs from the packaged file;
    - the output folder already exists.

  Writes <name>.zip and <name>.zip.sha256 next to the package folder.

.EXAMPLE
  pwsh scripts/assemble-beta-package.ps1 -TrimaselExe target\release\trimasel.exe `
       -ConversionBundle <bundle folder> -Version 0.1.0-beta.1 -Out <dir>
#>
param(
    [Parameter(Mandatory)] [string]$TrimaselExe,
    [Parameter(Mandatory)] [string]$ConversionBundle,
    [Parameter(Mandatory)] [string]$Version,
    [Parameter(Mandatory)] [string]$Out,
    # Folder with LICENSE, NOTICE.md and docs/user-guide.md (default: this repository).
    [string]$RepoRoot = (Join-Path $PSScriptRoot '..'),
    [switch]$AllowPendingNotices,
    [switch]$NoZip
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$required = @('mozc_server.exe', 'mozc_zenz_scorer.exe', 'trimasel_mozc_launcher.exe', 'llama-server.exe')


# The ASCII checksum line must name the ZIP exactly, without a line break.
if ($Version -cnotmatch '\A[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z][0-9A-Za-z.]*)?\z') {
    throw "Version '$Version' is not of the form 1.2.3 or 1.2.3-beta.1."
}

# --- Notices -----------------------------------------------------------------
$license = Join-Path $RepoRoot 'LICENSE'
$notice = Join-Path $RepoRoot 'NOTICE.md'
$guide = Join-Path $RepoRoot 'docs/user-guide.md'
$utf8 = [Text.UTF8Encoding]::new($false, $true)
foreach ($f in $license, $notice, $guide) {
    if (-not (Test-Path -LiteralPath $f -PathType Leaf)) { throw "Missing $f." }
    $bytes = [IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $f).Path)
    try {
        $text = $utf8.GetString($bytes)
    } catch [Text.DecoderFallbackException] {
        throw "Invalid UTF-8 in $f."
    }
    if ([string]::IsNullOrWhiteSpace($text.TrimStart([char]0xFEFF))) {
        throw "Empty document: $f."
    }
}
# Use explicit pairs and a case-sensitive match. The I position accepts
# both ASCII forms, dotted capital I and dotless small i in every culture.
$pending = @(Get-Content -LiteralPath $notice -Encoding utf8 |
        Where-Object { $_ -cmatch '^\s*(-\s+)?\[[Pp][Ee][Nn][Dd][Ii\u0130\u0131][Nn][Gg]:' })
$releasable = $pending.Count -eq 0
if (-not $releasable -and -not $AllowPendingNotices) {
    $list = ($pending | ForEach-Object { "  $($_.Trim())" }) -join "`n"
    throw "NOTICE.md has $($pending.Count) pending item(s); resolve them before building a release package:`n$list"
}

# --- Conversion bundle ---------------------------------------------------------
if (-not (Test-Path -LiteralPath $ConversionBundle -PathType Container)) {
    throw "Conversion bundle folder $ConversionBundle not found."
}
$bundleRoot = (Resolve-Path -LiteralPath $ConversionBundle).Path
$entries = @(Get-ChildItem -LiteralPath $bundleRoot -Recurse -Force)
# PowerShell's -contains can ignore characters such as soft hyphens in file names.
$allowedNames = [Collections.Generic.HashSet[string]]::new([string[]]$required, [StringComparer]::OrdinalIgnoreCase)
$problems = @()
foreach ($e in $entries) {
    $rel = $e.FullName.Substring($bundleRoot.Length).TrimStart('\', '/')
    if ($e.PSIsContainer) {
        if ($e.Name -ieq 'models') {
            $problems += "${rel}: the Zenz model is never bundled (D2); use a bundle made without -ModelForTests."
        } else {
            $problems += "${rel}: unexpected folder."
        }
    } elseif ($e.Extension -ieq '.gguf') {
        $problems += "${rel}: model files are never bundled (D2)."
    } elseif ($e.Name -like 'Qt*.dll') {
        $problems += "${rel}: Qt (LGPL-3.0) is excluded from TRIMASEL's package."
    } elseif (!$rel.Equals($e.Name, [StringComparison]::Ordinal) -or !$allowedNames.Contains($e.Name)) {
        $problems += "${rel}: not part of the conversion bundle."
    }
}
foreach ($name in $required) {
    if (-not (Test-Path -LiteralPath (Join-Path $bundleRoot $name) -PathType Leaf)) {
        $problems += "${name}: missing from the conversion bundle."
    }
}
if ($problems.Count -gt 0) {
    throw "Refusing the conversion bundle:`n  $($problems -join "`n  ")"
}

function Assert-PortableExecutable([string]$Path) {
    $pe = $null
    $stream = [IO.File]::OpenRead($Path)
    try {
        $pe = [Reflection.PortableExecutable.PEReader]::new($stream)
        $header = $pe.PEHeaders.PEHeader
        $coff = $pe.PEHeaders.CoffHeader
        if (!$header -or $coff.Machine -ne 'Amd64' -or $header.Magic -ne 'PE32Plus' -or
            !$coff.Characteristics.HasFlag([Reflection.PortableExecutable.Characteristics]::ExecutableImage) -or
            $coff.Characteristics.HasFlag([Reflection.PortableExecutable.Characteristics]::Dll)) {
            throw 'Expected an x64 executable (PE32+, not a DLL).'
        }
        # Normal imports use 20-byte descriptors, delay imports use 32.
        foreach ($delay in $false, $true) {
            $directory = $header.ImportTableDirectory
            $size = 20
            $offset = 12
            if ($delay) {
                $directory = $header.DelayImportTableDirectory
                $size = 32
                $offset = 4
            }
            if (!$directory.RelativeVirtualAddress) { continue }
            $table = $pe.GetSectionData($directory.RelativeVirtualAddress).GetReader()
            for ($i = 0; ; $i += $size) {
                if ($i + $size -gt $directory.Size) { throw 'Unterminated import table.' }
                $table.Offset = $i + $offset
                $rva = $table.ReadInt32()
                if (!$rva) { break }
                $name = $pe.GetSectionData($rva).GetReader()
                $dll = ''
                while (($byte = $name.ReadByte()) -ne 0) { $dll += [char]$byte }
                if ($dll.ToLowerInvariant() -cmatch '^(msvcp|msvcr|vcruntime|concrt|vcomp|vccorlib)\d.*\.dll$') {
                    throw "Dynamic Visual C++ runtime import $dll. Rebuild with static CRT."
                }
            }
        }
    } catch {
        throw "$Path is not a Windows executable suitable for packaging. $($_.Exception.Message)"
    } finally {
        if ($null -ne $pe) { $pe.Dispose() }
        $stream.Dispose()
    }
}
if (-not (Test-Path -LiteralPath $TrimaselExe -PathType Leaf)) { throw "$TrimaselExe not found." }
Assert-PortableExecutable (Resolve-Path -LiteralPath $TrimaselExe).Path
foreach ($name in $required) { Assert-PortableExecutable (Join-Path $bundleRoot $name) }

# The license screen embeds LICENSE and NOTICE.md at compile time. Compare bytes so
# a stale executable cannot ship different terms from the adjacent file.
$appBytes = [IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $TrimaselExe).Path)
$noticeBytes = [IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $notice).Path)
$binary = [Text.Encoding]::GetEncoding(28591)
$image = $binary.GetString($appBytes)
function Assert-EmbeddedDocument([string]$Name, [string]$Marker, [byte[]]$Bytes) {
    $start = "TRIMASEL_${Marker}_BEGIN`0"
    $framed = $start + $binary.GetString($Bytes) + "`0TRIMASEL_${Marker}_END"
    # Optimized binaries can contain several copies. Every copy must agree.
    if (!$Bytes.Length -or !$image.Contains($framed) -or $image.Replace($framed, '').Contains($start)) {
        throw "Rebuild trimasel.exe with the packaged $Name."
    }
}
Assert-EmbeddedDocument 'NOTICE.md' 'NOTICE' $noticeBytes
Assert-EmbeddedDocument 'LICENSE' 'LICENSE' ([IO.File]::ReadAllBytes((Resolve-Path -LiteralPath $license).Path))

# Check the authoritative text even for private packages. A matching
# executable and file can both have lost the same attribution.
$english = [Text.Encoding]::UTF8.GetString($noticeBytes).Split("# 日本語", 2, [StringSplitOptions]::None)[0]
foreach ($entry in @(
    'Copyright 2010-2018, Google Inc.', 'Includes code from Mozkey',
    'Copyright 2026 Mozkey contributors.', 'seoto.BSD-LICENSE',
    'Copyright (c) 2022 tawara', 'Copyright (c) 2026 nagamine-git', 'Copyright (c) 2026 koyasi777',
    'Nara Institute of Science', 'NO WARRANTY', 'Public Domain Dataです。',
    '#### Abseil', 'Version 2.0, January 2004', 'END OF TERMS AND CONDITIONS',
    '#### Protocol Buffers', 'Copyright 2008 Google Inc.', '#### utf8_range',
    'Copyright (c) 2019 Yibo Cai', 'Copyright 2022 Google LLC',
    '#### Japanese Usage Dictionary', 'Tamachi phonetic kanji alphabet development team',
    '#### Windows Implementation Library', 'Copyright (c) 2009-2014 by the contributors listed in CREDITS.TXT',
    'KEN_ALL.CSV', 'JIGYOSYO.CSV', 'empty UI asset table', 'OpenSSL, BoringSSL or LibreSSL',
    'Copyright (c) 2023-2026 The ggml authors', 'Copyright (c) 2017 yhirose',
    'Copyright (c) 2013-2025 Niels Lohmann', 'Copyright (c) 2012-2021 Yann Collet',
    'Copyright (c) 2021 William Casarin', 'Copyright 2024 Mozilla Foundation',
    'Copyright (c) 2023 Jeffrey Quesnelle and Bowen Peng', 'Copyright (c) 2023 https://github.com/cmp-nct',
    'common/base64.hpp', 'vendor/hash/sha1', 'vendor/hash/sha256', 'vendor/stb',
    'vendor/miniaudio', 'vendor/sheredom', '## 5. Microsoft Visual C++ runtime', 'CC BY-SA 4.0'
)) {
    if (!$english.Contains($entry)) { throw "Missing required notice in NOTICE.md: $entry" }
}

if ($releasable -and !$english.Contains('The Windows build selects the static Microsoft runtime.')) {
    throw 'Missing required notice in NOTICE.md: static Microsoft runtime'
}

# Catch stale builds of the release scorer that ignore the verified model.
$scorer = [IO.File]::ReadAllBytes((Join-Path $bundleRoot 'mozc_zenz_scorer.exe'))
if (-not [Text.Encoding]::Unicode.GetString($scorer).Contains('TRIMASEL_MOZC_ZENZ_MODEL')) {
    throw 'Rebuild the Zenz scorer after running scripts/prepare-zenz-scorer.ps1.'
}

# --- Layout ----------------------------------------------------------------------
$name = "TRIMASEL-$Version-windows-x64"
if (-not $releasable) { $name += '-not-for-release' }
New-Item -ItemType Directory -Force -Path $Out | Out-Null
$pkg = Join-Path $Out $name
$zip = "$pkg.zip"
foreach ($p in $pkg, $zip, "$zip.sha256") {
    if (Test-Path -LiteralPath $p) { throw "$p already exists; remove it first." }
}
New-Item -ItemType Directory -Path $pkg | Out-Null
# trimasel.exe looks for the conversion bundle in the 'mozc' folder next to
# it (crates/trimasel-app), so the package uses that name.
$conv = Join-Path $pkg 'mozc'
New-Item -ItemType Directory -Path $conv | Out-Null

Copy-Item -LiteralPath $TrimaselExe -Destination (Join-Path $pkg 'trimasel.exe')
Copy-Item -LiteralPath $license -Destination (Join-Path $pkg 'LICENSE')
Copy-Item -LiteralPath $notice -Destination (Join-Path $pkg 'NOTICE.md')
Copy-Item -LiteralPath $guide -Destination (Join-Path $pkg 'USER-GUIDE.md')
foreach ($n in $required) {
    Copy-Item -LiteralPath (Join-Path $bundleRoot $n) -Destination (Join-Path $conv $n)
}

# --- Manifest ----------------------------------------------------------------------
$pkgRoot = (Resolve-Path -LiteralPath $pkg).Path
# The ZIP includes files that kept the Hidden attribute when copied.
$lines = @(Get-ChildItem -LiteralPath $pkgRoot -Recurse -File -Force | ForEach-Object {
        $rel = $_.FullName.Substring($pkgRoot.Length).TrimStart('\', '/') -replace '/', '\'
        $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $_.FullName).Hash.ToLowerInvariant()
        "$hash  $($_.Length.ToString().PadLeft(10))  $rel"
    } | Sort-Object { $_.Substring(78) })
$header = @("TRIMASEL $Version for Windows x64", 'SHA-256, size in bytes, and path of each file in this package.')
if (-not $releasable) {
    $header += 'NOT FOR RELEASE: NOTICE.md still lists pending items.'
}
(($header + '' + $lines) -join "`r`n") + "`r`n" |
    Set-Content -LiteralPath (Join-Path $pkg 'MANIFEST.txt') -Encoding utf8NoBOM -NoNewline

if (-not $NoZip) {
    # Compress-Archive expands wildcards in the destination directory.
    # Use the resolved filesystem path so brackets stay literal.
    [IO.Compression.ZipFile]::CreateFromDirectory(
        $pkgRoot, "$pkgRoot.zip", [IO.Compression.CompressionLevel]::Optimal, $true)
    $zipHash = (Get-FileHash -Algorithm SHA256 -LiteralPath $zip).Hash.ToLowerInvariant()
    "$zipHash  $name.zip" | Set-Content -LiteralPath "$zip.sha256" -Encoding ascii
}

[pscustomobject]@{
    Package    = $pkg
    Zip        = if ($NoZip) { $null } else { $zip }
    Releasable = $releasable
    Files      = $lines.Count
}
