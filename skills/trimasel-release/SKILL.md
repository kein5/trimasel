---
name: trimasel-release
description: Prepare, verify or publish a TRIMASEL Windows portable ZIP, stable tag and GitHub release. Use for release rehearsals and post-publication checks. Preparation alone authorizes no publication.
---

# Release TRIMASEL

Follow [AGENTS.md](../../AGENTS.md). Work from the repository root. Record the commit, version, ZIP SHA-256 and evidence together. Stop at the requested stage. Require explicit authorization for remote changes, including creating main, pushing a tag and publishing assets.

## 1. Select the commit

- Check branch, HEAD and status. Start a topic branch from updated develop. Set `workspace.package.version` in Cargo.toml to the approved version without the v prefix. Run `cargo check --workspace` and review Cargo.lock for workspace-only changes. Check the guide, notices, bilingual release notes and [roadmap](../../docs/roadmap.md) gates. Merge via a merge commit into develop after review.
- Freeze the approved integration SHA. On a clean checkout run `mise run check-tools`, `cargo test --workspace --locked` and the [Rust workflow](../../.github/workflows/rust.yml) checks on Windows and Linux, including both assembly tests, Clippy, formatting and cargo-deny. Record each result. Stand-ins only exercise the packaging pipeline.

## 2. Build and identify one candidate

Follow [M6](../../docs/m6-beta-packaging.md) sections 2 and 3.4 on Windows x64. Record source revisions. Prepare the scorer before Bazel and build the four conversion executables from source. In PowerShell 7 set the paths below to verified inputs and fresh output directories. Set `$version` to the package version. Stop on every failure, including nonzero native exit codes.

```powershell
cargo build --release --locked -p trimasel-app
$exe = 'target/release/trimasel.exe'
& $exe --version
(Get-Item $exe).VersionInfo
./scripts/assemble-mozc-bundle.ps1 -BazelOut $bazelOut -ForkSource $forkSrc -LlamaServer $llamaExe -Out $bundle
./scripts/assemble-beta-package.ps1 -TrimaselExe $exe -ConversionBundle $bundle -Version $version -Out $out
$zip = Join-Path $out "TRIMASEL-$version-windows-x64.zip"
./scripts/check-candidate-zip.ps1 -Zip $zip
$digest = (Get-FileHash $zip -Algorithm SHA256).Hash
Expand-Archive -LiteralPath $zip -DestinationPath $fresh
$env:TRIMASEL_TEST_PACKAGE = Join-Path $fresh "TRIMASEL-$version-windows-x64"
cargo test --locked -p trimasel-app --bin trimasel -- --ignored --exact services::tests::packaged_consent_without_model
```

Require exactly one passing test. Compare the sole archive root and complete file list with M6 section 2. Match the eight payloads byte for byte to the executable, bundle, LICENSE, NOTICE.md and docs/user-guide.md. Verify MANIFEST.txt paths, sizes, hashes and version. Reject extra entries, models, DLLs and pending notices. Match CLI, PE and menu versions. Keep the ZIP and its .zip.sha256 unchanged. Never use test overrides.

## 3. Verify installation and hardware

- Before each run use `./scripts/check-candidate-zip.ps1 -Zip $zip -ExpectedSha256 $digest`. Restart verification if the candidate changes. In an isolated Windows profile test offline first use, conversion, consent and attribution. Only with a separately approved model run the M6 packaged_zenz_consent_and_attribution test.
- Seed synthetic settings, learning, dictionary and any approved model in the prior build. For a first release use a recorded earlier candidate. Exit, replace only the program directory and compare %LOCALAPPDATA%\trimasel before relaunch. Verify retained behavior after relaunch and data survival after removing the program. Test explicit data deletion only in that disposable profile.
- Reserve Steam Frame after the shared slot is released. Restore the SteamVR view and follow the [hardware checklist](../../docs/0.1.0-hardware-checks.md) for two hands, worn readability and comfort, and disconnected first launch. Use private test fields. Record versions, real or virtual controllers, results and blockers separately. Leave unobserved checks unverified. Hold publication for unresolved gates.

## 4. Publish and read back

1. Confirm authorization, green checks and the approved SHA. For 0.1.0 create main from that SHA. For later releases integrate via the approved stable PR. Verify remote main and its tree against the tested candidate. Requalify changed builds. Never move an existing tag.
2. Set `$stable` to the verified main SHA and `$tag` to the approved tag (for example v0.1.0). Check remote tags and existing releases first. Run `git tag -a $tag $stable -m "TRIMASEL $version"` and `git push origin "refs/tags/$tag"`. Verify the remote peeled SHA.
3. Include the digest, installation, data retention and known limitations in bilingual notes. Run `gh release create $tag $zip "$zip.sha256" --verify-tag --draft --title "TRIMASEL $version" --notes-file $notes`. Inspect the draft and both assets. Publish with `gh release edit $tag --draft=false` only when authorized.
4. Read back `gh release view $tag --json url,tagName,isDraft,isPrerelease,body,assets`. Check visibility, stable status, text, filenames and sizes. Download both assets with `gh release download $tag --dir $empty` into a new directory. Check the downloaded pair and repeat with the saved digest. Repeat extraction and content checks. Report the URL, SHA, digest and results. On mismatch stop distribution and escalate without replacing assets silently.

