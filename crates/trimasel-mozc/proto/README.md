# Vendored Mozc protocol definitions

These `.proto` files are copied unchanged from TRIMASEL's Mozkey fork (`kein5/mozkey`, branch `trimasel/v1.1.0`), which is Mozkey `v1.1.0` (`7f8af6b`, released 2026-11-11) plus TRIMASEL patches `0001`–`0004`.

| File | Source path in the fork |
|---|---|
| `protocol/candidate_window.proto` | `src/protocol/candidate_window.proto` |
| `protocol/commands.proto` | `src/protocol/commands.proto` |
| `protocol/config.proto` | `src/protocol/config.proto` (includes patch `0003`: default Zenz scorer pipe `\\.\pipe\trimasel_mozc_zenz_scorer`) |
| `protocol/engine_builder.proto` | `src/protocol/engine_builder.proto` |
| `protocol/user_dictionary_storage.proto` | `src/protocol/user_dictionary_storage.proto` |
| `ipc/ipc.proto` | `src/ipc/ipc.proto` |

License: BSD-3-Clause (`Copyright 2010-2018, Google Inc.`), see [LICENSE](LICENSE). Mozkey's additions are read as BSD-3-Clause under the same `LICENSE` (design Section 6.3).

The Rust code in `../src/proto/` is generated from these files by `tools/protogen` (prost-build `0.14.6`, protoc `34.1`). Do not edit it by hand; regenerate it after updating these files.

Upstream `google/mozc` uses the same field numbers for every message TRIMASEL sends. Mozkey-only fields (numbers 1001 and above, and `SessionCommand` types 28 and later) are sent only when Zenz is enabled on a Mozkey backend.
