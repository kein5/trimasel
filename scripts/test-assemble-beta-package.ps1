#Requires -Version 7.0
<#
.SYNOPSIS
  Checks the rules of assemble-beta-package.ps1 with small stand-in files.

.DESCRIPTION
  Builds fake inputs (minimal PE images) in a new folder under -WorkDir, runs the
  packaging script for each rule, and prints PASS or FAIL per case. Exits
  with 1 when a case fails. Runs on Windows and, with PowerShell 7, on
  Linux. Use -PassThru to return the extracted package with the checkout's
  notices. Pending items select the not-for-release test package.

.EXAMPLE
  pwsh scripts/test-assemble-beta-package.ps1 -WorkDir <scratch folder>
#>
param(
    [Parameter(Mandatory)] [string]$WorkDir,
    [switch]$PassThru
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$script = Join-Path $PSScriptRoot 'assemble-beta-package.ps1'
$repo = Join-Path $PSScriptRoot '..'
$failures = 0

# Never clear a caller-supplied path, even when a previous run left files.
$WorkDir = Join-Path $WorkDir ("trimasel-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $WorkDir | Out-Null
$WorkDir = (Resolve-Path -LiteralPath $WorkDir).Path
Write-Host "Test files: $WorkDir"

function New-Exe([string]$Path, [string]$Import = 'kernel32.dll', [switch]$Delay) {
    New-Item -ItemType Directory -Force -Path (Split-Path $Path) | Out-Null
    # Minimal PE32+ image with one section and one import descriptor.
    $image = [byte[]]::new(1024)
    function Put([int]$At, [int]$Value) {
        [BitConverter]::GetBytes($Value).CopyTo($image, $At)
    }
    Put 0 0x5a4d
    Put 60 128
    Put 128 0x4550
    Put 132 0x18664
    Put 148 0x200f0
    Put 152 0x20b
    Put 212 512
    Put 260 16
    Put 400 512
    Put 404 4096
    Put 408 512
    Put 412 512
    if ($Delay) {
        Put 368 4096
        Put 372 64
        Put 512 1
        Put 516 4160
    } else {
        Put 272 4096
        Put 276 40
        Put 524 4160
    }
    [Text.Encoding]::ASCII.GetBytes($Import).CopyTo($image, 576)
    [IO.File]::WriteAllBytes($Path, $image)
}

function New-Bundle([string]$Name) {
    $dir = Join-Path $WorkDir $Name
    foreach ($f in 'mozc_server.exe', 'mozc_zenz_scorer.exe', 'trimasel_mozc_launcher.exe', 'llama-server.exe') {
        New-Exe (Join-Path $dir $f)
    }
    [IO.File]::AppendAllText((Join-Path $dir 'mozc_zenz_scorer.exe'),
        'TRIMASEL_MOZC_ZENZ_MODEL', [Text.Encoding]::Unicode)
    $dir
}

function New-Repo([string]$Name, [string]$Notice) {
    $dir = Join-Path $WorkDir $Name
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    Copy-Item -LiteralPath (Join-Path $repo 'LICENSE') -Destination (Join-Path $dir 'LICENSE')
    New-Item -ItemType Directory -Path (Join-Path $dir 'docs') | Out-Null
    Copy-Item -LiteralPath (Join-Path $repo 'docs/user-guide.md') -Destination (Join-Path $dir 'docs/user-guide.md')
    Set-Content -LiteralPath (Join-Path $dir 'NOTICE.md') -Value $Notice -Encoding utf8 -NoNewline
    $dir
}

function Read-FixtureText([string]$Folder, [string]$Name) {
    # Like Rust's include_str!, keep the initial UTF-8 BOM.
    $bytes = [IO.File]::ReadAllBytes((Join-Path $Folder $Name))
    [Text.UTF8Encoding]::new($false, $true).GetString($bytes)
}

function Get-ReleaseFixtureNotice([string]$Text) {
    # Match the same spellings as assemble-beta-package.ps1. Keep the
    # separators so filtering lines never rewrites the other bytes.
    $parts = $Text -split '(\A\uFEFF|[\r\n])'
    ($parts -cnotmatch '^\s*(-\s+)?\[[Pp][Ee][Nn][Dd][Ii\u0130\u0131][Nn][Gg]:') -join ''
}

$exe = Join-Path $WorkDir 'trimasel.exe'
New-Exe $exe
$sourceNotice = Read-FixtureText $repo 'NOTICE.md'
$clean = Get-ReleaseFixtureNotice $sourceNotice
$hasPending = !$clean.Equals($sourceNotice, [StringComparison]::Ordinal)
# Model the release state even while Windows verification is pending.
if (!$clean.Contains('The Windows build selects the static Microsoft runtime.')) {
    $clean = $clean.Replace('## 5. Microsoft Visual C++ runtime',
        "## 5. Microsoft Visual C++ runtime`n`nThe Windows build selects the static Microsoft runtime.")
}
$cleanRepo = New-Repo 'repo-clean' $clean
$pendingRepo = New-Repo 'repo-pending' ($clean + "`n[PENDING: something to confirm.]`n- [PENDING: another item.]`n")

function Add-Notice([string]$Path, [string]$Fixture) {
    $terms = Read-FixtureText $Fixture 'LICENSE'
    [IO.File]::AppendAllText($Path, "TRIMASEL_LICENSE_BEGIN`0${terms}`0TRIMASEL_LICENSE_END")
    $body = Read-FixtureText $Fixture 'NOTICE.md'
    [IO.File]::AppendAllText($Path, "TRIMASEL_NOTICE_BEGIN`0${body}`0TRIMASEL_NOTICE_END")
}
Add-Notice $exe $cleanRepo

# The consent test compares NOTICE.md with the checkout, including pending items.
$testRepo = if ($hasPending) { $repo } else { $pendingRepo }
$pendingExe = Join-Path $WorkDir 'pending.exe'
New-Exe $pendingExe
Add-Notice $pendingExe $testRepo

function Invoke-Case([string]$Title, [scriptblock]$Body) {
    try {
        & $Body
        Write-Host "PASS  $Title"
    } catch {
        $script:failures++
        Write-Host "FAIL  $Title`n      $($_.Exception.Message)"
    }
}

function Assert-Refused([hashtable]$Arguments, [string]$Pattern) {
    $refused = $false
    try {
        & $script @Arguments | Out-Null
    } catch {
        if ($_.Exception.Message -notmatch $Pattern) {
            throw "refused for another reason: $($_.Exception.Message)"
        }
        $refused = $true
    }
    if (-not $refused) { throw 'the package was built but should have been refused' }
}

function Base-Args([string]$OutName, [string]$Bundle, [string]$Repo = $cleanRepo) {
    @{
        TrimaselExe      = $exe
        ConversionBundle = $Bundle
        Version          = '0.1.0-beta.1'
        Out              = (Join-Path $WorkDir $OutName)
        RepoRoot         = $Repo
    }
}

Invoke-Case 'clears only pending items in the release fixture and keeps line endings' {
    $text = "`u{FEFF}[PENDING: first]`r`n  -`t[PENDING: second]`r-  [PENDING: third]`n" +
        "See [PENDING: example]`r`n-[PENDING: no space]`n  [PENDING: last]"
    $expected = "`u{FEFF}`r`n`r`nSee [PENDING: example]`r`n-[PENDING: no space]`n"
    if (!(Get-ReleaseFixtureNotice $text).Equals($expected, [StringComparison]::Ordinal)) {
        throw 'unexpected text in the release fixture'
    }
}

foreach ($doc in 'LICENSE', 'NOTICE.md', 'docs/user-guide.md') {
    Invoke-Case "rejects invalid UTF-8 in $doc" {
        $id = "encoding-" + $doc.Replace('/', '-')
        $repo = New-Repo "repo-$id" $clean
        $path = Join-Path $repo $doc
        [IO.File]::WriteAllBytes($path, [IO.File]::ReadAllBytes($path) + [byte]0xff)
        Assert-Refused (Base-Args "out-$id" (New-Bundle "bundle-$id") $repo) 'Invalid UTF-8'
    }
    Invoke-Case "rejects a blank $doc with a UTF-8 BOM" {
        $id = 'blank-' + $doc.Replace('/', '-')
        $repo = New-Repo "repo-$id" $clean
        [IO.File]::WriteAllText((Join-Path $repo $doc), " `t`r`n", [Text.UTF8Encoding]::new($true))
        Assert-Refused (Base-Args "out-$id" (New-Bundle "bundle-$id") $repo) 'Empty document'
    }
    Invoke-Case "rejects an empty $doc" {
        $id = $doc.Replace('/', '-')
        $repo = New-Repo "repo-$id" $clean
        [IO.File]::WriteAllText((Join-Path $repo $doc), '')
        Assert-Refused (Base-Args "out-$id" (New-Bundle "bundle-$id") $repo) 'Empty document'
    }
}

Invoke-Case 'preserves the UTF-8 BOM in the embedded and extracted license' {
    $fixture = New-Repo 'repo-license-bom' $clean
    $expected = [Text.Encoding]::UTF8.GetBytes("`u{FEFF}Test terms`r`n利用条件`n")
    [IO.File]::WriteAllBytes((Join-Path $fixture 'LICENSE'), $expected)
    $a = Base-Args 'out-license-bom' (New-Bundle 'bundle-license-bom') $fixture
    $a.TrimaselExe = Join-Path $fixture 'trimasel.exe'
    New-Exe $a.TrimaselExe
    Add-Notice $a.TrimaselExe $fixture
    $result = & $script @a
    $unpacked = Join-Path $WorkDir 'extracted license-bom'
    Expand-Archive -LiteralPath $result.Zip -DestinationPath $unpacked
    $license = Join-Path $unpacked (Split-Path $result.Package -Leaf) 'LICENSE'
    if (![Linq.Enumerable]::SequenceEqual($expected, [IO.File]::ReadAllBytes($license))) {
        throw 'The extracted LICENSE differs from the original bytes.'
    }
}

Invoke-Case 'rejects a shortened package license' {
    $fixture = New-Repo 'repo-short-license' $clean
    $path = Join-Path $fixture 'LICENSE'
    [IO.File]::WriteAllText($path, (Read-FixtureText $fixture 'LICENSE').Substring(0, 10))
    Assert-Refused (Base-Args 'out-short-license' (New-Bundle 'bundle-short-license') $fixture) 'Rebuild trimasel.exe with the packaged LICENSE'
}

Invoke-Case 'rejects a conflicting second license in the executable' {
    $a = Base-Args 'out-license-conflict' (New-Bundle 'bundle-license-conflict')
    $a.TrimaselExe = Join-Path $WorkDir 'conflicting-license.exe'
    Copy-Item $exe $a.TrimaselExe
    [IO.File]::AppendAllText($a.TrimaselExe, "TRIMASEL_LICENSE_BEGIN`0old terms`0TRIMASEL_LICENSE_END")
    Assert-Refused $a 'Rebuild trimasel.exe with the packaged LICENSE'
}

Invoke-Case 'rejects a stale embedded notice' {
    $bundle = New-Bundle 'bundle-stale'
    $stale = New-Repo 'repo-stale' 'A changed notice'
    Assert-Refused (Base-Args 'out-stale' $bundle $stale) 'Rebuild trimasel.exe'
}

Invoke-Case 'rejects a second conflicting embedded notice' {
    $a = Base-Args 'out-conflict' (New-Bundle 'bundle-conflict')
    $a.TrimaselExe = Join-Path $WorkDir 'conflict.exe'
    Copy-Item $exe $a.TrimaselExe
    Add-Notice $a.TrimaselExe $pendingRepo
    Assert-Refused $a 'Rebuild trimasel.exe'
}

Invoke-Case 'rejects a prefix of the embedded notice' {
    $bundle = New-Bundle 'bundle-prefix'
    $lastBreak = $clean.LastIndexOfAny([char[]]"`r`n")
    $prefix = New-Repo 'repo-prefix' ($clean.Substring(0, $lastBreak).TrimEnd())
    Assert-Refused (Base-Args 'out-prefix' $bundle $prefix) 'Rebuild trimasel.exe'
}

foreach ($missing in 'Copyright 2026 Mozkey contributors', 'seoto.BSD-LICENSE', 'Copyright (c) 2022 tawara', 'Copyright 2022 Google LLC', 'KEN_ALL.CSV', 'Copyright 2024 Mozilla Foundation', 'static Microsoft runtime', 'CC BY-SA 4.0') {
    Invoke-Case "rejects matching files missing $missing" {
        $id = $missing.Replace(' ', '-')
        $incomplete = New-Repo "repo-$id" ($clean.Replace($missing, 'removed'))
        $a = Base-Args "out-$id" (New-Bundle "bundle-$id") $incomplete
        $a.TrimaselExe = Join-Path $incomplete 'trimasel.exe'
        New-Exe $a.TrimaselExe
        Add-Notice $a.TrimaselExe $incomplete
        Assert-Refused $a 'Missing required notice'
    }
}

Invoke-Case 'rejects a scorer without the private model path' {
    $bundle = New-Bundle 'bundle-old'
    New-Exe (Join-Path $bundle 'mozc_zenz_scorer.exe')
    Assert-Refused (Base-Args 'out-old' $bundle) 'prepare-zenz-scorer'
}

Invoke-Case 'builds the documented layout with a manifest and a checksummed zip' {
    $bundle = New-Bundle 'bundle-ok'
    # A wildcard expansion would redirect the archive to the sibling.
    $sibling = Join-Path $WorkDir 'out 1'
    New-Item -ItemType Directory -Path $sibling | Out-Null
    $a = Base-Args 'out [1]' $bundle
    # Give each mock binary distinct bytes so a swapped input cannot pass.
    $sources = @{
        'trimasel.exe' = $a.TrimaselExe
        'LICENSE' = Join-Path $a.RepoRoot 'LICENSE'
        'NOTICE.md' = Join-Path $a.RepoRoot 'NOTICE.md'
        'USER-GUIDE.md' = Join-Path $a.RepoRoot 'docs/user-guide.md'
    }
    foreach ($binary in Get-ChildItem -LiteralPath $bundle -File) {
        [IO.File]::AppendAllText($binary.FullName, $binary.Name)
        $sources["mozc/$($binary.Name)"] = $binary.FullName
    }
    $inputHashes = @{}
    foreach ($path in $sources.Keys) {
        $inputHashes[$path] = (Get-FileHash -Algorithm SHA256 -LiteralPath $sources[$path]).Hash
    }
    if ($IsWindows) {
        # Copy-Item preserves Hidden, and the ZIP still includes the file.
        $launcher = $sources['mozc/trimasel_mozc_launcher.exe']
        [IO.File]::SetAttributes($launcher, [IO.FileAttributes]::Hidden)
    }
    $result = & $script @a
    if (-not $result.Releasable) { throw 'expected a releasable package' }
    if (Get-ChildItem -LiteralPath $sibling -Force) { throw 'ZIP escaped the literal output folder' }
    $pkg = $result.Package
    $expected = @('LICENSE', 'MANIFEST.txt', 'NOTICE.md', 'trimasel.exe', 'USER-GUIDE.md',
        'mozc/llama-server.exe', 'mozc/mozc_server.exe', 'mozc/mozc_zenz_scorer.exe',
        'mozc/trimasel_mozc_launcher.exe') | Sort-Object
    # Verify what a user extracts, including the single top-level folder.
    $unpacked = Join-Path $WorkDir 'extracted package'
    Expand-Archive -LiteralPath $result.Zip -DestinationPath $unpacked
    $folder = "TRIMASEL-$($a.Version)-windows-x64"
    $entries = @(Get-ChildItem -LiteralPath $unpacked -Force)
    if ($entries.Count -ne 1 -or $entries[0].Name -cne $folder) { throw 'unexpected ZIP root' }
    $root = Join-Path $unpacked $folder
    $script:extractedPackage = $root
    $actual = @(Get-ChildItem -LiteralPath $root -Recurse -File -Force |
            ForEach-Object { [IO.Path]::GetRelativePath($root, $_.FullName) -replace '\\', '/' }) | Sort-Object
    if (($actual -join ',') -cne ($expected -join ',')) { throw "ZIP layout: $($actual -join ', ')" }
    $manifest = Get-Content -LiteralPath (Join-Path $root 'MANIFEST.txt')
    $listed = @($manifest | Where-Object { $_ -match '^[0-9a-f]{64}  ' })
    if ($listed.Count -ne $expected.Count - 1) { throw "manifest lists $($listed.Count) files" }
    if ($result.Files -ne $listed.Count) { throw "assembly reported $($result.Files) files" }
    foreach ($path in $expected) {
        $file = Get-Item -LiteralPath (Join-Path $root $path) -Force
        $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $file.FullName).Hash
        $original = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $pkg $path)).Hash
        if ($hash -ne $original) { throw "ZIP changed $path" }
        if ($path -eq 'MANIFEST.txt') { continue }
        if ($hash -ne $inputHashes[$path]) { throw "ZIP does not match the input for $path" }
        $name = [regex]::Escape($path.Replace('/', '\'))
        if (-not ($listed -cmatch "^$($hash.ToLowerInvariant())  +$($file.Length)  $name$")) {
            throw "manifest hash, size or path is wrong for $path"
        }
    }
    if ($manifest -match 'NOT FOR RELEASE') { throw 'releasable package marked not for release' }
    $zipHash = (Get-FileHash -Algorithm SHA256 -LiteralPath $result.Zip).Hash.ToLowerInvariant()
    $recorded = (Get-Content -LiteralPath "$($result.Zip).sha256" -Raw).TrimEnd()
    if ("$zipHash  $folder.zip" -cne $recorded) { throw 'zip checksum file does not match' }
    # Both the stand-in executable and the package read the fixture, so
    # compare the extracted bytes with the input from before fixture creation.
    $actualNotice = [IO.File]::ReadAllBytes((Join-Path $root 'NOTICE.md'))
    if (![Linq.Enumerable]::SequenceEqual([Text.Encoding]::UTF8.GetBytes($clean), $actualNotice)) {
        throw 'Extracted NOTICE.md differs from the original notice text.'
    }
}

Invoke-Case 'rejects invisible extra characters in a candidate checksum record' {
    $check = Join-Path $PSScriptRoot 'check-candidate-zip.ps1'
    $zip = Join-Path $WorkDir 'candidate.zip'
    [IO.File]::WriteAllText($zip, 'fixture')
    $hash = (Get-FileHash -LiteralPath $zip).Hash.ToLowerInvariant()
    foreach ($record in "`0$hash  candidate.zip", "$hash  candi`u{00ad}date.zip") {
        [IO.File]::WriteAllText("$zip.sha256", $record)
        try {
            & $check -Zip $zip | Out-Null
            throw 'accepted a checksum record with an extra character'
        } catch {
            if ($_.Exception.Message -notlike 'The checksum file*') { throw }
        }
    }
}

Invoke-Case 'checks the candidate ZIP against the first hardware run' {
    $check = Join-Path $PSScriptRoot 'check-candidate-zip.ps1'
    $bundle = New-Bundle 'bundle-candidate'
    $a = Base-Args 'candidate 1' $bundle
    $zip = (& $script @a).Zip
    $hash = & $check -Zip $zip
    if ($hash -cne (Get-FileHash -LiteralPath $zip).Hash.ToLowerInvariant()) { throw 'wrong digest' }
    if ((& $check -Zip $zip -ExpectedSha256 $hash) -cne $hash) { throw 'same ZIP refused' }
    [IO.File]::AppendAllText($zip, 'changed')
    try {
        & $check -Zip $zip | Out-Null
        throw 'accepted a changed ZIP'
    } catch {
        if ($_.Exception.Message -notlike 'The checksum file*') { throw }
    }
    $newHash = (Get-FileHash -LiteralPath $zip).Hash.ToLowerInvariant()
    "$newHash  $(Split-Path $zip -Leaf)" | Set-Content -LiteralPath "$zip.sha256" -Encoding ascii
    try {
        & $check -Zip $zip -ExpectedSha256 $hash | Out-Null
        throw 'accepted another ZIP with a matching checksum file'
    } catch {
        if ($_.Exception.Message -notlike 'The candidate changed*') { throw }
    }
}

Invoke-Case 'accepts a bundle without the Visual C++ runtime (static runtime)' {
    $bundle = New-Bundle 'bundle-static'
    $a = Base-Args 'out-static' $bundle
    $result = & $script @a -NoZip
    if (Test-Path -LiteralPath (Join-Path $result.Package 'mozc/msvcp140.dll')) { throw 'unexpected runtime DLL' }
}

Invoke-Case 'refuses while NOTICE.md has pending items' {
    $bundle = New-Bundle 'bundle-pending'
    Assert-Refused (Base-Args 'out-pending' $bundle $pendingRepo) '2 pending item'
    if (Test-Path -LiteralPath (Join-Path $WorkDir 'out-pending')) { throw 'output folder was created' }
}

Invoke-Case 'counts pending items after a BOM, a CR and indented bullets' {
    $text = "`u{FEFF}[PENDING: first]`r  -`t[PENDING: second]`r`n-  [PENDING: third]`n-[PENDING: no space]"
    $fixture = New-Repo 'repo-marker-layout' $text
    $bundle = New-Bundle 'bundle-marker-layout'
    Assert-Refused (Base-Args 'out-marker-layout' $bundle $fixture) '3 pending item'
}

Invoke-Case 'refuses all ASCII and Turkish case variants regardless of culture' {
    $labels = @('')
    foreach ($choices in 'Pp', 'Ee', 'Nn', 'Dd', 'Iiİı', 'Nn', 'Gg') {
        $labels = foreach ($prefix in $labels) {
            foreach ($letter in $choices.ToCharArray()) { $prefix + $letter }
        }
    }
    if ($labels.Count -ne 256) { throw 'missing case variants' }
    $items = $labels | ForEach-Object { "  -`t[${_}: check]" }
    $examples = "[PENDiNG]`nSee [pending:`n-[pendıng:`n[PENDİNGS:`n[PENDI`u{307}NG:`n[PENDあNG:"
    $text = ($items -join "`n") + "`n" + $examples
    $fixture = New-Repo 'repo-marker-case' $text
    $bundle = New-Bundle 'bundle-marker-case'
    $original = [Globalization.CultureInfo]::CurrentCulture
    try {
        foreach ($locale in 'en-US', 'tr-TR') {
            [Globalization.CultureInfo]::CurrentCulture = [Globalization.CultureInfo]::GetCultureInfo($locale)
            $a = Base-Args "out-marker-$locale" $bundle $fixture
            Assert-Refused $a '^NOTICE\.md has 256 pending item'
            if (Test-Path -LiteralPath $a.Out) { throw "created output under $locale" }
            $expected = ("`n" * 256) + $examples
            if (!(Get-ReleaseFixtureNotice $text).Equals($expected, [StringComparison]::Ordinal)) {
                throw "incorrect release fixture under $locale"
            }
        }
    } finally {
        [Globalization.CultureInfo]::CurrentCulture = $original
    }
}

Invoke-Case 'builds a not-for-release test package with -AllowPendingNotices' {
    $bundle = New-Bundle 'bundle-test'
    $a = Base-Args 'out-test' $bundle $testRepo
    $a.TrimaselExe = $pendingExe
    $result = & $script @a -AllowPendingNotices
    if ($result.Releasable) { throw 'marked releasable' }
    if ((Split-Path $result.Package -Leaf) -ne 'TRIMASEL-0.1.0-beta.1-windows-x64-not-for-release') { throw "name: $($result.Package)" }
    if (-not (Select-String -LiteralPath (Join-Path $result.Package 'MANIFEST.txt') -Pattern 'NOT FOR RELEASE' -Quiet)) {
        throw 'manifest lacks the not-for-release line'
    }
    $unpacked = Join-Path $WorkDir 'extracted test package'
    Expand-Archive -LiteralPath $result.Zip -DestinationPath $unpacked
    $script:pendingPackage = Join-Path $unpacked (Split-Path $result.Package -Leaf)
    $notice = Read-FixtureText $pendingPackage 'NOTICE.md'
    if (!$notice.Equals((Read-FixtureText $testRepo 'NOTICE.md'), [StringComparison]::Ordinal)) {
        throw 'the test ZIP lost pending notices'
    }
}

Invoke-Case 'keeps the checkout notice in the package used for consent' {
    $script:consentPackage = if ($hasPending) { $pendingPackage } else { $extractedPackage }
    $notice = Read-FixtureText $consentPackage 'NOTICE.md'
    if (!$notice.Equals($sourceNotice, [StringComparison]::Ordinal)) {
        throw 'The consent package contains a different NOTICE.md from the checkout.'
    }
}

Invoke-Case 'refuses a bundle that contains a model file' {
    $bundle = New-Bundle 'bundle-gguf'
    New-Exe (Join-Path $bundle 'zenz.gguf')
    Assert-Refused (Base-Args 'out-gguf' $bundle) 'never bundled \(D2\)'
}

Invoke-Case 'refuses a bundle with a models folder (test bundle)' {
    $bundle = New-Bundle 'bundle-models'
    New-Exe (Join-Path $bundle 'models/zenz-v3.2-small-Q5_K_M.gguf')
    Assert-Refused (Base-Args 'out-models' $bundle) 'never bundled \(D2\)'
}

Invoke-Case 'refuses Qt libraries' {
    $bundle = New-Bundle 'bundle-qt'
    New-Exe (Join-Path $bundle 'Qt6Core.dll')
    Assert-Refused (Base-Args 'out-qt' $bundle) 'LGPL-3.0'
}

Invoke-Case 'refuses unknown files' {
    $bundle = New-Bundle 'bundle-extra'
    New-Exe (Join-Path $bundle 'mozc_tool.exe')
    Assert-Refused (Base-Args 'out-extra' $bundle) 'not part of the conversion bundle'
}

Invoke-Case 'refuses an extra executable with a soft hyphen in a required name' {
    $bundle = New-Bundle 'bundle-lookalike'
    New-Exe (Join-Path $bundle "mozc_`u{00ad}server.exe")
    Assert-Refused (Base-Args 'out-lookalike' $bundle) 'not part of the conversion bundle'
}

Invoke-Case 'refuses a bundle without the scorer' {
    $bundle = New-Bundle 'bundle-missing'
    Remove-Item -LiteralPath (Join-Path $bundle 'mozc_zenz_scorer.exe')
    Assert-Refused (Base-Args 'out-missing' $bundle) 'mozc_zenz_scorer.exe: missing'
}

Invoke-Case 'refuses even a complete set of VC runtime DLLs' {
    $bundle = New-Bundle 'bundle-runtime'
    foreach ($dll in 'msvcp140.dll', 'vcruntime140.dll', 'vcruntime140_1.dll') {
        New-Exe (Join-Path $bundle $dll)
    }
    Assert-Refused (Base-Args 'out-runtime' $bundle) 'not part of the conversion bundle'
}

foreach ($dll in 'VCRUNTIME140_1.dll', 'VCCORLIB140.DLL') {
    foreach ($delay in $false, $true) {
        Invoke-Case "rejects an import of $dll even without bundled DLLs (delay=$delay)" {
            $bundle = New-Bundle "bundle-import-$dll-$delay"
            New-Exe (Join-Path $bundle 'mozc_server.exe') $dll -Delay:$delay
            Assert-Refused (Base-Args "out-import-$dll-$delay" $bundle) 'Dynamic Visual C'
        }
    }
}

foreach ($kind in 'dll', 'non-executable', 'pe32') {
    Invoke-Case "rejects a $kind image named as an x64 executable" {
        $bundle = New-Bundle "bundle-$kind"
        $path = Join-Path $bundle 'llama-server.exe'
        $image = [IO.File]::ReadAllBytes($path)
        # COFF characteristics at 150, optional header magic at 152.
        switch ($kind) {
            'dll' { $image[151] = 0x20 }
            'non-executable' { $image[150] = 0 }
            'pe32' { $image[153] = 1 }
        }
        [IO.File]::WriteAllBytes($path, $image)
        Assert-Refused (Base-Args "out-$kind" $bundle) 'Expected an x64 executable'
    }
}

Invoke-Case 'refuses a file that is not a Windows executable' {
    $bundle = New-Bundle 'bundle-not-pe'
    Set-Content -LiteralPath (Join-Path $bundle 'llama-server.exe') -Value 'text'
    Assert-Refused (Base-Args 'out-not-pe' $bundle) 'not a Windows executable'
}

Invoke-Case 'refuses to overwrite an earlier package' {
    $bundle = New-Bundle 'bundle-twice'
    $a = Base-Args 'out-twice' $bundle
    & $script @a | Out-Null
    Assert-Refused $a 'already exists'
}

foreach ($versionCase in @(
    @{ Name = 'full-width'; Value = '０.1.0' }
    @{ Name = 'newline'; Value = "0.1.0-beta.1`n" }
)) {
    Invoke-Case "rejects a $($versionCase.Name) version before creating output" {
        $a = Base-Args "out-$($versionCase.Name)" (New-Bundle "bundle-$($versionCase.Name)")
        $a.Version = $versionCase.Value
        Assert-Refused $a 'is not of the form'
        if (Test-Path -LiteralPath $a.Out) { throw 'invalid version created output' }
    }
}

Invoke-Case 'refuses a malformed version' {
    $bundle = New-Bundle 'bundle-version'
    $a = Base-Args 'out-version' $bundle
    $a.Version = 'beta'
    Assert-Refused $a 'is not of the form'
}

if ($failures -gt 0) {
    Write-Host "$failures case(s) failed."
    exit 1
}
Write-Host 'All cases passed.'
if ($PassThru) { $consentPackage }
