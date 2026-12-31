# M6 beta packaging: Windows package, model consent flow, and license notices

Status: first M6 work package (Issue #11), 2026-12-01. Authoritative language: English; the Japanese edition follows ([日本語](#日本語)).

This package adds the parts of Issue #11 that do not depend on M2–M5: the package assembly, the Zenz download flow with consent and verification, and the license notices. The keyboard menu displays the consent and license screens (Section 3.5).

## 1. What this package contains

| Path | Role |
|---|---|
| `NOTICE.md` | Third-party notices for everything in the package and for the optional Zenz model, with license texts taken from the upstream sources. Start each unconfirmed item with `[PENDING: …]` in uppercase. You can indent the line. For a list item, leave at least one space or tab between `-` and the marker. |
| `crates/trimasel-models` | OS-independent model handling: the pinned catalog (`ZENZ_V3_2_SMALL`), the consent dialog contents and `Consent` token, `ModelStore` (check, download, add from file, remove), SHA-256, and the license screen contents. Depends only on `trimasel-platform`. |
| `crates/trimasel-platform/src/download.rs` | `Downloader` boundary (one HTTPS `GET`, streamed to a sink) and `parse_https_url`. |
| `crates/trimasel-platform/src/windows/download.rs` | `WinHttpDownloader`: WinHTTP with the system proxy and certificate store, TLS 1.2/1.3, redirects only from HTTPS to HTTPS. |
| `StoragePaths::remove_user_data` | Deletes TRIMASEL's data folder when you choose to remove your data on uninstall. Deletes only folders named `trimasel`. |
| `MozcBackendConfig::zenz_model` | Passes the verified model path to the conversion server as `TRIMASEL_MOZC_ZENZ_MODEL` (Section 3.4). |
| `scripts/assemble-beta-package.ps1` | Builds the portable ZIP package and refuses unsafe inputs (Section 2). |
| `scripts/test-assemble-beta-package.ps1` | Checks every rule of the assembly script with stand-in files. |

No new third-party dependency was added. The WinHTTP bindings come from the already pinned `windows-sys` 0.61.2 (feature `Win32_Networking_WinHttp`). SHA-256 is implemented in `trimasel-models` and checked against the FIPS 180-4 example vectors.

## 2. Windows package

The first beta is a portable ZIP archive. No installer tool is adopted yet (Section 6, decision 1).

```text
TRIMASEL-<version>-windows-x64\
  trimasel.exe
  LICENSE              TRIMASEL's MIT license
  NOTICE.md            third-party notices
  USER-GUIDE.md        English and Japanese user guide
  MANIFEST.txt         SHA-256, size, and path of every other file
  mozc\
    mozc_server.exe, mozc_zenz_scorer.exe, trimasel_mozc_launcher.exe,
    llama-server.exe
```

Prepare the scorer before Bazel (Section 3.4). Build it after `scripts/assemble-mozc-bundle.ps1` (without `-ModelForTests`):

```bat
pwsh scripts/assemble-beta-package.ps1 -TrimaselExe target\release\trimasel.exe ^
  -ConversionBundle <bundle folder> -Version 0.1.0-beta.1 -Out <folder>
```

The script writes the folder, `<name>.zip`, and `<name>.zip.sha256`. It refuses to build when:

- the conversion bundle holds a model (`*.gguf` or a `models` folder; D2), a Qt library (LGPL-3.0; V1), a missing executable, any runtime DLL, or any other file;
- a file intended to run as an executable lacks an x64 PE32+ header or the executable flag, has the DLL flag, or imports a VC runtime DLL (including delayed imports).
- `NOTICE.md` has a pending marker. `-AllowPendingNotices` builds a test package named `…-not-for-release` instead, and `MANIFEST.txt` says so;
- the output already exists.

Write `[PENDING:` in uppercase. The Rust check and the ZIP builder recognize all 128 uppercase and lowercase ASCII combinations in any locale. They also recognize `İ` and `ı` in place of `I`. For example, a single line starting with `[pendıng:` blocks release. A reference to the marker in the middle of a sentence does not count.

Install, upgrade, and uninstall follow from the layout:

- **Install**: extract the folder anywhere you can write to; no administrator rights are needed.
- **Upgrade**: replace the folder with the newer one. Settings, conversion learning, the user dictionary, and downloaded models live in `%LOCALAPPDATA%\trimasel\` (`StoragePaths`), outside the package, so they are kept.
- **Uninstall**: delete the folder. Your data stays unless you also choose to remove it; `StoragePaths::remove_user_data` deletes `%LOCALAPPDATA%\trimasel\` and nothing else. TRIMASEL never writes to `%LOCALAPPDATA%\Mozc`, `LocalLow\Mozc`, or the Windows IME settings (M1, `desktop_ime_profiles_and_pipes_are_untouched`).

## 3. Zenz model: consent, download, and verification

### 3.1 Flow

1. At startup with the Mozkey scorer present, the app calls `ModelStore::check(&ZENZ_V3_2_SMALL)` on `StoragePaths::models`. It reads local files only. `Missing` or `Invalid` keeps Zenz off; Japanese input works without it. `check` also deletes a leftover `.part` file, renames a file you placed under its source name (`ggml-model-Q5_K_M.gguf`), and restores a missing attribution file. If a directory occupies the model file path, `check` reports a file error, `download` stops before contacting the server, and `install_from_file` stops before reading the source file.
2. When you open the Zenz setting, the app shows `ModelStore::consent_request(spec).dialog(lang)`: model name, author, exact size (`73,871,936` bytes), SHA-256, source URL pinned to revision `ef3e66e`, license with link, destination folder, and the full attribution text.
3. Only the dialog's accept button calls `ConsentRequest::accept`, which returns the `Consent` that `ModelStore::download` requires. The consent covers the model and destination folder shown in the dialog. If the folder path differs, the store rejects the request before creating a folder or contacting the server.
4. `download` writes to `zenz-v3.2-small-Q5_K_M.gguf.part`, stops early when the server announces another size or sends more bytes than pinned, and checks size and SHA-256 before renaming the file into place. If verification fails, the transfer fails or you cancel before the rename, TRIMASEL tries to delete its own partial file and leaves the previous model in place.
5. The attribution file `zenz-v3.2-small-gguf.ATTRIBUTION.txt` (English and Japanese) is written next to the model.

If a folder occupies the attribution file path, TRIMASEL stops before contacting the download server, replacing an existing model or renaming a manually placed file. If writing the attribution fails after the model has been renamed into place, the new model remains on disk.

### 3.2 Without network access

`ModelStore::install_from_file` takes a file you copied yourself (for example downloaded on another device from the pinned URL), checks size and SHA-256, and copies it into the model folder. A file already in the model folder is renamed instead of copied. Placing `ggml-model-Q5_K_M.gguf` in the model folder by hand also works; `check` picks it up.

The installed model takes precedence. If it is absent and the source name refers to a directory or cannot be checked, startup reports a file error and leaves Zenz off. A missing source file still means no model is installed.

### 3.3 Files

| File in `%LOCALAPPDATA%\trimasel\models\` | Written by |
|---|---|
| `zenz-v3.2-small-Q5_K_M.gguf` | `download` or `install_from_file` after verification. The name is the one Mozkey's scorer expects. |
| `zenz-v3.2-small-gguf.ATTRIBUTION.txt` | Every successful install and every `check` that finds a verified model. |
| `zenz-v3.2-small-gguf.ATTRIBUTION.txt.tmp` | `ModelStore` writes the attribution here before renaming it. Removing the model also deletes this file if a write was interrupted. |
| `zenz-v3.2-small-Q5_K_M.gguf.part` | `download` and `install_from_file` create this file exclusively. If it exists, a new download or copy stops before overwriting it. After an interruption, run `check` when no transfer is active to remove the leftover file before retrying. |

When restoring the attribution, TRIMASEL removes any leftover attribution temporary file and creates a new one exclusively. This keeps a hard link at the temporary path from redirecting the write to the verified model.

### 3.4 Where the conversion server finds the model

Before building the scorer, run `pwsh scripts/prepare-zenz-scorer.ps1 -ForkSource <fork>\src` once in a clean build checkout of `trimasel/v1.4.0` at `5381ecda`. This checks the source hash and changes model selection in `zenz_scorer/main.cc`. The release scorer reads only `TRIMASEL_MOZC_ZENZ_MODEL`. TRIMASEL removes inherited values, then sets the path after checking the file in `%LOCALAPPDATA%\trimasel\models`. Replacing the program folder preserves that file. The ZIP builder rejects scorers missing the variable name and apps missing the exact packaged notice. These checks detect stale builds. Confirm actual correction with the Windows conversion test.

### 3.5 Wiring in `trimasel.exe`

Connected on 2026-12-09 in `crates/trimasel-app` (design Section 4.1):

- `make_engine` in `src/main.rs` runs on the thread that starts the conversion server. For a Mozkey bundle it calls `AppServices::check_at_startup`, which calls `ModelStore::check(&ZENZ_V3_2_SMALL)`, and sets `config.zenz.enabled` and `config.zenz_model` from the verified model. Other bundles and a missing model leave Zenz off.
- `AppServices` in `src/services.rs` implements the menu's `MenuServices`: the model state, the consent text from `ConsentRequest::dialog`, the download on a worker thread, the file check, the license sections, and erasing saved data. `ConsentRequest::accept` is called in one place, the handler of the consent screen's `ダウンロード` button.
- On restart the app passes the verified path to Mozkey. The menu reports file verification only.
- `ファイルから追加…` calls `ModelStore::check`, which finds a file you copied into the model folder (Section 3.2). `ModelStore::install_from_file` is not reachable from the keyboard, because the overlay has no file picker. You can return to the keyboard during the local check. Only downloads have a Stop button.
- `保存データを消して終了` stops the conversion server before `StoragePaths::remove_user_data` and tries the deletion again for up to 2 s, because Windows releases the files of a stopped process a moment after it ends. How long Windows needs is not verified (a Windows PC was not available). The menu has no action that removes only the model.

Stop the conversion server before `ModelStore::remove` or before replacing a model it has open; Windows cannot delete an open file.

## 4. The four places of the Zenz attribution (design Section 6.2)

| Place | Implementation | State |
|---|---|---|
| 1. Download consent dialog | `ConsentRequest::dialog` (`ConsentDialog::attribution`) | Done: the consent screen of the keyboard's menu (2026-12-09, design Section 3.9) |
| 2. About / License screen while the model is installed | `license_screen(lang, installed)` | Done: `ライセンス` in the keyboard's menu (2026-12-09) |
| 3. File next to the model | `ModelStore` writes `zenz-v3.2-small-gguf.ATTRIBUTION.txt` | Done |
| 4. `NOTICE.md` | Section 6 "Optional components downloaded on request" | Done |

All four use the text in `crates/trimasel-models/src/catalog.rs`. Unit tests check that `NOTICE.md` and `docs/design.md` contain the same text, so a change in one place without the others fails the tests. The license screen embeds `LICENSE` and `NOTICE.md` at compile time, so it always shows the files that ship.

## 5. Tests

The Rust workflow runs the assembly checks on Windows and Linux with stand-in files in a new scratch folder. It passes the extracted test package to the model-free consent check. These checks cannot verify a first launch from a real ZIP. Each run prints the new subfolder it creates under `-WorkDir`. You can remove that subfolder after inspecting the files.

The assembly tests remove pending items only from the copy of `NOTICE.md` used to simulate a release. The consent test uses the original text. If it contains pending items, `-PassThru` returns the folder extracted from the `-not-for-release` ZIP.

The consent test checks the header of the extracted `MANIFEST.txt`. It must contain exactly one `NOT FOR RELEASE` warning if the original `NOTICE.md` has pending items and none otherwise.

The ZIP test checks each extracted file against its source and verifies its path, byte count and SHA-256 digest in `MANIFEST.txt`. The manifest excludes itself. On Windows the test marks the stand-in `trimasel_mozc_launcher.exe` as hidden to check that the manifest still lists it.

```bat
cargo test --workspace
pwsh scripts/test-assemble-beta-package.ps1 -WorkDir <scratch folder>
```

- `trimasel-models` unit tests: SHA-256 vectors; catalog and attribution consistency; dialog contents; `NOTICE.md` contains the required upstream notices and every crate in `Cargo.lock`; the license screen shows the model attribution only while installed.
- `trimasel-models/tests/store.rs`: download with consent, checksum mismatch, oversize and truncated bodies, wrong announced length, cancel, network failure keeping the previous model, the pinned HTTPS URL, damaged files, adoption of a placed file, attribution restore, manual install (copy and rename), and removal. A fake downloader is used; no network.
- `trimasel-app/src/services.rs` tests an interrupted model download through the English and Japanese menus. A simulated server times out after sending 16 of 33 bytes. The test checks for leftover files before another startup check. Retry must show the first consent page again. Declining or reading the pages must leave the request count at one. Accepting again starts the second request. The startup check must then return the complete test file.
- `trimasel-app/tests/upgrade.rs`: runs the same test executable from two successive folders with an isolated user data directory. After removing the first folder, the second process reads the saved font and language choice, edits the font and adds a choice. Both choices and the edited font must survive deletion of the second folder until explicit data removal. This checks folder replacement without running two different app versions.
  - To test an installed model with correction turned off, set `TRIMASEL_TEST_GGUF` to the separately obtained pinned model. Run `cargo test --release -p trimasel-app --test upgrade portable_update_keeps_a_disabled_model -- --ignored`.
  - The test copies the model to the isolated data folder. It checks that the model and attribution survive both the folder replacement and clearing learned word choices. Correction must stay off.
  - The test reads the attribution before the startup check can recreate it. Explicit removal of user data deletes the test copy of the model. The original file stays untouched.
- `trimasel-platform`: URL parsing (HTTPS only), `remove_user_data` (deletes only the `trimasel` folder, keeps a neighbouring `Mozc` folder, refuses unexpected roots).
- `trimasel-mozc`: the model path reaches the Mozkey server environment only.
- Sign in to Windows and close TRIMASEL. Set `TRIMASEL_TEST_MOZKEY_DIR` to the absolute path of the `mozc` folder in a verified package without a model.
  - In a terminal on the same desktop, run `cargo test --release -p trimasel-app mozkey_converts_after_declining_the_model -- --ignored`. This starts Mozkey with a fresh test profile.
  - The test declines the model download and commits 日本語. It then accepts the download, simulates a timeout, declines at the retry prompt and commits 東京.
  - The test downloader must receive just one request, on acceptance. The test records the commits internally. Check first launch without a network connection and delivery to an external field separately.
- To check local repair, use the same Windows desktop and leave `TRIMASEL_TEST_MOZKEY_DIR` pointing to the same model-free package. Set `TRIMASEL_TEST_GGUF` to the pinned model you obtained separately.
  - Run `cargo test --release -p trimasel-app mozkey_starts_with_a_damaged_model_and_uses_the_offline_repair -- --ignored`.
  - The test changes the last byte of a private copy, keeping the file size unchanged. Even with Zenz selected in settings, Mozkey must start with correction off and commit 日本語.
  - The test restores the copy and starts the conversion server again. Zenz must correct `atsui` to 熱い after 淹れたてのお茶が. Neither startup may request a download.
- Before obtaining a model, set `TRIMASEL_TEST_PACKAGE` to the extracted folder containing `trimasel.exe`. Run `cargo test -p trimasel-app packaged_consent_without_model -- --ignored`. Both offline tests compare each extracted file except `MANIFEST.txt` against the paths, sizes and SHA-256 values in that manifest. Check the ZIP checksum separately. The model-free test checks notices and consent text in both languages with a simulated downloader. It expects zero requests and no model folder. First launch on a disconnected Windows PC still needs a separate check.
- For an offline check, set `TRIMASEL_TEST_PACKAGE` to the extracted folder containing `trimasel.exe` and `TRIMASEL_TEST_GGUF` to a separately obtained pinned model. Run `cargo test --release -p trimasel-app packaged_zenz_consent_and_attribution -- --ignored`. It first checks that the extracted folder contains exactly the files and folders in Section 2. It then replays the file through the download worker and checks all four attributions.
  - The same test flips a bit in the last byte of a verified copy of the model. The supplied file stays unchanged.
  - After consent in a fresh test folder, the download worker must reject the copy because its SHA-256 differs. Before the startup check runs again, the test checks that the folder contains no files, including partial downloads.
  - The startup check must leave the model inactive without another request. This test uses no network connection.
- Windows only, never by default: `trimasel-models/tests/network.rs` downloads the real model through WinHTTP and verifies it. Run it with `set TRIMASEL_TEST_ALLOW_NETWORK=1` and `cargo test -p trimasel-models --test network -- --ignored`. Without permission the explicit test fails before downloading. It uses a fresh folder under Cargo’s test directory and refuses to replace existing files.

### 5.1 Checking an update between two portable builds (2026-12-30)

We tested the ZIPs built from [c36bdb3](https://github.com/kein5/trimasel/commit/c36bdb3c7c55e4437c673e3cf2622b44103c9462) and [8e0207e](https://github.com/kein5/trimasel/commit/8e0207e748f7a23b909c9ed8511b9a4eb2ce76bc) on Windows 11 Home Insider Preview 26320.9877. Both were test packages without a model. Only the program, user guide and manifest changed. The other six files were identical.

Each launch used the same private data folder and a new SteamVR session with virtual controllers. The program folder was separate. The test client accepted text only in its own field and never submitted a message.

With the first build, we set the Zenz delay to 800 ms and switched `make` from 「まけ」 to English before committing. We added one phrase to the data folder after closing the application. On restart, the saved delay and phrase remained, and `make` appeared in English without another switch.

After removing the old program folder and unpacking the new ZIP, we checked all 12 entries in the data folder. The directory structure and file contents were unchanged. The delay remained at 800 ms, the phrase was intact and `make` still appeared in English.

In the new build we changed the delay to 900 ms and saved an English preference for `kyouha`.

After another restart, `make` and `kyouha` both appeared in English without switching. The new delay and the saved phrase remained.

We also entered `ame`. In the first build we chose 「天」 after 「雨」. After restarting, selecting the first conversion with Space produced 「天」 in both builds. We checked this reading only. The test cannot establish whether all Mozc learning transfers.

### 5.2 Removing test data

On the last launch, we cancelled the deletion prompt and checked that the settings, phrase and language choices remained. We reopened the prompt and verified that it named the private test folder. After we confirmed deletion, the application exited and the data folder was gone. All nine program files and a test file in the neighbouring Mozc folder were intact.

We compared the Windows keyboard layout entries and Mozc registry values before and after each run. They did not change. The original `%LOCALAPPDATA%\Mozc` folder remained absent, and the metadata under `LocalLow\Mozc` was unchanged. We did not read any existing desktop profile files.

### 5.3 Updating with a model installed and correction off (2026-12-31)

To repeat this check, use a separate data folder for both builds. Copy a verified Zenz v3.2 small Q5_K_M model and its attribution file into the [model folder](#33-files). Set `conversion.zenz` to `false` in the test settings. Leaving it unset enables correction when the model is present and passes verification.

Check that **Correct with Zenz as you type** shows **Off**. If the panel reports that the model is missing, the test has not exercised the saved choice. Save a change to the delay. Restart the old build, check both settings and close TRIMASEL. Record the paths and SHA-256 hashes in the data folder before replacing the program folder. Check them again before opening the new build.


Open the new build and check the correction setting and the saved delay. Change the delay again and check that correction stays off after the restart.

We used test ZIPs built from [c36bdb3](https://github.com/kein5/trimasel/commit/c36bdb3c7c55e4437c673e3cf2622b44103c9462) and [65dc4c3](https://github.com/kein5/trimasel/commit/65dc4c36ece92a1fee602343a9c453ed3879adb7). Both excluded the model. We used virtual controllers in SteamVR build 27305959 on Windows 11 Home Insider Preview 26320.9877. Only the test field received the committed text.

Correction showed **Off** on all 4 launches. We changed the delay from 700 ms to 800 ms in the old build and saw 800 ms on the first launch of the new build. We then set it to 900 ms and saw 900 ms after restarting.

All 15 paths and the SHA-256 hashes of all 11 files matched before the swap and just before the first launch of the new build. We chose English for `make` in the old build and for `kyouha` in the new one. After restarting the new build, both words committed in English without another language switch.

This test did not cover a first launch with the network disconnected or use while wearing a headset.

## 6. Open items and decisions

The ZIP builder compares every embedded copy of `LICENSE` and `NOTICE.md` byte for byte with the corresponding file, including line endings. Rebuild older executables that lack the document markers. The builder checks required attributions even for test packages. Each remaining pending marker blocks release.

1. Crates added by M2–M5 (resolved by M2 on 2026-12-01: every crate of M1 to M5 is listed with its notice; M3 added no third-party crate).
2. Windows x64 link inputs and imports matched the [license ledger](design.md) and NOTICE §3 on 2026-12-18.
3. The MSVC build of `llama-server.exe` embedded zero UI assets and linked no TLS library.
4. The [static runtime build](m1-conversion-core.md) passed Windows conversion tests. Check all five executables on each packaging run.
5. `openvr_api.dll`, if M2 bundles it (resolved by M2 on 2026-12-01: it is loaded from the SteamVR installation and not bundled; the OpenVR SDK notice is in `NOTICE.md` Section 7.1 as a precaution).
6. The English word list of M3 (resolved by M3 on 2026-12-01: the list was written for TRIMASEL under its MIT License and needs no separate notice).

Decisions for the maintainer:

1. **Package format for the first beta.** (a) Portable ZIP only (implemented; no new tool, no administrator rights). (b) Add an installer (WiX or Inno Setup), which needs a 14-day and license check of the tool and a Windows test of install, upgrade, and uninstall. Recommendation: (a) for the first beta.
2. **Model location.** The build step in Section 3.4 keeps the model outside the program folder.

The keyboard menu includes consent, licenses and data removal (Section 3.5). The ZIP includes the [user guide](user-guide.md). Sections 5.1 and 5.2 cover two test builds on Windows. A first launch with the network disabled on a clean Windows installation remains unverified.

---

# 日本語

状態: M6（Issue #11）の最初の作業単位、2026-12-01。英語版を正本とします。

この作業単位では、Issue #11 のうち M2〜M5 に依存しない部分を追加しました。配布物の組み立て、同意と照合を伴う Zenz のダウンロード、ライセンス表記です。同意画面とライセンス画面はキーボードのメニューから開けます（3.5節）。

## 1. この作業単位に含まれるもの

| パス | 役割 |
|---|---|
| `NOTICE.md` | 配布物に含まれるすべての部品と、任意の Zenz モデルについてのサードパーティ表記。ライセンス本文は上流のソースから取得しました。未確認の項目は行頭に大文字で `[PENDING: …]` と書きます。字下げは任意です。箇条書きでは `-` と印の間に空白かタブを1つ以上入れます。 |
| `crates/trimasel-models` | OS に依存しないモデルの扱い: 固定したモデルの一覧（`ZENZ_V3_2_SMALL`）、同意ダイアログの内容と `Consent` トークン、`ModelStore`（確認、ダウンロード、ファイルからの追加、削除）、SHA-256、ライセンス画面の内容。依存先は `trimasel-platform` だけです。 |
| `crates/trimasel-platform/src/download.rs` | `Downloader` の境界（HTTPS の `GET` を1回行い、受け取り側へ順に渡す）と `parse_https_url`。 |
| `crates/trimasel-platform/src/windows/download.rs` | `WinHttpDownloader`: WinHTTP を使い、システムのプロキシ設定と証明書ストア、TLS 1.2/1.3 を利用します。リダイレクトは HTTPS から HTTPS へのものだけ従います。 |
| `StoragePaths::remove_user_data` | アンインストール時にデータの削除を選んだとき、TRIMASEL のデータフォルダーを削除します。削除するのは `trimasel` という名前のフォルダーだけです。 |
| `MozcBackendConfig::zenz_model` | 照合済みのモデルの場所を `TRIMASEL_MOZC_ZENZ_MODEL` として変換サーバーに渡します（3.4節）。 |
| `scripts/assemble-beta-package.ps1` | ポータブル ZIP の配布物を作り、安全でない入力を拒否します（2節）。 |
| `scripts/test-assemble-beta-package.ps1` | 組み立てスクリプトのすべての規則を、代わりのファイルで確かめます。 |

新しいサードパーティ依存は追加していません。WinHTTP の呼び出しには、固定済みの `windows-sys` 0.61.2（機能 `Win32_Networking_WinHttp`）を使います。SHA-256 は `trimasel-models` の中で実装し、FIPS 180-4 の例示値で確かめています。

## 2. Windows 向け配布物

最初のベータはポータブル ZIP にしました。インストーラー作成ツールはまだ採用していません（6節の判断1）。

```text
TRIMASEL-<版>-windows-x64\
  trimasel.exe
  LICENSE              TRIMASEL の MIT ライセンス
  NOTICE.md            サードパーティ表記
  USER-GUIDE.md        日英の利用者ガイド
  MANIFEST.txt         ほかの全ファイルの SHA-256、サイズ、パス
  mozc\
    mozc_server.exe, mozc_zenz_scorer.exe, trimasel_mozc_launcher.exe,
    llama-server.exe
```

Bazel の実行前に3.4節の手順でスコアラーを準備します。`scripts/assemble-mozc-bundle.ps1`（`-ModelForTests` なし）のあとに作ります。

```bat
pwsh scripts/assemble-beta-package.ps1 -TrimaselExe target\release\trimasel.exe ^
  -ConversionBundle <バンドルのフォルダー> -Version 0.1.0-beta.1 -Out <出力先>
```

スクリプトはフォルダー、`<名前>.zip`、`<名前>.zip.sha256` を書き出します。次の場合は作りません。

- 変換バンドルにモデル（`*.gguf` または `models` フォルダー。D2）、Qt ライブラリ（LGPL-3.0。V1）が含まれる場合、実行ファイルが欠けている場合、ランタイム DLL がある場合、それ以外のファイルがある場合。
- 実行ファイルに x64 PE32+ ヘッダーまたは実行可能フラグがない場合。DLL フラグがある場合や、遅延読み込みを含めて VC ランタイム DLL をインポートする場合も拒否します。
- `NOTICE.md` に確認待ちの印が残っている場合。`-AllowPendingNotices` を付けると、代わりに `…-not-for-release` という名前の試験用配布物を作り、`MANIFEST.txt` にもその旨を書きます。
- 出力先がすでにある場合。

未確認の印は大文字で `[PENDING:` と書きます。Rust と配布スクリプトは言語設定にかかわらず大文字と小文字の組み合わせ128通りをすべて検出します。

`I` の位置にトルコ語の `İ` や `ı` がある場合も対象です。たとえば、`[pendıng:` で始まる行が1つでもあれば公開用の配布物は作れません。文中で印に言及しただけの行は数えません。

インストール、更新、アンインストールの動きは、この構成から決まります。

- **インストール**: 書き込みできる任意の場所にフォルダーを展開します。管理者権限は要りません。
- **更新**: フォルダーを新しい版に置き換えます。設定、変換の学習、ユーザー辞書、ダウンロードしたモデルは配布物の外の `%LOCALAPPDATA%\trimasel\`（`StoragePaths`）にあるため、そのまま残ります。
- **アンインストール**: フォルダーを削除します。データは、削除も選んだ場合を除いて残ります。`StoragePaths::remove_user_data` が削除するのは `%LOCALAPPDATA%\trimasel\` だけです。TRIMASEL は `%LOCALAPPDATA%\Mozc`、`LocalLow\Mozc`、Windows の IME 設定に書き込みません（M1 の `desktop_ime_profiles_and_pipes_are_untouched`）。

## 3. Zenz モデル: 同意、ダウンロード、照合

### 3.1 流れ

1. Mozkey のスコアラーがある場合、起動時にアプリは `StoragePaths::models` に対して `ModelStore::check(&ZENZ_V3_2_SMALL)` を呼びます。読むのはローカルのファイルだけです。`Missing` または `Invalid` のときは Zenz を無効のままにし、日本語入力は Zenz なしで動きます。`check` は、残っていた `.part` ファイルの削除、入手元の名前（`ggml-model-Q5_K_M.gguf`）で置かれたファイルの名前の変更、欠けた帰属表示ファイルの書き直しも行います。保存先にモデルファイルと同名のフォルダーがあると、`check` はファイルエラーを返し、`download` はサーバーに接続する前に、`install_from_file` は元ファイルを読み込む前に処理を中止します。
2. Zenz の設定を開くと、アプリは `ModelStore::consent_request(spec).dialog(lang)` を表示します。モデル名、作者、正確なサイズ（`73,871,936`バイト）、SHA-256、リビジョン `ef3e66e` に固定した入手元 URL、ライセンスとそのリンク、保存先、帰属表示の全文です。
3. `ModelStore::download` に必要な `Consent` を返す `ConsentRequest::accept` は、ダイアログの承諾ボタンだけが呼びます。同意の対象は画面に表示したモデルと保存先です。保存先のパスが異なる場合は、フォルダーを作成したりサーバーに接続したりする前に処理を中止します。
4. `download` は `zenz-v3.2-small-Q5_K_M.gguf.part` に書き込みます。サーバーが別のサイズを告げたときや、固定したサイズより多く送ってきたときは途中で止めます。サイズと SHA-256 を確かめてから正式な名前に変えます。名前を変える前に照合や転送に失敗した場合や取り消した場合、TRIMASEL はその転送で作った一時ファイルの削除を試み、それまで導入していたモデルはそのまま残します。
5. モデルの隣に帰属表示ファイル `zenz-v3.2-small-gguf.ATTRIBUTION.txt`（英語と日本語）を書きます。

帰属表示ファイルと同じ場所に同名のフォルダーがある場合、TRIMASEL はダウンロード先への接続、既存モデルの置き換え、手動で置いたファイルの名前変更を行う前に処理を中止します。モデルの配置後に帰属表示の書き込みが失敗した場合は、新しいモデルがディスクに残ります。

### 3.2 ネットワークにつながらない場合

`ModelStore::install_from_file` は、利用者が自分で用意したファイル（たとえば別の端末で固定 URL からダウンロードしたもの）を受け取り、サイズと SHA-256 を確かめてからモデルフォルダーにコピーします。すでにモデルフォルダーにあるファイルは、コピーせずに名前を変えます。`ggml-model-Q5_K_M.gguf` を手でモデルフォルダーに置いた場合も、`check` が取り込みます。

導入済みのモデルを優先します。導入済みモデルがなく、取り込み元の名前がフォルダーを指す場合や取り込み元を確認できない場合は、起動時にファイルエラーを報告し、Zenz を無効のままにします。取り込み元も存在しない場合は、従来どおり未導入として扱います。

### 3.3 ファイル

| `%LOCALAPPDATA%\trimasel\models\` 内のファイル | 書き込むもの |
|---|---|
| `zenz-v3.2-small-Q5_K_M.gguf` | 照合のあとに `download` または `install_from_file` が書きます。Mozkey のスコアラーが探す名前です。 |
| `zenz-v3.2-small-gguf.ATTRIBUTION.txt` | 導入に成功したとき、および照合済みのモデルを見つけた `check` が書きます。 |
| `zenz-v3.2-small-gguf.ATTRIBUTION.txt.tmp` | `ModelStore` は出典表記をこのファイルに書いてから名前を変更します。書き込みの中断で残った場合は、モデルの削除時にこのファイルも削除します。 |
| `zenz-v3.2-small-Q5_K_M.gguf.part` | `download` と `install_from_file` はこの一時ファイルを排他的に作成します。既にある場合、新しいダウンロードやコピーは上書きせずに停止します。中断後は転送が行われていないことを確認し、`check` で残ったファイルを削除してから再試行します。 |

帰属表示を復元するときは、前回残った帰属表示用の一時ファイルを削除し、同じ名前で新しいファイルを排他的に作成します。これにより、一時ファイルが検証済みモデルへのハードリンクでも、モデル本体に帰属表示を書き込まずに済みます。

### 3.4 変換サーバーがモデルを見つける場所

スコアラーのビルド前に、`trimasel/v1.4.0` の `5381ecda` を取り出した未変更のビルド用作業ツリーで `pwsh scripts/prepare-zenz-scorer.ps1 -ForkSource <fork>\src` を1回実行します。ソースのハッシュを照合し、`zenz_scorer/main.cc` のモデル選択を変更します。リリース版は `TRIMASEL_MOZC_ZENZ_MODEL` だけを読みます。TRIMASEL は引き継いだ値を消し、`%LOCALAPPDATA%\trimasel\models` で照合したファイルの場所を設定します。プログラムのフォルダーを置き換えてもモデルは残ります。古いビルドの混入を防ぐため、変数名を含まないスコアラーと、同梱する表記の全文を含まないアプリは ZIP 作成時に拒否します。実際の文脈補正は Windows の変換試験で確認します。

### 3.5 `trimasel.exe` での組み込み方

2026-12-09 に `crates/trimasel-app` でつなぎました（設計書 4.1節）。

- `src/main.rs` の `make_engine` は、変換サーバーを起動するスレッドで動きます。Mozkey のバンドルでは `AppServices::check_at_startup` を呼び、その中で `ModelStore::check(&ZENZ_V3_2_SMALL)` を実行して、照合済みのモデルから `config.zenz.enabled` と `config.zenz_model` を設定します。ほかのバンドルのときと、モデルがないときは、Zenz を無効のままにします。
- `src/services.rs` の `AppServices` は、メニューが使う `MenuServices` を実装します。モデルの状態、`ConsentRequest::dialog` から作る同意文、別スレッドでのダウンロード、ファイルの確認、ライセンスの項目、保存データの削除です。`ConsentRequest::accept` を呼ぶのは、同意画面の `ダウンロード` ボタンの処理の1か所だけです。
- 再起動時に照合したファイルの場所を Mozkey に渡します。メニューはファイルの照合結果だけを示します。
- `ファイルから追加…` は `ModelStore::check` を呼び、利用者がモデルフォルダーにコピーしたファイルを見つけます（3.2節）。オーバーレイにはファイルを選ぶ画面がないため、キーボードから `ModelStore::install_from_file` を呼ぶ経路はありません。ファイルの確認中もキーボードに戻れます。「中止する」ボタンはダウンロード中だけ表示されます。
- `保存データを消して終了` は、`StoragePaths::remove_user_data` の前に変換サーバーを止め、削除を最大2秒間やり直します。Windows は、止めたプロセスのファイルを終了の少し後に解放するためです。Windows で実際にかかる時間は未検証です（Windows の PC を使えなかったため）。メニューには、モデルだけを削除する操作はありません。

`ModelStore::remove` を呼ぶ前や、変換サーバーが開いているモデルを置き換える前には、変換サーバーを止めてください。Windows は開いているファイルを削除できません。

## 4. Zenz の帰属表示の4か所（設計書6.2節）

| 場所 | 実装 | 状態 |
|---|---|---|
| 1. ダウンロード同意画面 | `ConsentRequest::dialog`（`ConsentDialog::attribution`） | 完成: キーボードのメニューの同意画面（2026-12-09、設計書 3.9節） |
| 2. モデル導入中の「このアプリについて／ライセンス」画面 | `license_screen(lang, installed)` | 完成: キーボードのメニューの `ライセンス`（2026-12-09） |
| 3. モデルの隣のファイル | `ModelStore` が `zenz-v3.2-small-gguf.ATTRIBUTION.txt` を書く | 完成 |
| 4. `NOTICE.md` | 6節「Optional components downloaded on request」 | 完成 |

4か所とも `crates/trimasel-models/src/catalog.rs` の文面を使います。`NOTICE.md` と `docs/design.md` が同じ文面を含むことを単体試験で確かめているため、1か所だけ変えると試験が失敗します。ライセンス画面は `LICENSE` と `NOTICE.md` をコンパイル時に取り込むため、配布物に入るファイルと常に同じ内容を表示します。

## 5. 試験

Rust の CI は Windows と Linux で毎回新しい作業フォルダーに模擬ファイルを用意し、配布物の組み立てを検査します。展開した模擬配布物でモデル入手前の同意文も検査します。実際の ZIP からの初回起動は別に確認します。実行するたびに `-WorkDir` の下に新しいフォルダーを作り、その場所を表示します。ファイルを確認したら、そのフォルダーを削除できます。

公開用の構成を試すときだけ、`NOTICE.md` のコピーから未確認の項目を除きます。同意画面の試験に使うのは元の本文です。

未確認の項目がある場合、`-PassThru` は `-not-for-release` の付いた ZIP を展開したフォルダーを返します。

同意画面の試験では展開した `MANIFEST.txt` の冒頭に `NOT FOR RELEASE` の警告があるかを調べます。元の `NOTICE.md` に未確認の項目があるときだけこの警告が1行必要です。

ZIP の試験では展開した各ファイルを元のファイルと照合します。`MANIFEST.txt` 自体を除き、一覧にあるパスとバイト数、SHA-256 も確認します。

Windows では試験用の `trimasel_mozc_launcher.exe` を隠しファイルにしても一覧に載ることを確かめます。

```bat
cargo test --workspace
pwsh scripts/test-assemble-beta-package.ps1 -WorkDir <作業フォルダー>
```

- `trimasel-models` の単体試験: SHA-256 の例示値、モデル一覧と帰属表示の整合、ダイアログの内容、`NOTICE.md` が必要な上流の表記と `Cargo.lock` の全クレートを含むこと、ライセンス画面がモデル導入中だけ帰属表示を出すこと。
- `trimasel-models/tests/store.rs`: 同意付きのダウンロード、チェックサムの不一致、長すぎる本文と途中で切れた本文、告げられたサイズの違い、取り消し、通信失敗時に前のモデルが残ること、固定した HTTPS の URL、壊れたファイル、置かれたファイルの取り込み、帰属表示の書き直し、手動導入（コピーと名前の変更）、削除。偽のダウンローダーを使い、ネットワークは使いません。
- `trimasel-app/src/services.rs` では英語と日本語のメニューからモデルの取得を試します。模擬サーバーは33バイトのうち16バイトを送った後にタイムアウトします。
  - 起動時の検査をやり直す前に、保存先に一時ファイルが残っていないかを調べます。
  - 再試行を選ぶと同意画面の最初のページに戻ります。取得を辞退したり説明を最後まで読み直したりしても、要求は1回のままです。
  - 再び同意すると2回目の取得が始まります。起動時の検査で試験用のファイルを読み出し、内容がすべて一致することを確かめます。
- `trimasel-app/tests/upgrade.rs` は、利用者データの保存先を試験用に分け、同じ試験用実行ファイルを2つのフォルダーから順に起動します。最初のフォルダーを削除した後、次のプロセスでフォント設定と単語の言語指定を読み込みます。フォントを変更し、別の単語の言語を指定します。2つ目のフォルダーを削除しても、明示的にデータを削除するまで変更後のフォント設定と両方の単語の指定が残ることを確認します。異なる版のアプリを使った更新は対象外です。
  - モデルを残したまま補正をオフにした設定も試せます。別途入手した指定のモデルのパスを `TRIMASEL_TEST_GGUF` に設定し、`cargo test --release -p trimasel-app --test upgrade portable_update_keeps_a_disabled_model -- --ignored` を実行します。
  - 試験用の保存先にモデルをコピーします。プログラムのフォルダーを入れ替えた後と学習履歴を消した後に、モデルと帰属表示が残り、補正がオフのままであることを確認します。
  - 起動時の検査で帰属表示を作り直せるので、その前に内容を照合します。利用者データを明示的に削除すると、試験用のモデルも消えます。元のファイルには書き込みません。
- `trimasel-platform`: URL の解析（HTTPS のみ）、`remove_user_data`（`trimasel` フォルダーだけを削除し、隣の `Mozc` フォルダーを残し、想定外の場所を拒否する）。
- `trimasel-mozc`: モデルの場所が Mozkey のサーバーの環境にだけ渡ること。
- Windows にサインインし、TRIMASEL を終了します。同梱の `mozc` フォルダーの絶対パスを `TRIMASEL_TEST_MOZKEY_DIR` に指定します。モデルを含まない検証済みの配布物を使います。
  - 同じデスクトップの端末で `cargo test --release -p trimasel-app mozkey_converts_after_declining_the_model -- --ignored` を実行します。試験専用の保存先で Mozkey を起動します。
  - モデルの取得を断った後に「日本語」を確定します。取得に同意すると試験用の処理がタイムアウトを返します。再試行の画面で取得を断った後に「東京」を確定します。
  - 試験用のダウンローダーに届く要求は同意したときの1回だけです。確定した文字は試験内で記録します。回線を切った状態での初回起動や外部の入力欄への送信は別に確認します。
- 同じ Windows のデスクトップでモデルの復旧を試します。`TRIMASEL_TEST_MOZKEY_DIR` はモデルを含まない配布物の `mozc` フォルダーのままにします。`TRIMASEL_TEST_GGUF` には別に入手した指定のモデルのパスを設定します。
  - `cargo test --release -p trimasel-app mozkey_starts_with_a_damaged_model_and_uses_the_offline_repair -- --ignored` を実行します。
  - 試験用コピーの末尾の1バイトを変更し、ファイルの大きさは保ちます。設定で Zenz を選んでいても、Mozkey は補正を無効にして起動します。「日本語」を確定できることを確かめます。
  - コピーを元に戻して変換サーバーを起動し直します。「淹れたてのお茶が」に続けて `atsui` と入力すると、Zenz が「熱い」に補正します。どちらの起動でもモデルの取得要求が0件であることを確かめます。
- モデルの入手前に、展開した `trimasel.exe` のあるフォルダーを `TRIMASEL_TEST_PACKAGE` に指定します。`cargo test -p trimasel-app packaged_consent_without_model -- --ignored` で権利表記と日英の同意文を確認します。どちらのオフライン試験でも、展開した各ファイル（`MANIFEST.txt` 自身を除く）のパスとサイズ、SHA-256 を同ファイルの一覧と照合します。ZIP 自体のチェックサムは別に確認します。模擬ダウンローダーへの要求が0件で、モデルフォルダーがないことも確かめます。回線を切った Windows での初回起動は別に確認します。
- オフライン試験では、展開した `trimasel.exe` のあるフォルダーを `TRIMASEL_TEST_PACKAGE`、別途入手した固定版モデルのファイルを `TRIMASEL_TEST_GGUF` に指定します。`cargo test --release -p trimasel-app packaged_zenz_consent_and_attribution -- --ignored` で、展開先のファイルとフォルダーが2節の一覧と一致するか確認します。次にダウンロード処理にファイルを渡して帰属表示4か所を確認します。
  - 同じ試験で、照合済みのモデルを複製し、末尾の1ビットだけを反転します。元のファイルは変更しません。
  - 別の保存先で取得に同意した後、SHA-256の不一致でそのコピーが拒否されることを確かめます。起動時の再確認の前に、一時ファイルを含めて保存先が空かどうかも調べます。
  - 起動時の再確認ではモデルを使わず、再取得もしません。外部には接続しません。
- Windows だけで、既定では実行しない試験: `trimasel-models/tests/network.rs` は WinHTTP で本物のモデルをダウンロードして照合します。`set TRIMASEL_TEST_ALLOW_NETWORK=1` のうえで `cargo test -p trimasel-models --test network -- --ignored` を実行します。明示実行時に許可がなければ取得前に失敗します。Cargo の試験用フォルダーの下に新しい保存先を作り、既存のフォルダーは上書きしません。

### 5.1 ポータブル版の更新試験（2026-12-30）

Windows 11 Home Insider Preview 26320.9877でポータブル版の更新を試しました。最初に使ったのは[c36bdb3](https://github.com/kein5/trimasel/commit/c36bdb3c7c55e4437c673e3cf2622b44103c9462)から作成したZIPです。

更新先には[8e0207e](https://github.com/kein5/trimasel/commit/8e0207e748f7a23b909c9ed8511b9a4eb2ce76bc)から作成したZIPを使いました。

どちらもモデルを含まない試験用のZIPです。違いはアプリ本体、利用ガイド、同梱ファイルの一覧の3点です。残りの6ファイルは一致しました。

保存データはプログラムから分け、更新前後で同じ試験用フォルダーを使いました。

アプリを開くたびにSteamVRを起動し、仮想コントローラーで操作しました。確定した文字は試験用の入力欄だけで受け取り、メッセージは送信していません。

旧版ではZenzの待ち時間を800ミリ秒に設定し、`make` を「まけ」から英字に切り替えて確定しました。定型文を1件加えたのはアプリの終了後です。再起動すると設定と定型文が残り、切り替えを押さずに `make` が入りました。

旧版のプログラムを削除して新版を展開する前後で、保存先にある12項目の構成とファイルの内容が一致しました。設定は800ミリ秒のままで、定型文もそのままです。新版でも `make` が英字になりました。

新版では待ち時間を900ミリ秒に変更し、`kyouha` も英字で確定しました。

新版を開き直すと `make` と `kyouha` はどちらも切り替えなしで英字になり、変更後の設定と定型文もそのままです。

旧版で初めて `ame` を入力したときは「雨」から「天」に移って確定しました。再起動後は新旧どちらでも、Spaceを1回押すと「天」が出ました。この読みだけでMozcの学習全体が引き継がれるかは判定できません。

### 5.2 試験用の保存データの消去

最後の起動では消去をいったん取り消し、設定と定型文、日英の選択が残っていることを確かめました。もう一度確認画面を開き、表示された保存先が試験専用のフォルダーと一致することを確認しました。

消去を選ぶとアプリが終了し、保存先のフォルダーが消えました。本体の9ファイルと隣のMozcフォルダーに置いた試験用のファイルはそのままです。

各試験の前後でWindowsのキーボード配列とMozcのレジストリ値に変化はありません。試験前になかった `%LOCALAPPDATA%\Mozc` は作られず、`LocalLow\Mozc` のファイル情報も同じでした。既存のプロファイルの中身は読み取っていません。

### 5.3 モデルを残して補正をオフにしたときの更新試験（2026-12-31）

新旧のプログラムで共用するのは、試験用の保存先です。検証済みの Zenz v3.2 small Q5_K_M と帰属表示のファイルを[モデルの保存先](#33-ファイル)にコピーします。

試験用の設定で `conversion.zenz` を `false` にします。指定を省くと、モデルの検証に成功したときに補正がオンになります。

変換の設定を開き、「入力中にZenzで補正する」が「オフ」と表示されることを確認します。「モデル未導入」と表示された場合は、保存した設定が反映されたかを判定できません。

待ち時間を変更して保存します。旧版を再起動し、補正の表示と待ち時間を確認して終了します。


プログラムを入れ替える前に、保存先の構成と各ファイルの SHA-256 を記録します。新版を開く直前に再度照合します。

新版を開き、補正の表示と保存した待ち時間を確認します。待ち時間をもう一度変更し、再起動後も補正がオフのままかを調べます。

旧版の試験用 ZIP は [c36bdb3](https://github.com/kein5/trimasel/commit/c36bdb3c7c55e4437c673e3cf2622b44103c9462) から作成しました。

新版には [65dc4c3](https://github.com/kein5/trimasel/commit/65dc4c36ece92a1fee602343a9c453ed3879adb7) から作成した ZIP を使いました。どちらもモデルは同梱していません。

Windows 11 Home Insider Preview 26320.9877 で SteamVR ビルド 27305959 を起動し、仮想コントローラーで操作しました。確定した文字は試験用の入力欄だけで受け取りました。

4 回の起動で、補正の表示はすべて「オフ」でした。旧版で待ち時間を 700 ミリ秒から 800 ミリ秒に変えると、新版の初回起動でも 800 ミリ秒と表示されました。新版で 900 ミリ秒に変えた後も、再起動すると 900 ミリ秒と表示されました。

プログラムの入れ替え前と新版を初めて開く直前で、保存先の 15 項目のパスと、ファイル 11 件の SHA-256 が一致しました。

旧版で `make`、新版で `kyouha` の入力に英字を選びました。新版を再起動すると、どちらも切り替え操作なしで英字のまま確定できました。

回線を切った状態での初回起動と、ヘッドセットを装着した操作は試していません。

## 6. 残件と判断事項

ZIP 作成時に、アプリに埋め込まれた `LICENSE` と `NOTICE.md` のすべてのコピーを、改行も含めて同梱ファイルとバイト単位で照合します。文書の開始と終了を示す印がない古い実行ファイルはビルドし直してください。試験用でも必須の帰属表示を確認します。確認待ちの印が1つでも残ると公開できません。

1. M2〜M5 で追加されるクレート（2026-12-01 に M2 で解消。M1〜M5 のクレートはすべて表記とともに載せ済みで、M3 はサードパーティのクレートを追加していない）。
2. 2026-12-18 に Windows x64 のリンク入力とインポートを[台帳](design.md)と NOTICE 3節に照合しました。
3. MSVC 版の `llama-server.exe` は UI 資産0件で、TLS ライブラリをリンクしていません。
4. [静的リンク構成](m1-conversion-core.md)で Windows の変換試験に合格しました。配布物の作成ごとに実行ファイル5本を確認します。
5. M2 が同梱する場合の `openvr_api.dll`（2026-12-01 に M2 で解消。SteamVR のインストール先から読み込み、同梱しない。念のため OpenVR SDK の表記を `NOTICE.md` 7.1節に載せている）。
6. M3 の英単語リスト（2026-12-01 に M3 で解消。TRIMASEL のために作成した MIT ライセンスのリストで、個別の表記は不要）。

保守担当者の判断が必要な事項:

1. **最初のベータの配布形式**: (a) ポータブル ZIP のみ（実装済み。新しいツールも管理者権限も不要）。(b) インストーラー（WiX または Inno Setup）を加える。ツールの14日ルールとライセンスの確認、Windows でのインストール・更新・アンインストールの試験が必要です。推奨は最初のベータでは (a) です。
2. **モデルの場所**。3.4節のビルド手順で、モデルをプログラムのフォルダー外に保ちます。

同意、ライセンス、保存データの削除はキーボードのメニューにあります（3.5節）。ZIP には[利用者ガイド](user-guide.md#日本語)を同梱します。Windowsで試験用の2つのビルドを使った結果は5.1節と5.2節に記載します。新しいWindows環境で回線を切ってから初めて起動する試験は未検証です。
