# Vendored Mozc protocol definitions

These `.proto` files are copied unchanged from TRIMASEL's Mozkey fork (`kein5/mozkey`, branch `trimasel/v1.4.0`), which is Mozkey `v1.4.0` (`1e1e7e4`, released 2026-12-13) plus TRIMASEL changes at `5381ecda`.

| File | Source path in the fork |
|---|---|
| `protocol/candidate_window.proto` | `src/protocol/candidate_window.proto` |
| `protocol/commands.proto` | `src/protocol/commands.proto` |
| `protocol/config.proto` | `src/protocol/config.proto` (includes patch `0003`: default Zenz scorer pipe `\\.\pipe\trimasel_mozc_zenz_scorer`) |
| `protocol/engine_builder.proto` | `src/protocol/engine_builder.proto` |
| `protocol/user_dictionary_storage.proto` | `src/protocol/user_dictionary_storage.proto` |
| `ipc/ipc.proto` | `src/ipc/ipc.proto` |

License: BSD-3-Clause (`Copyright 2010-2018, Google Inc.`), see [LICENSE](LICENSE). The same file includes the BSD-3-Clause notice for Mozkey contributors.

The Rust code in `../src/proto/` is generated from these files by `tools/protogen` (prost-build `0.14.6`, protoc `34.1`). Do not edit it by hand; regenerate it after updating these files.

TRIMASEL writes Mozkey settings even when Zenz is disabled. It explicitly disables English input exceptions (1060), preset updates (1062) and external dictionaries (1065) on the Mozkey backend.

# 日本語

表の6ファイルは Mozkey v1.4.0（`1e1e7e4`、2026-12-13 公開）を基にした `kein5/mozkey` の `trimasel/v1.4.0`（`5381ecda`）からそのまま取り込みました。`config.proto` は変更 `0003` でスコアラーの既定パイプ名を TRIMASEL 専用にしています。

[LICENSE](LICENSE) に Google と Mozkey 貢献者の BSD-3-Clause 条項を収録しています。定義を更新したら `tools/protogen`（prost-build 0.14.6、protoc 34.1）で `../src/proto/` を再生成します。生成物は手で編集しません。

Mozkey では Zenz が無効でも設定を書き込みます。英語入力の例外（1060）、プリセットの自動更新（1062）、外部辞書（1065）は明示的に無効にします。
