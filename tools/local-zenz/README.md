# Local Zenz comparison

[日本語](#日本語)

This validation target uses the existing [llama.cpp v0.7.0](https://github.com/ggml-org/llama.cpp/tree/620d2225cc436ab0b001e3200e590e3b286ef9ab) without patches. Build in an x64 MSVC PowerShell session with Ninja. Set `$llama` to a clean checkout, `$build` to a fresh build directory and the three environment variables below to absolute paths.

- `TRIMASEL_TEST_UPSTREAM_MOZC_DIR` holds the isolated upstream server and launcher.
- `TRIMASEL_TEST_MOZKEY_DIR` holds the v1.4.0 reference bundle.
- `TRIMASEL_TEST_GGUF` points to the separately consented Zenz v3.2 small Q5_K_M file. The test checks it against the model catalog. It downloads nothing.

```powershell
cmake -C scripts/llama-release.cmake -S tools/local-zenz -B $build -G Ninja "-DLLAMA_SOURCE=$llama"
if ($LASTEXITCODE) { throw 'CMake failed' }
cmake --build $build --target trimasel_zenz
if ($LASTEXITCODE) { throw 'Build failed' }
Copy-Item "$build/trimasel_zenz.exe" $env:TRIMASEL_TEST_UPSTREAM_MOZC_DIR -ErrorAction Stop
cargo test -p trimasel-mozc --test conversion upstream_candidate_quality_against_mozkey -- --ignored --nocapture
```

Each run uses a fresh profile with learning off. The [18 cases](../../crates/trimasel-mozc/tests/data/homophones.tsv) specify romaji, reading, left context and expected commit. The test records the commit, up to five visible candidates and segment data. Without Zenz both engines use explicit conversion. With Zenz both engines receive the same context and romaji, wait for live correction and commit with Enter. Neither receives an extra conversion key from the test. Both must commit 熱い for tea and 暑い for weather with Zenz. Any previously correct commit that changes fails the test.

The scorer reads one UTF-8 prompt on stdin and exits after one completion. The tokenizer override applies only in memory. No port is opened. Only the focused segment may change. All other segments must match, and Mozc must already have supplied the replacement ID. Test live editing, history, process cleanup, offline operation and VR responsiveness separately before changing the default. Do not distribute the validation binary.

# 日本語

検証には既存の[llama.cpp v0.7.0](https://github.com/ggml-org/llama.cpp/tree/620d2225cc436ab0b001e3200e590e3b286ef9ab)を無改変で使います。Ninjaが使えるx64 MSVC環境のPowerShellで上記のコマンドを実行します。`$llama`には未変更のソース、`$build`には新しいビルド先を指定します。次の環境変数には絶対パスを設定します。

- `TRIMASEL_TEST_UPSTREAM_MOZC_DIR`は分離した上流版サーバーとランチャーのフォルダーです。
- `TRIMASEL_TEST_MOZKEY_DIR`は比較用のv1.4.0のフォルダーです。
- `TRIMASEL_TEST_GGUF`は同意して別途取得したZenz v3.2 small Q5_K_Mのファイルです。テストはモデル台帳と照合します。ダウンロードは行いません。

各試験は新しいプロファイルで学習を無効にして実行します。[18例](../../crates/trimasel-mozc/tests/data/homophones.tsv)にはローマ字、読み、直前の文、期待する確定結果を記載しました。確定結果と表示候補の先頭5件まで、文節情報を記録します。Zenz無効時は両方とも明示的に変換します。有効時は両方に同じ文脈とローマ字を渡し、入力中の補正を待ってEnterで確定します。テストからはどちらにも変換キーを送りません。お茶は「熱い」、気温は「暑い」と両方で確定できることが有効時の条件です。現行版で正解した例が不正解になるとテストは失敗します。

補正プログラムは標準入力からUTF-8で1件を受け取り、結果を返して終了します。トークナイザーの設定はメモリ内だけで変更します。通信ポートは開きません。変更できるのは選択中の文節だけです。他の文節がすべて一致し、置き換える語のIDをMozcが提示済みの場合に限ります。既定の切り替え前に入力中の編集と学習履歴、プロセスの終了、オフライン動作、VRでの応答性を別途検証します。検証用のバイナリは配布しません。
