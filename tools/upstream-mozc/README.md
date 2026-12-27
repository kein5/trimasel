# Upstream Mozc validation build

[日本語](#日本語)

Use a disposable checkout of [google/mozc 3.35.6354](https://github.com/google/mozc/tree/0136c35782536cb43d710575c311cd4185982738) (tag dated 2026-10-27). Run these PowerShell commands from TRIMASEL in an x64 MSVC shell with Bazelisk. Set `$checkout` to the checkout root and `$bundle` to a new absolute directory. The script edits the checkout and refuses dirty trees.

```powershell
./scripts/prepare-upstream-mozc.ps1 -Checkout $checkout
Push-Location "$checkout/src"
try {
    bazelisk --nowindows_enable_symlinks build --config release_build --features=static_link_msvcrt --platforms=//:windows-x86_64 //server:mozc_server_win //server:trimasel_mozc_launcher
    if ($LASTEXITCODE) { throw 'Bazel build failed' }
    $out = bazelisk --nowindows_enable_symlinks info output_path
    if ($LASTEXITCODE) { throw 'Missing Bazel output' }
    New-Item -ItemType Directory -Path $bundle -ErrorAction Stop
    foreach ($exe in "mozc_server_win.exe", "trimasel_mozc_launcher.exe") {
        $found = @(Get-ChildItem $out -Recurse -Filter $exe -File | Where-Object { $_.Directory.Name -eq "server" })
        if ($found.Count -ne 1) { throw "Expected one build of $exe" }
        Copy-Item $found[0].FullName (Join-Path $bundle ($exe.Replace("_win.exe", ".exe"))) -ErrorAction Stop
    }
} finally { Pop-Location }
$env:TRIMASEL_TEST_UPSTREAM_MOZC_DIR = $bundle
cargo test -p trimasel-mozc --test conversion upstream_mozc_switch -- --ignored
```

The launcher starts the low-integrity server under the parent job. A missing profile path stops startup. The application uses `profile/mozc-upstream` for upstream and leaves `profile/mozc` intact. The ignored test creates a temporary profile. Do not distribute this test bundle. Verify the linked components and update notices before packaging.

For manual validation with [the local scorer](https://github.com/kein5/trimasel/pull/334), place `trimasel_zenz.exe` in the upstream bundle and set `TRIMASEL_MOZC_DIR` to that directory for the test process only. The app checks the model through its existing consent and verification flow. The packaged default ignores the validation scorer.

# 日本語

[google/mozc 3.35.6354](https://github.com/google/mozc/tree/0136c35782536cb43d710575c311cd4185982738)（タグの日付は2026-10-27）の作業用コピーを用意します。Bazeliskを使えるx64 MSVC環境でTRIMASELのルートから上記のPowerShellコマンドを実行します。`$checkout`はコピーのルート、`$bundle`は新規フォルダーの絶対パスです。スクリプトはコピーを書き換えます。未コミットの変更がある場合は中止します。

ランチャーは親ジョブ内で低整合性のサーバーを起動します。プロファイルの指定がなければ起動を中止します。アプリは上流版に`profile/mozc-upstream`を使い、`profile/mozc`を残します。上記のテストには一時プロファイルを使います。検証用のため配布しません。配布前にリンク対象を検証して権利表示を更新します。


[ローカル補正](https://github.com/kein5/trimasel/pull/334)を手動で検証する場合は上流版のフォルダーに`trimasel_zenz.exe`を置きます。試験用プロセスだけで`TRIMASEL_MOZC_DIR`にそのフォルダーを指定します。モデルには既存の同意と検証の仕組みを使います。配布版の既定構成では検証用の補正プログラムを使いません。