# 日本語

[AGENTS.md](../../AGENTS.md)に従い、リポジトリ直下で作業します。コミット、版、ZIPのSHA-256と検証記録をまとめます。依頼された段階で止めます。mainの作成、タグの送信、配布物の公開などの外部操作には明示的な許可が必要です。

## 1. コミットの選定

- ブランチ、HEAD、差分を確認し、最新のdevelopから作業ブランチを切ります。Cargo.tomlの `workspace.package.version` に先頭のvを除いた承認済みの版を設定します。`cargo check --workspace` 後にCargo.lockの変更がワークスペース内に限られることを確認します。ガイド、権利表記、日英のリリースノート、[ロードマップ](../../docs/roadmap.md)の条件を確認し、レビュー後にマージコミットでdevelopに統合します。
- 承認済みの統合SHAを固定します。クリーンな環境で `mise run check-tools` と `cargo test --workspace --locked` を実行します。WindowsとLinuxで[既存CI](../../.github/workflows/rust.yml)に従い、組み立て試験2種、Clippy、整形、cargo-denyを含む結果を記録します。代替ファイルで確認できるのは組み立て工程までです。

## 2. 候補の作成と識別

Windows x64で[M6](../../docs/m6-beta-packaging.md)の2節と3.4節に従います。ソースの版を記録し、Bazel実行前にスコアラーを準備して変換用の4本をソースからビルドします。PowerShell 7で確認済みの入力パス、新しい出力先、製品版番号の `$version` を設定し、英語版2節のコマンドを順に実行します。外部コマンドの終了コードが非ゼロの場合も失敗として止めます。

試験がちょうど1件成功したことを確認します。ZIP直下のフォルダーが1つで、全内容がM6の2節と一致することを確認します。8ファイルを実行ファイル、変換一式、LICENSE、NOTICE.md、docs/user-guide.mdの原本とバイト単位で照合します。MANIFEST.txtのパス、サイズ、ハッシュ、版を確認します。余分な項目、モデル、DLL、未確定の権利表記があれば止めます。CLI、PE、メニューの版を照合します。試験用のオプションは使わず、ZIPと.zip.sha256をそのまま保管します。

## 3. 導入と実機の検証

- 毎回 `./scripts/check-candidate-zip.ps1 -Zip $zip -ExpectedSha256 $digest` で照合します。候補が変わったら最初から検証します。隔離したWindowsプロファイルでオフライン初回起動、変換、同意、帰属表示を確認します。別途承認済みのモデルがある場合だけM6の packaged_zenz_consent_and_attribution 試験を実行します。
- 旧版でテスト用の設定、学習、辞書、承認済みモデルを用意します。初版では記録済みの旧候補を使います。終了後にプログラムのフォルダーだけを交換し、再起動前に %LOCALAPPDATA%\trimasel の内容を更新前と比較します。再起動後の動作とプログラム削除後のデータ保持を確認します。明示的なデータ削除は使い捨てプロファイル内だけで試します。
- 共用枠の解放後にSteam Frameを確保します。SteamVRの表示を復旧し、[実機手順](../../docs/0.1.0-hardware-checks.md)に従って両手入力、装着時の読みやすさと快適さ、切断状態での初回起動を確認します。非公開の試験欄を使います。環境の版、実機と仮想の区別、結果、阻害要因を記録します。未確認の項目は未検証とし、公開条件が残る場合は公開を保留します。

## 4. 公開と読み返し

1. 許可、CI成功、承認済みSHAを確認します。0.1.0ではそのSHAからmainを作成します。以降は承認済みの安定版PRで統合します。リモートのmainとツリーを検証済み候補と照合し、ビルドが変われば再検証します。既存タグは移動しません。
2. 確認したmainのSHAを `$stable`、承認済みタグ（例 v0.1.0）を `$tag` に設定します。リモートのタグと既存リリースを確認し、英語版4節のコマンドで注釈付きタグを作成・送信します。リモートのタグが指すコミットを照合します。
3. 日英のノートにハッシュ、導入方法、データ保持、既知の制約を記載します。英語版4節のコマンドで下書きを作成し、本文と添付2点を確認します。許可がある場合だけ公開します。
4. 同節のコマンドで公開状態、安定版の区分、本文、ファイル名、サイズを読み返します。空のディレクトリに2点を再取得し、付属のハッシュと保管済みハッシュの両方で照合します。展開と内容確認を繰り返します。URL、SHA、ハッシュ、結果を報告します。不一致なら配布を止めて報告し、無断で差し替えません。
