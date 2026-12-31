# Upstream Mozc validation build

[日本語](#日本語)

Use a disposable checkout of [google/mozc 3.35.6354](https://github.com/google/mozc/tree/0136c35782536cb43d710575c311cd4185982738) (tag dated 2026-10-27). Run these PowerShell commands from TRIMASEL in an x64 MSVC shell with Bazelisk. Set `$checkout` to the checkout root and `$bundle` to a new absolute directory. The script edits the checkout and refuses dirty trees.

```powershell
./scripts/prepare-upstream-mozc.ps1 -Checkout $checkout
$buildProfile = New-Item -ItemType Directory -Path (Join-Path $checkout 'build-profile') -ErrorAction Stop
$previousProfile = $env:TRIMASEL_MOZC_PROFILE_DIR
Push-Location "$checkout/src" -ErrorAction Stop
try {
    $env:TRIMASEL_MOZC_PROFILE_DIR = $buildProfile.FullName
    $flags = @(
        '--config=release_build', '--features=static_link_msvcrt',
        '--platforms=//:windows-x86_64', '--host_platform=//:windows-x86_64',
        '--action_env=TRIMASEL_MOZC_PROFILE_DIR', '--host_action_env=TRIMASEL_MOZC_PROFILE_DIR'
    )
    bazelisk --nowindows_enable_symlinks build @flags //server:mozc_server_win //server:trimasel_mozc_launcher
    if ($LASTEXITCODE) { throw 'Bazel build failed' }
    $out = bazelisk --nowindows_enable_symlinks info @flags output_path
    if ($LASTEXITCODE) { throw 'Missing Bazel output' }
    $paths = @($out | Where-Object { [IO.Path]::IsPathRooted($_) })
    if ($paths.Count -ne 1) { throw 'Expected one Bazel output path' }
    $dirs = Get-ChildItem -LiteralPath $paths[0] -Directory -ErrorAction Stop
    New-Item -ItemType Directory -Path $bundle -ErrorAction Stop
    foreach ($exe in "mozc_server_win.exe", "trimasel_mozc_launcher.exe") {
        $found = @($dirs | ForEach-Object {
            $file = Join-Path $_.FullName "bin/server/$exe"
            if (Test-Path -LiteralPath $file -PathType Leaf) { Get-Item -LiteralPath $file }
        })
        if ($found.Count -ne 1) { throw "Expected one build of $exe" }
        Copy-Item -LiteralPath $found[0].FullName -Destination (Join-Path $bundle ($exe.Replace("_win.exe", ".exe"))) -ErrorAction Stop
    }
} finally {
    $env:TRIMASEL_MOZC_PROFILE_DIR = $previousProfile
    Pop-Location
}
$env:TRIMASEL_TEST_UPSTREAM_MOZC_DIR = $bundle
cargo test -p trimasel-mozc --test conversion upstream_mozc_switch -- --ignored
```

The dictionary generators also use Mozc's profile code. On Windows, `gen_emoticon_rewriter_data.exe` exited with code 87 without the profile variable. With the variable set to a dedicated folder it generated both files. Pass the variable to Bazel's target and host actions. Keep `build-profile` in the disposable checkout, outside the bundle and separate from the runtime profile. The example uses MSVC for both the tools and the server.

The launcher starts the low-integrity server under the parent job. A missing profile path stops startup. The application uses `profile/mozc-upstream` for upstream and leaves `profile/mozc` intact. The ignored test creates a temporary profile. Do not distribute this test bundle. Verify the linked components and update notices before packaging.

For manual validation with [the local scorer](https://github.com/kein5/trimasel/pull/334), place `trimasel_zenz.exe` in the upstream bundle and set `TRIMASEL_MOZC_DIR` to that directory for the test process only. The app checks the model through its existing consent and verification flow. The packaged default ignores the validation scorer.

## Check the conversion server's network activity

Set `$bundle` to the upstream server and launcher folder. This Windows test needs no model or local scorer. Run it from the repository root after Cargo has cached the dependencies.

```powershell
$env:TRIMASEL_TEST_UPSTREAM_MOZC_DIR = $bundle
cargo test --release --locked --offline -p trimasel-mozc --test isolation -- --ignored --exact upstream_conversion_makes_no_outbound_connections --nocapture
```

The test reads the Windows TCP and UDP tables during conversion and before each Enter. It checks that the supervised process group includes the server. For that group, the test rejects UDP sockets and TCP endpoints outside the loopback interface.

A short connection can open and close between samples. The test covers the upstream server without a model. It does not exercise the separate scorer or a first launch with the network disconnected.

## Candidate order after a restart and history removal

Set `$mozkey` to the absolute path of a Mozkey bundle and keep `$bundle` from the build above. Run this test from the TRIMASEL root on Windows after Cargo has cached the locked dependencies. The test uses a separate temporary profile for each server. It enables history and disables Zenz. It needs no model.

```powershell
$env:TRIMASEL_TEST_MOZKEY_DIR = $mozkey
$env:TRIMASEL_TEST_UPSTREAM_MOZC_DIR = $bundle
cargo test -p trimasel-mozc --release --locked --offline --test history -- --ignored --exact upstream_and_mozkey_order_after_restart_and_history_clear --nocapture
```

The test types `kisha`, previews the second candidate and cancels it. The first 5 entries must keep their order. It then commits the second candidate once. The choice must move to the top and the new order must survive a server restart. Clearing history must restore the original order immediately and after another restart.

On Windows 11 (build 26320.9877), both Mozkey v1.4.0 and upstream Mozc 3.35.6354 started with 「記者」 first. Committing 「貴社」 once moved it to the top. After the test cleared history, 「記者」 returned to first place. The test checks the visible order for one reading. It cannot establish that every stored record was deleted.

## Shutdown and recovery after a crash

On Windows, close TRIMASEL before running the tests. Set `$bundle` to the upstream server and launcher folder. Run the command from the repository root with the Cargo dependencies already cached. No model is required.

```powershell
$env:TRIMASEL_TEST_UPSTREAM_MOZC_DIR = $bundle
cargo test -p trimasel-mozc --release --locked --offline --test lifecycle -- --ignored --test-threads=1 upstream_ --nocapture
```

Two tests check that the supervised processes exit after a normal shutdown or when the test host is forcibly stopped. A third test stops its own server during input. The next key must commit `b` as plain text. After the server restarts, typing `ka` and pressing Enter must commit 「か」 in the same session.

# 日本語

[google/mozc 3.35.6354](https://github.com/google/mozc/tree/0136c35782536cb43d710575c311cd4185982738)（タグの日付は2026-10-27）の作業用コピーを用意します。Bazeliskを使えるx64 MSVC環境でTRIMASELのルートから上記のPowerShellコマンドを実行します。`$checkout`はコピーのルート、`$bundle`は新規フォルダーの絶対パスです。スクリプトはコピーを書き換えます。未コミットの変更がある場合は中止します。

辞書の生成にもMozcのプロファイルが必要です。Windowsで保存先を指定せずに実行すると、`gen_emoticon_rewriter_data.exe` は終了コード87で止まりました。専用の保存先を指定するとファイルを2つ生成できました。

Bazelにはツールとサーバーの両方をビルドするときに保存先の環境変数を渡します。作業用コピー内の `build-profile` は実行時のプロファイルと分け、配布用のファイルに含めません。上の例では両方のビルドにMSVCを使います。

ランチャーは親ジョブ内で低整合性のサーバーを起動します。プロファイルの指定がなければ起動を中止します。アプリは上流版に`profile/mozc-upstream`を使い、`profile/mozc`を残します。上記のテストには一時プロファイルを使います。検証用のため配布しません。配布前にリンク対象を検証して権利表示を更新します。


[ローカル補正](https://github.com/kein5/trimasel/pull/334)を手動で検証する場合は上流版のフォルダーに`trimasel_zenz.exe`を置きます。試験用プロセスだけで`TRIMASEL_MOZC_DIR`にそのフォルダーを指定します。モデルには既存の同意と検証の仕組みを使います。配布版の既定構成では検証用の補正プログラムを使いません。

## 変換サーバーの通信を調べる

Windowsで `$bundle` に上流版のサーバーと起動用プログラムがあるフォルダーを指定します。モデルと補正プログラムは不要です。Cargoが依存パッケージを取得済みの状態で、リポジトリのルートから実行してください。

```powershell
$env:TRIMASEL_TEST_UPSTREAM_MOZC_DIR = $bundle
cargo test --release --locked --offline -p trimasel-mozc --test isolation -- --ignored --exact upstream_conversion_makes_no_outbound_connections --nocapture
```

変換中とEnterを押す直前にWindowsのTCPとUDPの一覧を読み、監視対象に変換サーバーが含まれることを確認します。監視対象のプロセスがUDPのソケットを開いているか、TCPでループバック以外のアドレスを使っていると試験は失敗します。

観測の合間に始まって終わる短い通信は見逃すことがあります。対象はモデルなしの上流版です。別のプロセスで動く補正プログラムの通信や、回線を切った状態での初回起動はこの試験では確認できません。

## 再起動と履歴消去後の候補順

Windowsで `$mozkey` にMozkeyのフォルダーの絶対パスを指定します。`$bundle` には上のビルドで指定した保存先を使います。

Cargoが必要な依存パッケージを取得済みの状態で、TRIMASELのルートから次の試験を実行してください。

サーバーごとに試験用の一時プロファイルを用意し、学習を有効にしてZenzを無効にします。モデルは不要です。

```powershell
$env:TRIMASEL_TEST_MOZKEY_DIR = $mozkey
$env:TRIMASEL_TEST_UPSTREAM_MOZC_DIR = $bundle
cargo test -p trimasel-mozc --release --locked --offline --test history -- --ignored --exact upstream_and_mozkey_order_after_restart_and_history_clear --nocapture
```

試験では `kisha` と入力して2番目の候補を選び、確定せずに取り消します。上位5件の順序が変わっていないことを確かめてから、2番目の候補を1回だけ確定します。

確定した語が先頭に移り、サーバーの再起動後も並びが変わらないかを調べます。履歴を消した直後と再び起動した後は元の順序に戻っているかを確認します。

Windows 11（ビルド26320.9877）でMozkey v1.4.0と上流版Mozc 3.35.6354を試しました。どちらも最初の候補は「記者」です。「貴社」を1回確定すると先頭に移り、履歴を消すと「記者」に戻りました。

この試験で分かるのは1つの読みに対する候補順です。保存したすべての記録が消えたかどうかは分かりません。

## 終了時の確認と異常終了後の復帰

WindowsでTRIMASELを終了し、上流版のサーバーと起動用プログラムがあるフォルダーを `$bundle` に指定します。Cargoが依存パッケージを取得済みの状態で、リポジトリのルートから実行してください。モデルは不要です。

```powershell
$env:TRIMASEL_TEST_UPSTREAM_MOZC_DIR = $bundle
cargo test -p trimasel-mozc --release --locked --offline --test lifecycle -- --ignored --test-threads=1 upstream_ --nocapture
```

通常どおりに終了したときと、試験用の親プロセスを強制終了したときに、監視していたプロセスが残らないことを確かめます。

もう1つの試験では入力中に試験用のサーバーを停止します。直後に押した `b` が英字のまま確定し、再起動後に同じ入力セッションで `ka` と打ってEnterを押すと「か」が確定すれば合格です。
