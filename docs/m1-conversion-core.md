# M1 conversion core: build, test, and pinned components

Status: first M1 work package (Issue #6), 2026-12-01. Authoritative language: English; the Japanese edition follows ([日本語](#日本語)).

## 1. What this package contains

| Path | Role |
|---|---|
| `crates/trimasel-conversion` | OS-independent `ConversionEngine` trait (design Section 4.4), engine-neutral types, the optional `ZenzExtension`, `AsciiFallbackEngine`, and `ResilientEngine` (bounded restart with backoff, direct ASCII input while conversion is unavailable). No dependencies. |
| `crates/trimasel-platform` | Platform boundaries (Section 4.7): `IpcTransport`, `ProcessSupervisor`, `StoragePaths`. Windows adapters: `NamedPipeTransport`, `JobObjectSupervisor`, `ensure_low_integrity_dir`, `SingleInstanceLock`. Unix: `UnixSocketTransport` and XDG paths (compiled, not tested against a Linux Mozc server). |
| `crates/trimasel-mozc` | `MozcIpcBackend`: `commands.proto` over the platform transport, with `mozc_server.exe` as a supervised child (D9, D14). Prost code generated from the vendored `.proto` files in `crates/trimasel-mozc/proto/`. |
| `tools/protogen` | Regenerates the prost code (separate Cargo workspace; not part of the app). |
| `scripts/assemble-mozc-bundle.ps1` | Builds a conversion bundle from binaries built from source and refuses binaries committed in the fork. |
| `scripts/check-dependency-ages.ps1` | Lists every crate in a `Cargo.lock` with its publish date and license and flags versions younger than 14 days. |

None of these crates depends on SteamVR, OpenVR, or any UI library.

## 2. How the conversion server is started

1. `MozcIpcBackend::start` gives the profile folder (default `%LOCALAPPDATA%\trimasel\profile\mozc`) a Low mandatory integrity label. `mozc_server.exe` runs at Low integrity and can write only to such a folder (V2 test T8).
2. `JobObjectSupervisor` creates a Job Object with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` and without any breakaway flag, starts `trimasel_mozc_launcher.exe` suspended, puts it into the job, and resumes it.
3. The launcher (built in the fork from Mozc's `base/win32/win_sandbox`, V2 decision 2) starts `mozc_server.exe` exactly as Mozc's own client does, prints `server_pid=<pid>`, and exits. Mozc's sandbox job nests inside TRIMASEL's job, so the server, `mozc_zenz_scorer.exe`, and `llama-server.exe` all stay in it.
4. The backend reads `session.ipc` from the profile, checks the IPC protocol version (3) and the server PID, and sends every request only after `GetNamedPipeServerProcessId` confirms the supervised PID.
5. The backend reads the server config, sets the TRIMASEL-owned fields, and writes it back: MS-IME keymap, history learning, and on Mozkey live conversion, Zenz, and all four Zenz feedback-learning switches. Mozkey turns these on when they are unset, so TRIMASEL always sets them. TRIMASEL disables English spelling exceptions, automatic preset updates and external dictionaries. It resets the scorer pipe to the private default. When live conversion or Zenz is requested, it disables punctuation-triggered conversion because Mozkey would otherwise give that setting priority. Zenz feedback learning stays off by default (Issue #5 decision ★4).

Environment of the server: variables starting with `LLAMA_`, `MOZC_ZENZ_`, or `TRIMASEL_MOZC_` are removed, then `TRIMASEL_MOZC_PROFILE_DIR` and `MOZC_ZENZ_THREADS=2` (V3 decision 2) are set. The server runs at normal priority by default; `MozcBackendConfig::below_normal_priority` starts it below normal.

When the server exits or stops answering, the backend ends the whole job (V3 decision 5) and `ResilientEngine` switches to direct ASCII input. By default it retries after 0.25 s, 1 s, and 4 s, then waits for a manual restart. A failure shows at the next request. If a request fails within 10 seconds after a restart, that restart counts as a failed attempt, so a server that fails at every key is not restarted forever. A failure after that starts the count from zero. If the clock cannot represent the next retry time with a custom delay, the engine stays in ASCII mode until a manual restart. A key typed while the server is down is committed as typed and never dropped.

Mozc drops a session that gets no key or command for an hour and refuses its next request (read in `src/session/session_handler.cc` of `kein5/mozkey` at `5381ecda`). If no word is being composed, the backend opens a new session with the same context and sends the key again, so no typed character is lost. An unfinished word is gone with its session, so the backend reports an error until the word is discarded (`Revert` or `ResetContext`). Discarding it opens a new session, too.

## 3. Build and test

Requirements on your PC: Windows 10 or later x64, Rust as specified in [mise.toml](../mise.toml) ([setup](../README.md#build-from-source)), and the MSVC linker (the V2 portable MSVC 14.44 setup works; run its `setup_x64.bat` first).

```bat
cargo test --workspace
```

On Windows, Cargo skips the real bundle tests by default. Run the six base Mozkey checks first. Run the Zenz and upstream checks separately when their files are available. Missing required files fail an explicitly selected check.

```bat
set TRIMASEL_TEST_MOZKEY_DIR=<bundle folder>
cargo test -p trimasel-mozc --tests -- --ignored --test-threads=1 --skip mozkey_zenz_ --skip upstream_

rem Zenz context, cancellation, and scorer recovery checks
set TRIMASEL_TEST_GGUF=<model file>
cargo test -p trimasel-mozc --test conversion -- --ignored --test-threads=1 mozkey_zenz_ --nocapture

rem optional D14 switch and profile isolation checks
set TRIMASEL_TEST_UPSTREAM_MOZC_DIR=<upstream bundle folder>
cargo test -p trimasel-mozc --test conversion -- --ignored --exact upstream_mozc_switch_needs_no_caller_change
cargo test --release --locked --offline -p trimasel-mozc --test isolation -- --ignored --exact upstream_desktop_ime_profiles_and_pipes_are_untouched --nocapture

rem optional, with the upstream scorer and a verified model
cargo test --release --locked --offline -p trimasel-mozc --test conversion -- --ignored --exact upstream_zenz_recovers_when_scorer_becomes_available --nocapture

rem optional comparisons with both bundles, the upstream scorer and the model
cargo test -p trimasel-mozc --test conversion -- --ignored --exact upstream_candidate_quality_against_mozkey --nocapture
cargo test --release --locked -p trimasel-mozc --test conversion -- --ignored --exact upstream_candidate_focus_after_two_spaces --nocapture
```

The cancellation test waits for Mozkey to report a pending Zenz correction for `atsui` after `淹れたてのお茶が`. It cancels that composition and types `nihongo` in the same session. After the new reading is complete, asynchronous updates must show only `にほんご` or `日本語` and must not commit text. Enter must commit `日本語` with no callback left to run.

The recovery test starts a private copy of the bundle without `mozc_zenz_scorer.exe`. The first tea conversion must report `pipe_open_failed` or `pipe_open_timeout` and commit `暑い` without Zenz. It then copies the scorer into the test folder and starts new conversions until Zenz corrects the reading to `熱い`. The test never changes the supplied bundle or resends a commit.

All attempts use one conversion session and the same Mozc server PID. Each attempt supplies the same tea context. No keystroke or asynchronous update may commit text before Enter. Enter must commit exactly `暑い` without correction or `熱い` with correction, leaving no preedit or scheduled update. This checks engine output only.

In [Mozkey 5381ecda](https://github.com/kein5/mozkey/blob/5381ecda2234b27063d72a2b02a5ddd1fb9fa1d1/src/session/zenz_named_pipe_client.cc#L382-L563), a missing pipe triggers a launch request. Mozkey limits launch attempts to one every two seconds and retries opening the pipe in 50 ms intervals within the request and transport deadlines. A busy pipe on the first attempt follows a separate path with up to three retries. A failed open alone does not identify why the scorer was unavailable.

The context test reports `pipe_open_error=true` for a warm-up attempt only if Mozkey reported `pipe_open_failed` or `pipe_open_timeout` during that conversion. A value of `false` does not establish that the scorer was ready. The test expects `暑い` before correction and `熱い` when Zenz applies the correction.

After each warm-up or recovery conversion, the test looks for `mozc_zenz_scorer.exe` in its Windows job. It logs `scorer=present` if it finds the process and `scorer=absent` if it checks every member without a match. An empty list or incomplete lookup without a match gives `scorer=unknown`. The trace omits process IDs and paths. The snapshot cannot tell whether the process was running when Mozkey tried to open the pipe or whether it was ready to serve requests.

The trace prints selected codes only. It omits free-form diagnostics. Read the codes by stage.

- `pipe_write_timeout`, `pipe_read_header_timeout` and `pipe_read_payload_timeout` indicate a timeout after opening the pipe.
- `winhttp_receive_response_failed_12002` reports a [timeout](https://learn.microsoft.com/en-us/windows/win32/winhttp/error-messages) while waiting for a response from the local model server. The code alone cannot explain a difference in committed text.
- `server_loading` means the [scorer](https://github.com/kein5/mozkey/blob/5381ecda2234b27063d72a2b02a5ddd1fb9fa1d1/src/zenz_scorer/main.cc#L1500-L1561) stopped waiting for the local model server to become ready. `server_start_failed` and `server_exited` indicate a launch failure and a server exit, respectively.
- `zenz_async_timeout` and `zenz_async_poll_exhausted` indicate that Mozkey reached its time or poll limit while waiting for a result. `zenz_deferred_presentation_timeout` indicates that the wait to display a result expired.
- `same_as_mozc` means the scorer returned the same text as Mozc.

The upstream Mozc recovery test uses an isolated copy of the upstream bundle, its [local scorer](../tools/local-zenz/README.md) and a verified model. It copies the server and launcher to a temporary directory and leaves the supplied files in place.

The test types `atsui` after `淹れたてのお茶が`. With the scorer missing from that directory, the preview must stay on `暑い` until Enter commits it. The test copies `trimasel_zenz.exe` into the directory and types the same reading after the same text. It must then commit `熱い` with Zenz in the same session and server process.

Use a clean copy of `kein5/mozkey` at `5381ecda`. Apply the tokenizer and dual_liveness patches in its `src/zenz_runtime/llama_runtime.lock.json` to llama.cpp `620d222`. Run from the TRIMASEL root in an x64 MSVC shell with fresh output directories. The preparation step sets the server's `static_crt` flag because its Bazel transition otherwise cancels the global feature. The CMake cache selects /MT and disables UI assets and TLS. Cargo selects the static CRT for x64 MSVC.

```bat
pwsh scripts/prepare-zenz-scorer.ps1 -ForkSource <fork>\src
pushd <fork>\src
bazelisk --nowindows_enable_symlinks build --config release_build --features=static_link_msvcrt --platforms=//:windows-x86_64 ^
  //server:mozc_server_win //zenz_scorer:mozc_zenz_scorer //trimasel:trimasel_mozc_launcher
popd
cmake -C scripts/llama-release.cmake -S <patched-llama> -B <llama-build> -G Ninja
cmake --build <llama-build> --target llama-server
pwsh scripts/assemble-mozc-bundle.ps1 -BazelOut <bazel-out> -ForkSource <fork>\src ^
  -LlamaServer <llama-build>\bin\llama-server.exe -Out <bundle folder>
```

Use a new or empty `-Out` folder for each build. The script refuses a nonempty folder to avoid carrying over a test model or an older executable.

The ZIP excludes models (D2). Set `TRIMASEL_TEST_GGUF` to the separately obtained model file to test the extracted bundle. The test verifies it in a temporary profile. A local `-ModelForTests` model also works if the variable is unset.

### 3.1 Checking which server uses a test profile (2026-12-30)

The isolation tests run separately for Mozkey and upstream Mozc. The upstream test needs only the isolated server and its launcher. Without a model, the test converts a reading and checks that Enter commits the conversion result shown before the keypress.

While the server is running, the test looks for its active pipe among the Windows named pipes. Before startup and after shutdown, it compares file paths, sizes and modification times in the desktop IME profiles and checks whether the Mozc registry key exists. It does not compare file contents or registry values.

TRIMASEL prepares a profile folder before it starts the server. The isolation tests and the upstream switch test read `session.ipc` after conversion, while the server is running. The recorded process ID must match the live server. The protocol version must match the client, and the nonempty key must identify the exact pipe the client used under TRIMASEL's prefix.

On Windows 11 Home Insider Preview 26320.9877 (Core i7-1255U, 31.8 GB RAM), both Mozkey v1.4.0 and a local build of google/mozc 3.35.6354 passed the live profile check. The same caller exercised conversion, segment resizing, commit and cancellation with each server. The [upstream build instructions](../tools/upstream-mozc/README.md) set a separate profile for the dictionary generators. This build also needed a local Windows SDK lookup override and an explicit path to Bash for Git. We have not verified a build using only the default tool locations.

### 3.2 Comparing the same readings and preceding text

The [18 test cases](../crates/trimasel-mozc/tests/data/homophones.tsv) used separate profiles for each server and setting. On both servers, 6 commits matched the expected text with correction off. With the same Zenz v3.2 small Q5_K_M model, 17 matched. In the remaining case, both produced 「アツい」 for 「この辞書はとても」 followed by `atsui`, where the test expects 「厚い」. The upstream setup used the [local scorer](../tools/local-zenz/README.md).

The quality test requests conversion once when correction is off. With correction on, it waits for the live correction and presses Enter without sending Space. In the first run, both servers produced the same commits and segment boundaries in each case. The lists visible before Enter differed in all 18 cases with correction off and on. Some lists were empty. A commit alone does not establish the order of the top 5 candidates required by [ADR 0002](adr/0002-mozc-zenz.md).

In two repeats of the quality test on Windows 11 (build 26320.9877), Mozkey matched 16 of 18 expected commits in one run and 17 in the other with correction on. For 「神社にまつられた」 followed by `kami`, the same test build committed 「上」 in one run and 「神」 in the other. The upstream server matched 17 in both runs. The cause of the variation is unknown.

#### First Space after a live correction

In the upstream Mozc test build, Zenz can change the preview while you type. If it changes the word, the first unmodified Space returns to the candidate that Mozc selected before correction. The second Space advances from there. Pressing Enter directly still commits the preview.

TRIMASEL uses the original candidate ID only if the server identified the focused candidate and its text matched the active segment before correction. If that check fails or the preview stayed the same, TRIMASEL passes Space through to Mozc. Shift+Space and explicit candidate selection retain their usual behavior.

#### Comparing selections after Space

The following measurements predate the change to restore the original candidate.

We ran a second test with Space. After waiting for correction, we requested conversion and pressed Space to show the list. The first 5 candidates appeared in the same order on both servers for all 18 cases, with and without correction.

The `upstream_candidate_focus_after_two_spaces` test waits for pending updates, presses Space twice and then presses Enter. In each `browse` line, the three previews show the text before the first Space, after the first and after the second. `position` counts from 1 on the page after the second Space. `corrected` reports whether the conversion state flagged a correction before the first Space.

With correction off, both servers selected the second candidate in all 18 cases. With correction on, the first 5 candidates still matched in text and order in all 18 cases, but the selection differed in 12. The upstream server selected the sixth candidate in 4 cases.

For 「淹れたてのお茶が」 followed by `atsui`, Mozkey selected 「熱い」 in position 2 and upstream selected 「アツい」 in position 4. In all 72 trials, the selected candidate matched the highlighted segment, and Enter committed the entire preview. The test checks each server against its own preview. It reports the positions so you can compare them across servers.

We ran the test twice on its own and once as part of the Windows bundle suite. The same 12 cases showed different selections in all three runs. For 「神社にまつられた」 followed by `kami`, Mozkey showed 「神」 with a correction in the two standalone runs and 「上」 without a correction in the suite. In that case the previews already differed before the first Space.

#### Results after restoring the original candidate

On 2026-12-30 we compared the same 18 cases with and without the change in [#508](https://github.com/kein5/trimasel/pull/508). For each version we ran the test twice on its own and twice as part of the suite. Only complete runs count.

We used Windows 11 (build 26320.9877, Core i7-1255U), Mozkey v1.4.0 and upstream Mozc 3.35.6354.100. Both servers used the same Zenz v3.2 small Q5_K_M model when correction was on.

The table counts cases where the servers disagreed, out of 18 per run. The word committed by Enter differed exactly when the selected position after the second Space differed.

| Build | Zenz | Standalone 1 | Standalone 2 | Suite 1 | Suite 2 |
|---|---|---|---|---|---|
| Before #508 | Off | 0 | 0 | 0 | 0 |
| Before #508 | On | 12 | 12 | 12 | 12 |
| After #508 | Off | 0 | 0 | 0 | 0 |
| After #508 | On | 0 | 0 | 1 | 0 |

The remaining difference appeared after 「神社にまつられた」 followed by `kami`. Before the first Space, Mozkey showed 「上」 and upstream Mozc showed 「神」. Both listed the same first five candidates in the same order. After two presses of Space, Enter committed 「髪」 in position 3 on Mozkey and 「神」 in position 2 on upstream Mozc.

We do not know why the initial previews differed. Agreement in the second suite run alone does not establish that the difference is resolved.

#### Selecting candidates when a correction arrives late (2026-12-31)

The Unix test `space_advances_immediately_after_a_live_scorer_timeout` supplies fixed candidates to the upstream backend. When correction times out, the preview stays on 「暑い」. Each Space advances 1 entry, first to 「熱い」 and then to 「厚い」. Enter commits 「厚い」.

For the Windows test, we supplied a fixed correction for each sentence to both Mozkey 1.4.0 and upstream Mozc 3.35.6354.100. We did not run model inference. We used an MSVC release build with Rust 1.100.1 on Windows 11 Home Insider Preview 26320.9877 with a Core i7-1255U.

For `atsui` after 「淹れたてのお茶が」, we always returned 「熱い」 immediately. For the other 3 sentences we compared immediate replies with a delay of 6,400 ms. For each of the 4 sentences we pressed Space either 1 or 2 times. We compared the word committed by Enter and the position just before Enter.

Under each timing condition the servers committed the same words in all 8 pairs. We could confirm matching positions in 5 pairs with immediate replies and 7 with delayed replies. Mozkey did not report a position in the remaining pairs. Reversing the order of the conditions gave the same results.

When we typed `kami` after 「神社にまつられた」, the delay changed the preview before the first Space.

| Correction | Before Space | Press 1 | Press 2 |
|---|---|---|---|
| On time | 神 | 上 | 神 |
| Timed out | 上 | 神 | 髪 |

When we typed `atsui` after 「今日は気温が高くて」, both conditions started on 「暑い」. The correction matched the initial candidate, so the same keystrokes still committed the same word after a timeout.

In a separate test we restarted the servers for each sentence and delayed only the response to Mozkey. After 「蒸気を吹く」 and `kisha`, pressing Space 2 times and then Enter committed 「汽車」 on Mozkey and 「貴社」 on upstream Mozc.

Even after reversing the sentence and server order, we reproduced all 3 differences in committed words from #543. Mozkey reported the same communication timeout. The cause of the differences with the actual model remains unconfirmed. The selection comparison is incomplete, so Mozkey remains the default.

#### Where the selected position was missing (2026-12-31)

In each run, 60 of 72 pairs lacked a comparable position after the first Space. In every such pair one server response already lacked a candidate window before TRIMASEL built the page.

We ran the 18 examples three times on Windows 11 Home Insider Preview 26320.9877 with a Core i7-1255U. Each run used fresh profiles for Mozkey 1.4.0 and upstream Mozc 3.35.6354.100. We tested with correction off and on using Zenz v3.2 small Q5_K_M.

Each pair compares the same input on both servers. We counted the first press in both the one-Space and two-Space tests. Each press produced one decoded response.

The table shows counts per run. They were identical in the first two runs.

| Press | Correction | Pairs | Same position | Different positions | Cannot compare |
|---|---|---|---|---|---|
| First | Off | 36 | 0 | 0 | 36 |
| First | On | 36 | 12 | 0 | 24 |
| Second | Off | 18 | 18 | 0 | 0 |
| Second | On | 18 | 18 | 0 | 0 |

With correction off, upstream Mozc returned a selection in the separate list of all candidates on every first press. It returned no window. A position in that list cannot tell us where the selection would appear on a page.

With correction on, Mozkey returned neither list on 24 first presses. The preview reported an applied correction in each of those cases.

Positions matched in all 36 pairs after the second press. All 72 pairs with Space committed the same word on both servers.

We treat the third run as supplementary because another task started SteamVR during the test. The counts in the table were the same. Mozkey reported one correction timeout in that run. The positions and committed word still matched in that case.

The separate test with delayed correction showed that committed words can differ. The first selected position still cannot be compared for every pair. Mozkey remains the default.

#### Checking the results before switching servers

Check the case count in each `space-summary` line. The [comparison guide](../tools/local-zenz/README.md) explains how to read the `space-diff` lines.

Before changing the default, pair the `browse` records for Mozkey and upstream Mozc by input, preceding text and Zenz setting. For each pair, compare `position` after the second Space and the text committed by Enter. The line following each `browse` record contains the committed text.

If the servers disagree, check the previews and `corrected` to see whether the difference was already present before Space.

Under [ADR 0003](adr/0003-mozc-space-selection.md), keep Mozkey as the default until the selection differences are resolved and the comparison passes on a repeat run. All [ADR 0002](adr/0002-mozc-zenz.md) checks still apply.

### 3.3 Typing with the upstream server in SteamVR

In SteamVR (build 27305959), a test build of TRIMASEL at `8e0207e` used the upstream server with virtual controllers. We opened a test field twice per launch, entered `atsui` after 「淹れたてのお茶が」 and pressed Enter without first pressing Space. The 4 trials with correction off inserted 「あつい」 and the 4 with correction on inserted 「熱い」. Each insertion was acknowledged once. The original Mozkey profile's test marker stayed intact. The test did not assess physical controller tracking.

## 4. TRIMASEL's Mozkey fork

Branch `trimasel/v1.4.0` in `kein5/mozkey` starts at Mozkey tag `v1.4.0` (`1e1e7e4`, 2026-12-13) with the changes below in `5381ecda`. Upstream `ff8dd848` already uses `SystemUtil::GetUserProfileDirectory()` for Windows feedback, so patch `0004` is retired. The maintainer approved a 14-day exception on 2026-12-18 to migrate directly to the latest stable Mozkey.

| Change | Files |
|---|---|
| `0001` OSS dictionary only | `data/dictionary_oss/BUILD.bazel` |
| `0002` portable Windows SDK (build only) | `bazel/windows_sdk_repository.bzl` |
| `0003` isolation of pipe, kernel-object, registry, profile, and scorer names | `base/const.h`, `base/system_util.cc`, `protocol/config.proto`, `zenz_scorer/main.cc` |
| Launcher helper | `trimasel/BUILD.bazel`, `trimasel/mozc_launcher_main.cc` (new files) |

The committed prebuilt `llama-server.exe` and GGUF model stay in the fork (Issue #5 decision ★5); `assemble-mozc-bundle.ps1` refuses every file inside the fork's source tree.

## 5. Pinned versions and licenses (Rust updated 2026-12-15, Mozkey exception approved 2026-12-18)

| Component | Version | Released | License | Use |
|---|---|---|---|---|
| Rust toolchain | 1.100.1 | 2026-11-27 | MIT OR Apache-2.0 | build |
| `prost`, `prost-derive` | 0.14.6 | 2026-11-12 | Apache-2.0 | runtime / derive |
| `bytes` | 1.12.1 | 2026-07-08 | MIT | runtime (via prost) |
| `anyhow` | 1.0.104 | 2026-07-18 | MIT OR Apache-2.0 | build (prost-derive) |
| `itertools` | 0.15.0 | 2026-06-16 | MIT OR Apache-2.0 | build (prost-derive) |
| `either` | 1.19.0 | 2026-10-06 | MIT OR Apache-2.0 | build (via itertools) |
| `proc-macro2` | 1.0.107 | 2026-07-19 | MIT OR Apache-2.0 | build |
| `quote` | 1.0.47 | 2026-07-19 | MIT OR Apache-2.0 | build |
| `syn` | 2.0.119 | 2026-07-15 | MIT OR Apache-2.0 | build |
| `unicode-ident` | 1.0.27 | 2026-10-12 | (MIT OR Apache-2.0) AND Unicode-3.0 | build |
| `windows-sys` | 0.61.2 | 2025-10-06 | MIT OR Apache-2.0 | runtime (Windows) |
| `windows-link` | 0.2.1 | 2025-10-06 | MIT OR Apache-2.0 | runtime (Windows) |
| protoc (code generation only) | 34.1 | 2026-03-20 | BSD-3-Clause | `tools/protogen` |
| `prost-build` and its dependencies | 0.14.6 (see `tools/protogen/Cargo.lock`) | all ≥ 14 days | MIT / Apache-2.0 / Zlib / Unlicense combinations | `tools/protogen` only |
| Mozc protocol files (vendored) | Mozkey `v1.4.0` + `0003` | 2026-12-13 | BSD-3-Clause | `crates/trimasel-mozc/proto/` |

Versions newer than the rule allowed at resolution time were pinned back: `bytes` 1.12.2 → 1.12.1, `anyhow` 1.0.105 → 1.0.104, and in `tools/protogen` `regex` 1.13.2 → 1.13.1, `regex-automata` 0.4.19 → 0.4.18, `regex-syntax` 0.8.12 → 0.8.11, `hashbrown` 0.17.2 → 0.17.1. Every license above permits redistribution with TRIMASEL's MIT application; Apache-2.0 components need their license text in `NOTICE.md` once binaries are distributed (M6).

---

# 日本語

状態: M1（Issue #6）の最初の作業単位、2026-12-01。英語版を正本とします。

## 1. この作業単位に含まれるもの

| パス | 役割 |
|---|---|
| `crates/trimasel-conversion` | OS に依存しない `ConversionEngine` トレイト（設計書 4.4節）、エンジンに依存しない型、任意の `ZenzExtension`、`AsciiFallbackEngine`、`ResilientEngine`（回数を限った再起動とバックオフ、変換が使えない間の ASCII 直接入力）。依存クレートなし。 |
| `crates/trimasel-platform` | プラットフォーム境界（4.7節）: `IpcTransport`、`ProcessSupervisor`、`StoragePaths`。Windows 実装: `NamedPipeTransport`、`JobObjectSupervisor`、`ensure_low_integrity_dir`、`SingleInstanceLock`。Unix 向け: `UnixSocketTransport` と XDG のパス（コンパイルのみ。Linux の Mozc サーバーとの組み合わせは未試験）。 |
| `crates/trimasel-mozc` | `MozcIpcBackend`: プラットフォームの通信路の上で `commands.proto` を話し、`mozc_server.exe` を監督下の子プロセスとして扱う（D9、D14）。prost のコードは `crates/trimasel-mozc/proto/` に置いた `.proto` から生成。 |
| `tools/protogen` | prost のコードを生成し直すツール（別の Cargo ワークスペース。アプリには含まれない）。 |
| `scripts/assemble-mozc-bundle.ps1` | ソースからビルドしたバイナリだけで変換バンドルを作る。フォークにコミット済みのバイナリは受け付けない。 |
| `scripts/check-dependency-ages.ps1` | `Cargo.lock` の全クレートの公開日とライセンスを一覧にし、公開から14日未満の版を指摘する。 |

どのクレートも SteamVR、OpenVR、UI ライブラリに依存しません。

## 2. 変換サーバーの起動の流れ

1. `MozcIpcBackend::start` は、プロファイルのフォルダー（既定は `%LOCALAPPDATA%\trimasel\profile\mozc`）に Low の整合性ラベルを付けます。`mozc_server.exe` は Low の整合性で動くため、このラベルがないフォルダーには書き込めません（V2 の試験 T8）。
2. `JobObjectSupervisor` は、`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` 付きで、ジョブからの離脱を許すフラグを持たない Job Object を作り、`trimasel_mozc_launcher.exe` を一時停止状態で起動してジョブに入れてから再開します。
3. 起動補助プログラム（フォーク内で Mozc の `base/win32/win_sandbox` を使ってビルド。V2 の判断2）は、Mozc 自身のクライアントと同じ方法で `mozc_server.exe` を起動し、`server_pid=<pid>` を出力して終了します。Mozc のサンドボックスのジョブは TRIMASEL のジョブの内側に入れ子になるため、サーバー、`mozc_zenz_scorer.exe`、`llama-server.exe` はすべてこのジョブに残ります。
4. バックエンドはプロファイル内の `session.ipc` を読み、IPC プロトコルの版（3）とサーバーの PID を確かめます。要求を送る前には毎回、`GetNamedPipeServerProcessId` で監督中の PID であることを確認します。
5. バックエンドはサーバーの設定を読み出し、TRIMASEL が管理する項目を書き換えて戻します。MS-IME のキー割り当て、履歴学習、そして Mozkey ではライブ変換、Zenz、Zenz フィードバック学習の4つのスイッチです。Mozkey はこれらが未設定だと有効にするため、TRIMASEL は常に明示的に設定します。英語入力の例外、プリセットの自動更新、外部辞書は無効にします。スコアラーのパイプは専用の既定値に戻します。ライブ変換または Zenz を使う場合、Mozkey が句読点変換を優先しないよう句読点変換を無効にします。Zenz のフィードバック学習は既定で無効です（Issue #5 の判断 ★4）。

サーバーの環境変数: `LLAMA_`、`MOZC_ZENZ_`、`TRIMASEL_MOZC_` で始まる変数を取り除いてから、`TRIMASEL_MOZC_PROFILE_DIR` と `MOZC_ZENZ_THREADS=2`（V3 の判断2）を設定します。サーバーは既定では通常の優先度で動きます。`MozcBackendConfig::below_normal_priority` を有効にすると通常より低い優先度で起動します。

サーバーが終了したり応答しなくなったりすると、バックエンドはジョブ全体を終了させ（V3 の判断5）、`ResilientEngine` は ASCII の直接入力に切り替えます。既定では0.25秒、1秒、4秒の間隔で再起動を試み、それでも失敗した場合は手動の再起動を待ちます。サーバーの失敗には、次に要求を送ったときに気づきます。再起動から10秒以内の要求が失敗したときは、その再起動を失敗として数えます。キーを受けるたびに落ちるサーバーを際限なく再起動しないためです。10秒たったあとの失敗では、回数を最初から数え直します。待ち時間を変更して次の再起動時刻が時計で表せる範囲を超えた場合も、手動で再起動するまで ASCII の直接入力を続けます。サーバーが止まっている間に打ったキーは、打ったとおりに確定され、捨てられることはありません。

Mozc は、キーや操作が1時間届かなかったセッションを破棄し、次の要求を拒みます（`kein5/mozkey` の `5381ecda` にある `src/session/session_handler.cc` で確認）。入力中の語がなければ、バックエンドは同じ文脈で新しいセッションを開き、同じキーを送り直します。このため打った文字は失われません。入力中の語はセッションと一緒に消えているので、その語を破棄する（`Revert` または `ResetContext`）まで、バックエンドはエラーを返します。破棄したときも新しいセッションを開きます。

## 3. ビルドと試験

お使いの PC に必要なもの: Windows 10 以降の x64、[mise.toml](../mise.toml) で指定した Rust（[準備手順](../README.md#ソースからのビルド)）、MSVC のリンカー（V2 のポータブル MSVC 14.44 で動きます。先にその `setup_x64.bat` を実行します）。

```bat
cargo test --workspace
```

Windowsでは実際のバンドルを使う試験をCargoが既定で除外します。Mozkeyの基本6件を先に実行してください。

Zenzと上流版の試験は必要なファイルを用意してから個別に実行します。ファイルが足りないと指定した試験は失敗します。

```bat
set TRIMASEL_TEST_MOZKEY_DIR=<バンドルのフォルダー>
cargo test -p trimasel-mozc --tests -- --ignored --test-threads=1 --skip mozkey_zenz_ --skip upstream_

rem Zenz の文脈試験、取り消し試験、スコアラーの復帰試験
set TRIMASEL_TEST_GGUF=<モデルファイル>
cargo test -p trimasel-mozc --test conversion -- --ignored --test-threads=1 mozkey_zenz_ --nocapture

rem D14 の切り替え試験とプロファイルの分離試験
set TRIMASEL_TEST_UPSTREAM_MOZC_DIR=<上流版バンドルのフォルダー>
cargo test -p trimasel-mozc --test conversion -- --ignored --exact upstream_mozc_switch_needs_no_caller_change
cargo test --release --locked --offline -p trimasel-mozc --test isolation -- --ignored --exact upstream_desktop_ime_profiles_and_pipes_are_untouched --nocapture

rem 上流版の補正プログラムと検証済みのモデルを使う復帰試験
cargo test --release --locked --offline -p trimasel-mozc --test conversion -- --ignored --exact upstream_zenz_recovers_when_scorer_becomes_available --nocapture

rem 両方のバンドル、上流版用の補正プログラム、モデルを使う比較試験
cargo test -p trimasel-mozc --test conversion -- --ignored --exact upstream_candidate_quality_against_mozkey --nocapture
cargo test --release --locked -p trimasel-mozc --test conversion -- --ignored --exact upstream_candidate_focus_after_two_spaces --nocapture
```

取り消し試験では「淹れたてのお茶が」に続けて`atsui`と打ち、MozkeyがZenzの補正待ちを報告するまで待ちます。変換を取り消し、同じセッションで`nihongo`と打ちます。読みを打ち終えた後の非同期更新では「にほんご」か「日本語」だけが表示され、文字が勝手に確定しないことを確かめます。Enterで「日本語」が確定し、次の更新が残っていなければ合格です。

復帰試験では、試験用のフォルダーに`mozc_zenz_scorer.exe`を除く実行ファイルをコピーします。最初のお茶の例で`pipe_open_failed`か`pipe_open_timeout`が記録され、Zenzの補正なしで「暑い」が確定することを確かめます。次にスコアラーを試験用のフォルダーへコピーし、Zenzが「熱い」に補正するまで新たな変換を試します。元のバンドルは変更せず、確定済みの文も再送しません。

復帰試験では同じ変換セッションと同じMozcサーバーのプロセスIDを使い続けます。毎回同じお茶の文脈を渡し、キー入力や補正結果の受け取りでEnterを押す前に文字が確定しないことを調べます。Enterで確定するのは補正前なら「暑い」、補正後なら「熱い」の一語だけです。確定後に未確定の文字や更新予定が残っていないことも確認します。検証範囲は変換エンジンの出力までです。

[Mozkey 5381ecda](https://github.com/kein5/mozkey/blob/5381ecda2234b27063d72a2b02a5ddd1fb9fa1d1/src/session/zenz_named_pipe_client.cc#L382-L563)は、パイプが見つからないとスコアラーの起動を要求します。起動の試行は2秒に1回までです。要求と通信の期限内で50ミリ秒ごとにパイプを開き直します。最初からパイプが使用中なら別の処理で最大3回試し直します。パイプを開けなかったという情報だけではスコアラーを使えなかった原因は分かりません。

文脈試験の準備中は、変換ごとにパイプの接続結果を表示します。Mozkeyが`pipe_open_failed`か`pipe_open_timeout`を返したときだけ`pipe_open_error=true`になります。`false`でもスコアラーの準備が済んだとは限りません。補正前に「暑い」が確定し、Zenzの補正が働くと「熱い」が確定することを確認します。

準備中と復帰試験では、変換の直後に試験用のWindowsジョブ内で`mozc_zenz_scorer.exe`を探します。見つかれば`scorer=present`、全プロセスを調べても見つからなければ`scorer=absent`と表示します。一覧が空の場合や、一部を照会できずに見つからなかった場合は`scorer=unknown`です。プロセスIDとパスは記録しません。変換後の状態だけでは、パイプの接続を試みた時点でプロセスが動いていたか、要求を受け付けられたかは分かりません。

試験では決められた診断コードだけを表示し、自由記述の診断文は省きます。どの段階で何が起きたかを次のように読み取れます。

- `pipe_write_timeout`、`pipe_read_header_timeout`、`pipe_read_payload_timeout`はパイプを開いた後の書き込みや読み取りが時間切れになったことを示します。
- `winhttp_receive_response_failed_12002` は、お使いのPCで動く補正用サーバーの応答を待つ間に[時間切れ](https://learn.microsoft.com/ja-jp/windows/win32/winhttp/error-messages)が起きたことを示します。この記録だけでは、確定した語に差が出た原因は分かりません。
- `server_loading`は、[スコアラー](https://github.com/kein5/mozkey/blob/5381ecda2234b27063d72a2b02a5ddd1fb9fa1d1/src/zenz_scorer/main.cc#L1500-L1561)がローカルのモデルサーバーの準備を待つ時間を使い切ったことを示します。`server_start_failed`は起動の失敗、`server_exited`はサーバーの終了を示します。
- `zenz_async_timeout`と`zenz_async_poll_exhausted`は、Mozkeyが結果を待つ時間か問い合わせ回数の上限に達したことを示します。`zenz_deferred_presentation_timeout`は結果の表示を待つ時間が切れたことを示します。
- `same_as_mozc`ならスコアラーが返した文字列はMozcの結果と同じです。

上流版Mozcの復帰試験には分離した上流版サーバーと[端末内で動く補正プログラム](../tools/local-zenz/README.md)、検証済みのモデルを使います。

試験用のフォルダーにサーバーと起動補助プログラムだけをコピーします。元のフォルダーのファイルは移動しません。

「淹れたてのお茶が」に続けて `atsui` と入力します。補正プログラムがないときは「暑い」の表示が続き、Enterで「暑い」と確定することを確認します。

試験用のフォルダーに `trimasel_zenz.exe` をコピーし、同じ文の後に同じ読みを打ちます。同じセッションとサーバープロセスでZenzが補正し、「熱い」と確定すれば成功です。

`kein5/mozkey` の `5381ecda` の未変更のコピーを使います。`src/zenz_runtime/llama_runtime.lock.json` の tokenizer と dual_liveness のパッチを llama.cpp `620d222` に適用します。x64 MSVC のシェルで TRIMASEL のルートから実行し、新しい出力先を使います。サーバーの Bazel 設定が全体の静的リンク指定を取り消すため、準備時に `static_crt` も有効にします。CMake の初期設定で /MT を選び、UI 資産と TLS を無効にします。Cargo も x64 MSVC で CRT を静的リンクします。

```bat
pwsh scripts/prepare-zenz-scorer.ps1 -ForkSource <fork>\src
pushd <fork>\src
bazelisk --nowindows_enable_symlinks build --config release_build --features=static_link_msvcrt --platforms=//:windows-x86_64 ^
  //server:mozc_server_win //zenz_scorer:mozc_zenz_scorer //trimasel:trimasel_mozc_launcher
popd
cmake -C scripts/llama-release.cmake -S <patched-llama> -B <llama-build> -G Ninja
cmake --build <llama-build> --target llama-server
pwsh scripts/assemble-mozc-bundle.ps1 -BazelOut <bazel-out> -ForkSource <フォーク>\src ^
  -LlamaServer <llama-build>\bin\llama-server.exe -Out <バンドルのフォルダー>
```

毎回、`-Out` に新しいフォルダーか空のフォルダーを指定します。試験用モデルや古い実行ファイルが残らないよう、中身のあるフォルダーは受け付けません。

ZIP にモデルは含めません（D2）。展開したバンドルの試験には、別途入手したモデルファイルを `TRIMASEL_TEST_GGUF` に指定します。試験用の一時プロファイルで照合します。環境変数を指定しない場合はローカルの `-ModelForTests` 用モデルも使えます。

### 3.1 試験用プロファイルを使っているサーバーの確認（2026-12-30）

Mozkeyと上流版Mozcの分離試験は個別に実行できます。上流版で必要なのは専用の変換サーバーと起動用プログラムだけです。モデルを使わないときは読みを変換し、Enterで確定した文字が確定直前の変換結果と一致するかを調べます。

変換サーバーの稼働中に、Windowsの名前付きパイプの一覧から接続先を探します。起動前と終了後にはデスクトップ用IMEのプロファイルにあるファイルのパス、サイズ、更新日時を比べます。

Mozcのレジストリキーの有無も確認します。ファイルの内容とレジストリの値は比較しません。

TRIMASELは変換サーバーの起動前にプロファイルのフォルダーを用意します。両サーバーの分離試験と上流版への切り替え試験では、変換を済ませてサーバーを止める前に`session.ipc`を読みます。

記録されたプロセスIDを稼働中のサーバーと照合し、通信のバージョンがクライアントと一致するかを調べます。接続用のキーが空の場合や、キーから組み立てたTRIMASEL専用のパイプ名が実際の接続先と異なる場合も試験は失敗します。

Windows 11 Home Insider Preview 26320.9877（Core i7-1255U、メモリ31.8 GB）で試験しました。対象はMozkey v1.4.0と手元でビルドしたgoogle/mozc 3.35.6354です。

両方とも稼働中のプロファイルの照合に合格しました。同じ呼び出し元から変換、文節の伸縮、確定と取り消しを試しました。

[上流版のビルド手順](../tools/upstream-mozc/README.md)では辞書の生成に専用のプロファイルを指定します。試験環境ではWindows SDKの探索先とGitに付属するBashの場所も指定しました。標準の探索先だけでのビルドは未検証です。

### 3.2 同じ読みと前の文を使った比較

サーバーと補正の設定ごとに別のプロファイルを使い、[同じ18例](../crates/trimasel-mozc/tests/data/homophones.tsv)を変換しました。どちらのサーバーでも確定した文字が期待どおりだったのは補正なしで6例です。同じZenz v3.2 small Q5_K_Mで補正すると17例が一致しました。

残る1例は「この辞書はとても」に続けて `atsui` と入力した場合です。期待した「厚い」に対し、どちらも「アツい」と確定しました。上流版には[端末内で動く補正プログラム](../tools/local-zenz/README.md)を組み合わせました。

品質の比較では補正なしのときに1回変換します。補正ありのときは自動補正を待ち、Spaceを押さずにEnterで確定します。

初回は両サーバーで確定した文字と文節の境界がすべて一致しました。Enterを押す直前の候補一覧は、補正の有無にかかわらず18例すべてで異なりました。

一覧が空の例もあります。[設計判断0002](adr/0002-mozc-zenz.md)で求める上位5件の順序は、確定結果だけでは分かりません。

Windows 11（ビルド26320.9877）で同じ試験用ビルドを使い、品質の比較を2回繰り返しました。補正ありで18例のうち期待どおりだったのはMozkeyで16例と17例、上流版では2回とも17例です。

「神社にまつられた」に続けて `kami` と入力すると、Mozkeyは1回目に「上」、2回目に「神」を確定しました。差が出た原因は分かっていません。

#### 自動補正後の最初のSpace

上流版Mozcの試験用ビルドでは、入力中にZenzが表示中の語を変えることがあります。語が変わった後にSpaceだけを押すと、補正前にMozcが選んでいた候補に戻ります。

2回目のSpaceで次の候補へ進みます。Spaceを押さずにEnterを押すと、表示中の語がそのまま確定します。

TRIMASELはサーバーの応答から補正前の候補の識別子を読み取ります。その候補の語が補正前に選択していた文節の表示と一致するときだけ、元の候補に戻します。

識別子が不明な場合や表示が一致しない場合は、SpaceをそのままMozcへ渡します。補正で語が変わらなかった場合も同じです。

ShiftとSpaceを一緒に押したときや、候補を直接選んだときの動作は変わりません。

#### Spaceを押した後の比較

以下の結果は補正前の候補に戻す処理を加える前の記録です。

別の試験では補正の終了を待ち、変換してからSpaceで一覧を開きました。補正の有無にかかわらず、18例すべてで上位5件の文字と順序が一致しました。

`upstream_candidate_focus_after_two_spaces` は更新を待ってからSpaceを2回押し、Enterで確定する試験です。`browse` の行で、Spaceを押す前と1回目を押した後、2回目を押した後の表示を見比べられます。

`position` は2回目の後に選んだ候補の位置です。表示中のページの先頭を1と数えます。最初のSpaceを押す前に補正済みと記録されていれば、`corrected` は `true` です。

補正なしでは18例すべてで両サーバーが2番目の候補を選びました。補正ありでも上位5件の文字と順序は全18例で一致しましたが、12例で選択位置が異なりました。上流版で6番目の候補を選んだのは4例です。

「淹れたてのお茶が」に続けて `atsui` と入力した例では、Mozkeyが2番目の「熱い」を選び、上流版が4番目の「アツい」を選びました。

全72回で選んだ候補と強調表示した文節が一致し、Enterで表示どおりの全文が確定しました。試験ではサーバーごとに表示と確定結果の一致を調べます。サーバー間の選択位置の違いは記録で比較できます。

試験を単独で2回実行し、ほかの試験と続けてもう1回実行しました。3回とも選択位置に差が出たのは同じ12例です。

ただし「神社にまつられた」の例では、Mozkeyが単独実行で補正した「神」を表示し、続けて実行したときは補正せずに「上」を表示しました。この場合はSpaceを押す前から違いがあります。

#### 補正前の候補に戻す処理を加えた後の結果

2026-12-30に [#508](https://github.com/kein5/trimasel/pull/508) の変更前後で同じ18例を比較しました。集計の対象は最後まで実行できた試験です。変更前と変更後にそれぞれ単独で2回、ほかの試験と一緒に2回実行しました。

試験環境はWindows 11（ビルド26320.9877、Core i7-1255U）です。Mozkey v1.4.0と上流版Mozc 3.35.6354.100を使いました。補正を有効にしたときのモデルはどちらもZenz v3.2 small Q5_K_Mです。

表は18例のうち両サーバーで結果が異なった例の数を示します。各回で2回目のSpaceの後に選択位置が異なった例と、Enterで確定した語が異なった例は一致しました。

| 試験対象 | Zenz | 単独1回目 | 単独2回目 | 一括1回目 | 一括2回目 |
|---|---|---|---|---|---|
| 変更前 | 無効 | 0 | 0 | 0 | 0 |
| 変更前 | 有効 | 12 | 12 | 12 | 12 |
| 変更後 | 無効 | 0 | 0 | 0 | 0 |
| 変更後 | 有効 | 0 | 0 | 1 | 0 |

変更後も差が出たのは「神社にまつられた」に続けて `kami` と入力した例です。最初のSpaceを押す前にMozkeyは「上」を表示し、上流版は「神」を表示しました。

上位5件の候補と順序は同じでした。Spaceを2回押してEnterで確定すると、Mozkeyでは3番目の「髪」が入りました。上流版では2番目の「神」が入りました。

最初の表示が違った原因は分かっていません。一括試験の2回目で全例が一致しただけでは、差が解消したと判断できません。

#### 補正の応答を遅らせたときの候補選択（2026-12-31）

Unix の自動試験 `space_advances_immediately_after_a_live_scorer_timeout` では上流版の変換処理に試験用の候補を返します。

補正が時間切れになったときに残るのは「暑い」です。Space を押すたびに「熱い」「厚い」と1つずつ進み、Enter で「厚い」が確定します。

Windows の試験では Mozkey 1.4.0 と上流版 Mozc 3.35.6354.100 の両方で、文章ごとに決めた語を補正結果として返しました。モデルの推論は行っていません。Windows 11 Home Insider Preview 26320.9877、Core i7-1255U、Rust 1.100.1 の MSVC 向けリリースビルドで実行しました。

「淹れたてのお茶が」に続く `atsui` には常に「熱い」をすぐに返しました。残る3文ではすぐに返す場合と 6,400 ミリ秒待ってから返す場合を比べました。

4文で Space を1回押す場合と2回押す場合を試し、Enter で確定した語と確定直前の選択位置を照合しました。

どちらの条件でも両サーバーの確定語は8組すべてで一致しました。選択位置まで一致を確認できたのは、すぐに返したときが5組、遅らせたときが7組でした。

残りは Mozkey が選択位置を返さず、比較できませんでした。条件の順序を逆にしても同じ結果でした。

「神社にまつられた」に続けて `kami` と打つと、応答の遅れで最初の Space を押す前から表示が変わりました。

| 補正の応答 | 押す前 | 1回目 | 2回目 |
|---|---|---|---|
| 間に合う | 神 | 上 | 神 |
| 時間切れ | 上 | 神 | 髪 |

「今日は気温が高くて」に続けて `atsui` と打つと、どちらも「暑い」から始まりました。補正結果が元の候補と同じなら、時間切れでも同じ手順で同じ語を確定できました。

別の試験では文ごとに変換サーバーを起動し直し、Mozkey だけで応答を遅らせました。「蒸気を吹く」に続けて `kisha` と打ち、Space を2回押してから Enter で確定します。

Mozkey では「汽車」が確定し、上流版では「貴社」が確定しました。

文とサーバーの順序を逆にしても、#543 で確定語が違った3件すべてで同じ差が出ました。Mozkey が記録した通信の時間切れも一致しました。実際のモデルで起きた差の原因は未確認です。

選択位置の比較は未完了です。既定の変換サーバーには引き続き Mozkey を使います。

#### 選択位置が分からないときのサーバー応答（2026-12-31）

最初の Space で両サーバーの選択位置を比較できなかったのは、各試行で72組中60組です。いずれも TRIMASEL がページを作る前の応答に表示用の一覧がありませんでした。

試験環境は Windows 11 Home Insider Preview 26320.9877 と Core i7-1255U です。18例を3回試し、試行ごとに Mozkey 1.4.0 と上流版 Mozc 3.35.6354.100 のプロファイルを新しく作りました。

Zenz v3.2 small Q5_K_M による補正を有効にした場合と無効にした場合を比べました。

同じ入力を両サーバーで試した結果を1組とします。Space を1回押す試験と2回押す試験の両方で、最初に押したときの位置を調べました。どの操作でも応答を1件ずつ読み取れました。

表は1試行あたりの結果です。最初の2試行で件数は同じでした。

| Space | 補正 | 比較した組 | 位置が一致 | 位置が異なる | 比較できない |
|---|---|---|---|---|---|
| 1回目 | なし | 36 | 0 | 0 | 36 |
| 1回目 | あり | 36 | 12 | 0 | 24 |
| 2回目 | なし | 18 | 18 | 0 | 0 |
| 2回目 | あり | 18 | 18 | 0 | 0 |

補正を切った上流版は最初の Space で毎回、全候補のリストに選択位置を返しました。表示用の一覧はありませんでした。全候補のリストだけではページ内の位置を特定できません。

補正を有効にした Mozkey が最初の Space でどちらの一覧も返さなかったのは36組中24組です。いずれも直前のプレビューには補正が反映されていました。

2回目の選択位置は36組すべてで一致しました。Space を押してから確定した語も72組すべてで同じでした。

3試行目は途中で別の作業が SteamVR を起動したため、参考値とします。表の件数は最初の2試行と同じです。Mozkey で補正の応答が1件だけ時間切れになりましたが、その例でも選択位置と確定語は一致しました。

補正を意図的に遅らせた試験では確定語が異なる例もありました。最初の選択位置を比較できない組が残るため、既定の変換サーバーは Mozkey のままです。

#### 切り替え前の結果の確認

`space-summary` の行で例数を確認します。差が出た例は[比較手順](../tools/local-zenz/README.md)に沿って `space-diff` の行で調べます。

既定の切り替え前に、入力と前の文が同じ `browse` の行をMozkeyと上流版で照合します。比べるのは2回目のSpaceを押した後の `position` とEnterで確定した文字です。Zenzの有効時と無効時を分けて記録します。

確定した文字は `browse` の次の行にあります。両者に差があれば、各段階の表示と `corrected` からSpaceを押す前に違いがあったかを調べます。

[設計判断0003](adr/0003-mozc-space-selection.md)に従い、選択位置の差を解消して再試験で一致を確認するまで、既定のサーバーはMozkeyのままです。[設計判断0002](adr/0002-mozc-zenz.md)の検査もすべて行います。

### 3.3 SteamVRで上流版を使った入力

SteamVR（ビルド27305959）でTRIMASELの試験用ビルド `8e0207e` を上流版につなぎました。操作には仮想コントローラーを使いました。実物のコントローラーの追跡は仮想機器で確認できません。

起動ごとに試験用の入力欄を開き、閉じてからもう一度開きました。「淹れたてのお茶が」に続けて `atsui` と入力し、Spaceを押さずにEnterで確定しました。

補正なしの4回は「あつい」、補正ありの4回は「熱い」が入りました。入力欄から受け取りの応答があったのは操作ごとに1回です。Mozkey用の保存先に置いた試験ファイルは変わりませんでした。

## 4. TRIMASEL の Mozkey フォーク

`kein5/mozkey` のブランチ `trimasel/v1.4.0` は Mozkey のタグ `v1.4.0`（`1e1e7e4`、2026-12-13）から始まり、`5381ecda` に次の変更をまとめています。上流の `ff8dd848` で Windows のフィードバック保存先が `SystemUtil::GetUserProfileDirectory()` に変わったため、パッチ `0004` は廃止しました。最新安定版に直接移行するため、2026-12-18 に保守担当者が14日ルールの例外を承認しました。

| 変更 | ファイル |
|---|---|
| `0001` OSS 辞書のみ | `data/dictionary_oss/BUILD.bazel` |
| `0002` ポータブルな Windows SDK（ビルド専用） | `bazel/windows_sdk_repository.bzl` |
| `0003` パイプ、カーネルオブジェクト、レジストリ、プロファイル、スコアラーの名前の隔離 | `base/const.h`、`base/system_util.cc`、`protocol/config.proto`、`zenz_scorer/main.cc` |
| 起動補助プログラム | `trimasel/BUILD.bazel`、`trimasel/mozc_launcher_main.cc`（新規ファイル） |

フォークにコミット済みのビルド済み `llama-server.exe` と GGUF モデルは残します（Issue #5 の判断 ★5）。`assemble-mozc-bundle.ps1` はフォークのソースツリー内のファイルをすべて拒否します。

## 5. 固定した版とライセンス（Rust は 2026-12-15 に更新、Mozkey の例外は 2026-12-18 に承認）

| 部品 | 版 | 公開日 | ライセンス | 用途 |
|---|---|---|---|---|
| Rust ツールチェーン | 1.100.1 | 2026-11-27 | MIT OR Apache-2.0 | ビルド |
| `prost`、`prost-derive` | 0.14.6 | 2026-11-12 | Apache-2.0 | 実行時／derive |
| `bytes` | 1.12.1 | 2026-07-08 | MIT | 実行時（prost 経由） |
| `anyhow` | 1.0.104 | 2026-07-18 | MIT OR Apache-2.0 | ビルド（prost-derive） |
| `itertools` | 0.15.0 | 2026-06-16 | MIT OR Apache-2.0 | ビルド（prost-derive） |
| `either` | 1.19.0 | 2026-10-06 | MIT OR Apache-2.0 | ビルド（itertools 経由） |
| `proc-macro2` | 1.0.107 | 2026-07-19 | MIT OR Apache-2.0 | ビルド |
| `quote` | 1.0.47 | 2026-07-19 | MIT OR Apache-2.0 | ビルド |
| `syn` | 2.0.119 | 2026-07-15 | MIT OR Apache-2.0 | ビルド |
| `unicode-ident` | 1.0.27 | 2026-10-12 | (MIT OR Apache-2.0) AND Unicode-3.0 | ビルド |
| `windows-sys` | 0.61.2 | 2025-10-06 | MIT OR Apache-2.0 | 実行時（Windows） |
| `windows-link` | 0.2.1 | 2025-10-06 | MIT OR Apache-2.0 | 実行時（Windows） |
| protoc（コード生成のみ） | 34.1 | 2026-03-20 | BSD-3-Clause | `tools/protogen` |
| `prost-build` とその依存 | 0.14.6（`tools/protogen/Cargo.lock` を参照） | すべて14日以上前 | MIT／Apache-2.0／Zlib／Unlicense の組み合わせ | `tools/protogen` のみ |
| Mozc のプロトコル定義（同梱） | Mozkey `v1.4.0` ＋ `0003` | 2026-12-13 | BSD-3-Clause | `crates/trimasel-mozc/proto/` |

依存関係を解決した時点で14日ルールより新しかった版は古い版に固定し直しました: `bytes` 1.12.2 → 1.12.1、`anyhow` 1.0.105 → 1.0.104、`tools/protogen` では `regex` 1.13.2 → 1.13.1、`regex-automata` 0.4.19 → 0.4.18、`regex-syntax` 0.8.12 → 0.8.11、`hashbrown` 0.17.2 → 0.17.1。表のライセンスはいずれも TRIMASEL の MIT のアプリとともに再配布できます。Apache-2.0 の部品は、バイナリを配布する段階（M6）で `NOTICE.md` にライセンス本文を載せる必要があります。
