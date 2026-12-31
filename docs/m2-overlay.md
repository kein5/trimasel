# M2 keyboard overlay: structure, decisions, and checks

Status: M2 work package (Issue #7), 2026-12-01. Authoritative language: English; the Japanese edition follows ([日本語](#日本語)).

## 1. What this package contains

| Path | Role |
|---|---|
| `crates/trimasel-vr` | The `VrBackend` boundary (D16, design Section 4.7): overlays, poses, laser intersection, controller input, and haptics, with no OpenVR or OpenXR type. Also rigid-transform math, software intersection for flat and curved overlays (`OverlayGeometry`, for OpenXR and tests), and `MockVrBackend` for headless tests. No dependencies. |
| `crates/trimasel-openvr` | `OpenVrBackend`, the Windows v1 implementation. Loads `openvr_api` from your SteamVR installation with `libloading` and calls the flat C API through its function tables. Also builds for Linux SteamVR. |
| `crates/trimasel-ui` | The keyboard canvas (D4, D5, D8, D15): layout and hit-testing, the view model, a font-independent display list (`Scene`), the rasterizer over `tiny-skia` and `cosmic-text`, `FontProvider` implementations, sample states, and a small PNG writer. |
| `crates/trimasel-overlay` | The OS-independent overlay core: per-hand laser state (press-lock, hysteresis, repeat), One Euro Filter smoothing, placement modes, settings with atomic writes, the bridge to `ConversionEngine`, and the per-frame loop `OverlayApp` over any `VrBackend`. |
| `crates/trimasel-app` | `trimasel.exe`. Connects to SteamVR, starts the conversion engine in the background, and runs `OverlayApp`. `--render-preview <folder>` writes PNG images of sample keyboard states without VR. |

The UI and overlay crates call no Windows API and see no OpenVR type. Conversion goes only through the `ConversionEngine` trait of M1; the overlay sends key strokes and engine actions and shows the state the engine returns.

## 2. One frame

1. `VrBackend::poll` returns the headset pose, both controllers (aim pose, trigger pull, grip), dashboard visibility, headset activity, and a quit request.
2. While the SteamVR dashboard is open or the headset is in standby, every press is cancelled without firing and the trigger is ignored until it has been released once. If OpenVR cannot read the button state of a controller, that hand counts as disconnected for the frame. If a controller disconnects while the keyboard is open, only the press or grip drag from that hand is cancelled. After reconnecting, release the trigger before pressing another key and release the grip before starting another drag. If tracking of the dragging hand is lost, the drag stops. Release the grip and squeeze it again over the drag bar to resume.
3. The placement mode computes the keyboard pose (Section 3.4).
4. For each hand: a ray along the controller's `-Z` axis (tilted by `ray_pitch_deg`) is intersected with the keyboard (`ComputeOverlayIntersection` on OpenVR). The hit's texture coordinates become a canvas point, which the One Euro Filter smooths and the layout hit-tests. The laser state machine turns hover changes, trigger pulls, and releases into events.
5. Activated keys go to `KeyboardController`, which sends `KeyStroke`s or `EngineAction`s across the `ConversionEngine` boundary. Committed text and keys the engine did not use go to an `OutputSink`. Since 2026-12-09 `trimasel.exe` gives the controller an `EmitterSink` over the M4 `TextEmitter` for Generic mode; in ASTAROT mode the keys go to the M5 server and the sink is not used (Section 8).
6. The canvas is rendered again only when what it shows changed (hover target, press state, composition, candidates, status), then uploaded with `SetOverlayRaw`.
7. Each hand's small pointer overlay is placed on the hit point, and a short beam overlay (0.25 m) follows the controller.

## 3. Behavior

### 3.1 Laser input (design Section 3.3)

- By default, a trigger pull of 0.70 or more presses a key. A reading of 0.40 or less releases it. If the axis reading is nonfinite and the digital trigger is not pressed, OpenVR cancels the press without typing.
- Pressing locks the hovered element. On ordinary keys, the laser can move up to 40% of the key's width or height beyond its edge. Moving farther cancels the press. On either layout, losing the target or leaving the keyboard cancels the press. Release and press again to use another key.
- Only the twelve flick keys measure movement from the press on the 1600 × 800 canvas. Aim smoothing still picks the key. Both ends of the stroke use the raw ray so a quick release counts. Moving at most 28 px on both axes selects the center. A direction needs at least 34 px on one axis and at least 1.25 times the movement on the other.
- An ambiguous stroke or a missing letter shows ×. You can change the selection until release. Moving more than 152 px on either axis cancels the whole press, even if you move back.
- Hover is sticky for 12 px around the hovered element, so the highlight does not flicker on a boundary.
- `Backspace`, `←`, and `→` repeat after 400 ms, then every 70 ms (at most two repeats per frame, so a stalled frame cannot delete a burst). A short press fires once on release. Letter keys never repeat.
- Haptics default to 300 µs when you point at a key and 1500 µs when you press it. Set `haptics.hover_amplitude` or `haptics.press_amplitude` to zero to mute that pulse. OpenVR uses only the duration for positive amplitudes.
- Enable `dismiss_on_outside_click` (off by default) to close the keyboard by pointing outside it and pulling the trigger. If tracking is lost when you pull, the keyboard stays open. Release and pull again after tracking returns.

### 3.2 Keyboard and composition (design Sections 3.4 and 3.5)

- Layout: permanent number row (`1`–`0`, `-`, `BackSpace`), `q`–`p` with `[` `]`, `a`–`l` with `確定 / Enter`, `Shift` with `z`–`m` `,` `.` `?` `!`, and `記号`, `英 / あ`, `Space / 変換`, `←`, `→`, `取消`. The `記号` layer replaces the letter rows with all 32 ASCII symbols and keeps the number row (D5). Symbols are sent as ASCII keys; the engine decides their Japanese form (for example `[` becomes `「` in Mozc).
- `Shift` is one-shot; two presses within 450 ms lock it until the next press.
- While a conversion with a focused segment shows candidates on the unshifted letter layer, digit keys `1`–`7` pick the candidate in that strip slot (marked with a dot on the key). With `Shift` on or on the `記号` layer, the top row types its shown character instead. Otherwise digits type.
- The candidate strip shows up to 7 candidates of the engine's current page. `▼ 他の候補` opens a 3 x 5 grid over the keys with up to 15 candidates of the page.
- Hover-lock: when the candidate list changes without your action (for example after Zenz rescoring) while a laser points at the strip, the grid, or `More`, the list on screen stays still for up to 1.5 s or until the laser leaves. If you release the trigger while the list is still frozen, the keyboard selects the candidate with the same text in the new list; if it is gone, the click only refreshes the list. If the text at the pressed position in the strip or grid changes before you release the trigger, the press is cancelled. Press the candidate you want again.
- `英 / あ` sends `TransliterateHalfAscii` while composing. The two-way override with local learning belongs to M3's decision layer. Since 2026-12-09 the engine behind the keyboard is M3's `ModelessEngine`, which answers this action by switching the word between English and Japanese and learning the choice (Section 8).
- `取消` sends `Revert` and discards the draft.
- The preview dims the last 24 characters before the composition. In Generic mode this includes spaces and printable characters sent directly to the focused window. While nothing is being composed in Generic mode, `Backspace` removes the last character of this text, and `Enter` or an arrow key clears it.

### 3.3 Opening and closing (D6)

- `閉じる ×` hides the keyboard and keeps the composition in the engine; nothing is committed or reverted.
- While the keyboard is closed, a small `あ` button rides on the anchor controller (left by default). After closing the SteamVR dashboard or waking the headset, release the trigger before using this button. Point the other laser at the button and pull the trigger to reopen the keyboard. Holding the trigger after that click does not press a key.
- In play-space mode each opening spawns in front of you. A `下書きを保持中` chip shows that a kept draft is waiting.

### 3.4 Placement (design Sections 3.2 and 3.8)

| Mode | Behavior | Defaults |
|---|---|---|
| Play space (default) | Spawns 0.75 m from your eyes, 20° below eye level, facing you, and stays fixed. | Width 0.62 m, curvature 0.10 (radius about 0.99 m) |
| View (`視線`) | Follows your heading and position smoothly (time constant 0.25 s), ignoring head pitch and roll. | Same as above |
| Hand (`手元`) | Rides above the anchor controller, tilted toward you. | Width 0.36 m, flat |

Each press of `配置` changes the placement mode and tries to save your choice. If the save fails, the new mode still works but may be lost on restart.

TRIMASEL shows this warning at most once per run. If another panel is open, the warning waits until you return to the keyboard. A successful save in the meantime cancels the warning.

Gripping while pointing at the drag bar moves and rotates the keyboard with the controller; in view and hand modes the new offset is kept. Opening the dashboard or entering standby cancels the drag. After returning, release the grip and squeeze it again to start a new drag. `正面に戻す` puts the keyboard back at the default spot in front of you.

To resize, point at the bar and squeeze both grips with the controllers at least 5 cm apart. In hand mode, grab the bar with your free hand first. Then point the anchor controller at the bar and squeeze its grip.

Release either grip to keep the width. The other hand can move the keyboard from that position.

Play space and view share a width of 30 to 150 cm. Hand mode keeps a separate width of 20 to 80 cm. Restarting restores the widths in your settings file.

If the headset or either controller loses tracking, the previous width returns. Opening the dashboard, entering standby, or closing the keyboard also cancels the resize. Release both grips before you try again.

### 3.5 Conversion warm-up (design Section 3.7)

The conversion engine starts on a background thread. Until it is ready, keys go to the M1 `AsciiFallbackEngine` and are committed as typed, and the status shows `日本語変換を起動中…`. The status then shows `日本語変換オン`, or `変換停止中・英字で入力` when Japanese conversion is not available.

After automatic retries run out, **Conversion settings** offers **Restart** even if model settings are unavailable. The keyboard and local protocol share the new server. Both can accept direct input while it starts. Restarting preserves unsaved edits on the settings screen. If the server still fails to start, typing triggers another bounded series of retries.

### 3.6 Settings file

`config.json` in TRIMASEL's data folder (`%LOCALAPPDATA%\trimasel\config.json` on Windows). Fields: `version` (the file format, now 1), `placement` (`mode`, `distance_m`, `below_eye_deg`, `width_m`, `curvature`, `follow_time_s`, `anchor_hand`, `anchored_width_m`), `laser` (thresholds, `cancel_margin`, `hover_margin_px`, smoothing parameters, `ray_pitch_deg`, `dismiss_on_outside_click`), `key_repeat`, `haptics`, `language` (`japanese` or `english`), `font_family`, and `conversion` (`live_conversion`, `zenz`, `feedback_learning`, `delay_ms`, `history`).

- TRIMASEL reads UTF-8 files with or without a byte order mark (BOM) and saves them without a BOM.
- Older and newer files both load. Missing fields take defaults. Fields this version does not know, such as a misspelled name or a setting added in a newer version, are ignored, and a message at startup names them.
- Values are clamped to usable ranges on load and before saving, so a hand-edited file cannot put the keyboard out of reach.
- Each save creates a new temporary file in the same folder. If the name is taken, the save tries another name. It flushes the file to disk and then renames it over `config.json`.
- If the file cannot be read, for example because of a JSON mistake or a non-UTF-8 encoding, defaults are used. If only some values cannot be used, such as a misspelled `mode`, defaults replace those values and the others stay in effect. Either way, the file stays as it is until you change a setting on the keyboard.
- `conversion.history` is `learn` by default (remember and use), but a value that cannot be read counts as `off`, because you may have turned the history off. The same goes when `history` or `conversion` is there twice, and when `conversion` or the whole file cannot be read. A missing `history` still gives the default, and a misspelled name counts as missing. The message at startup says which of the three settings is in effect. The next setting you change on the keyboard saves the `off` as well. To use the history again, choose it in `変換の設定` or correct the file.
- A save writes only the fields this version knows. If the file could not be read in full, has unknown fields, or has a newer `version`, a copy is saved next to it before the change replaces it. The copy is named `config.backup.json` (or `config.backup.1.json` and so on if the name is taken). If the copy cannot be saved, `config.json` is left alone and the change lasts only until you quit. Erasing saved data from the menu deletes the copies too.

## 4. Decisions taken in M2

Issue #7 asked four questions to settle during M2. The table also records two choices the implementation needed.

| Question | Decision in M2 | Reason |
|---|---|---|
| Pointer smoothing and rendering | One Euro Filter on the canvas point (minimum cutoff 2.0 Hz, beta 0.01) and one small pointer overlay per hand on the keyboard surface. The hovered element is highlighted on the canvas. | The pointer moves every frame. A separate overlay moves by transform only, so the 1600 x 800 canvas is uploaded only when its content changes. |
| SteamVR Input action sets vs controller-state polling | Controller-state polling (`IVRSystem::GetControllerState` and device poses) for M2. Two-tier action sets are left for a maintainer decision (Section 7). | Polling needs no action manifest or per-controller binding files, and it reads input without binding the movement sticks, so locomotion keeps working. |
| Windows font folders | Both `%WINDIR%\Fonts` and the per-user folder `%LOCALAPPDATA%\Microsoft\Windows\Fonts`. `font_family` in the settings puts your preferred family first. | Fonts installed "for this user only" live in the per-user folder. |
| Desktop preview | Development only: `trimasel --render-preview <folder>` writes PNG files. No window. | A window could take keyboard focus from the target app in Generic mode and would add a windowing dependency. |
| Texture upload | OpenVR uploads the CPU buffer with `SetOverlayRaw`. Both the mock and OpenVR backends require nonzero dimensions and an RGBA buffer of exactly four bytes per pixel. They reject byte counts that overflow. | Keeps the renderer free of Direct3D and works on Linux SteamVR; the cost is checked in the real-headset test. |
| `openvr_api` source | Loaded from your SteamVR installation (or `TRIMASEL_OPENVR_API`, or next to `trimasel.exe`); not bundled. | No OpenVR binary is redistributed; SteamVR updates the library. |

## 5. Build and test

```bat
cargo test --workspace --locked
```

List the tests available for your target with `cargo test --workspace --locked -- --list`. The following commands exercise the overlay without a headset. The last command runs only the flick input cases in the integration suite.

```bat
cargo test --locked -p trimasel-overlay --test headless_vr --test grip_resize --test integration
cargo test --locked -p trimasel-overlay --test integration -- flick::
```

| Tests | What they check |
|---|---|
| `trimasel-vr` | You can run `cargo test --locked -p trimasel-vr` without a headset. The tests cover direction normalization, poses including inverse transforms halfway through a half turn, and UV round trips on flat and curved surfaces, including edges at shallow curvature. Rays must miss from behind and when overlay dimensions are invalid. Mock backend tests check controller aim and confirm that destroyed handles stay invalid and rejected uploads leave the previous texture intact. |
| `trimasel-ui` unit | Layout: permanent number row, no overlapping keys, every required key, all 32 ASCII symbols on the `記号` layer, hit priority, an open panel taking every hit below the top bar, UV mapping; disabled panel buttons; wrapping indented text; font folders; PNG checksums; pixel coordinate bounds. |
| `trimasel-ui` snapshots | One test compares 14 scene snapshots (idle, hover by both hands, press-locked, multi-segment preedit with the candidate strip, expanded grid, symbol layer, caps lock, kept draft with direct input, warm-up with context, a word on the English side, private typing, the menu, a text panel, a notice) against `tests/snapshots/*.scene.txt`. The fontless raster test compares pixel fingerprints against reference values generated on x86_64. Debug and release builds give the same values. Other tests check key states, candidate text, caret position, word underlines, and repeatable rendering. With system fonts, the suite also checks that the space key label is visible. The laser test checks that opacity scales the gradient and edge alpha without changing RGB. |
| `trimasel-overlay` unit | Laser state machine, repeat deadlines beyond the clock range, One Euro Filter, placement modes and grip drag, settings load, clamp, atomic save, and the copy of a file with unreadable parts or unknown fields, the menu screens, and delivery through a `TextEmitter`. |
| `trimasel-overlay` headless | The full loop over `MockVrBackend` with a scripted engine: dual-hand typing and haptics, cancel on drift, repeat after a stalled frame, placement cycling and saved settings, the copy of an unreadable settings file, grip drag and recenter, close and reopen with the draft kept, outside clicks, dashboard and standby release, a partial trigger pull on resume, held triggers on reconnect, hover-lock, cancelled presses after reordering or opening the grid, candidate selection when an asynchronous delay exceeds the clock range, digit selection, the grid, Shift, Enter pass-through, render-on-change, quit, and warm-up. |
| `trimasel-overlay` grip resize | The `grip_resize` tests cover resizing with two grips, width limits and cancellation on tracking loss or dashboard activation. |
| `trimasel-overlay` integration | The loop over `MockVrBackend` with the real `ModelessEngine`, `SharedEngine`, and `ServerRuntime` (Section 8): word-by-word language choice and `英 / あ` with learning, the preview text and the conversion context after editing keys, delivery failures with send-again and drop, late acceptance after reopening a field, private typing, clearing learning, licenses, erasing saved data, and typing into an application's field over the local protocol. |
| `trimasel-app` | The Zenz model services with a fake downloader, the license sections, erasing saved data, startup font checks, CLI option handling, and the preview images of every menu screen. |
| `trimasel-openvr` | Function-table positions, null entries, the search order for `openvr_api`, tracking matrix conversion, and failed controller reads. |

To run just the UI snapshot tests, use `cargo test --locked -p trimasel-ui --test snapshots`.

Useful variables:

- `TRIMASEL_UPDATE_SNAPSHOTS=1` rewrites the golden files; `TRIMASEL_SNAPSHOT_DIR=<folder>` also writes PNG images of every sample state.
- `TRIMASEL_OPENVR_API=<absolute path>` loads a specific `openvr_api`.
- `TRIMASEL_OPENVR_FLIP_V=0` or `1` overrides the assumed origin of OpenVR's intersection UVs (Section 7).
- `TRIMASEL_MOZC_DIR=<folder>` points to the conversion bundle; by default `trimasel.exe` looks in the `mozc` folder next to it and falls back to direct input when it is absent.

## 6. Pinned versions and licenses (14-day rule, checked on 2026-12-01)

Direct dependencies added in M2:

| Crate | Version | Released | License | Use |
|---|---|---|---|---|
| `tiny-skia` | 0.12.0 | 2026-02-02 | BSD-3-Clause | shape rasterization (`std`, `simd`; no PNG feature) |
| `cosmic-text` | 0.19.0 | 2026-04-22 | MIT OR Apache-2.0 | shaping and glyph rasterization (`std`, `swash`; no Fontconfig feature) |
| `libloading` | 0.9.1 | 2026-11-13 | ISC | loading `openvr_api` |
| `serde` | 1.0.229 | 2026-07-18 | MIT OR Apache-2.0 | settings |
| `serde_json` | 1.0.154 | 2026-10-11 | MIT OR Apache-2.0 | settings, `openvrpaths.vrpath` |

Transitive crates added in M2 (all at least 14 days old on 2026-12-01):

| Crate | Version | Released | License |
|---|---|---|---|
| `arrayref` | 0.3.9 | 2024-09-14 | BSD-2-Clause |
| `arrayvec` | 0.7.8 | 2026-07-02 | MIT OR Apache-2.0 |
| `bitflags` | 2.13.2 | 2026-09-10 | MIT OR Apache-2.0 |
| `bytemuck` | 1.25.2 | 2026-07-19 | Zlib OR Apache-2.0 OR MIT |
| `bytemuck_derive` | 1.12.1 | 2026-09-11 | Zlib OR Apache-2.0 OR MIT |
| `cfg-if` | 1.0.5 | 2026-09-16 | MIT OR Apache-2.0 |
| `core_maths` | 0.1.1 | 2025-02-01 | MIT |
| `font-types` | 0.11.3, 0.12.7 | 2026-04-13, 2026-10-15 | MIT OR Apache-2.0 |
| `fontdb` | 0.23.0 | 2024-10-09 | MIT |
| `harfrust` | 0.5.2 | 2026-03-04 | MIT |
| `itoa` | 1.0.19 | 2026-11-09 | MIT OR Apache-2.0 |
| `libc` | 0.2.191 | 2026-10-16 | MIT OR Apache-2.0 (Linux only) |
| `libm` | 0.2.16 | 2026-01-24 | MIT |
| `linebender_resource_handle` | 0.1.1 | 2025-09-16 | Apache-2.0 OR MIT |
| `log` | 0.4.35 | 2026-10-30 | MIT OR Apache-2.0 |
| `memchr` | 2.8.3 | 2026-07-08 | Unlicense OR MIT |
| `memmap2` | 0.9.12 | 2026-10-21 | MIT OR Apache-2.0 |
| `once_cell` | 1.21.4 | 2026-03-12 | MIT OR Apache-2.0 |
| `rangemap` | 1.8.0 | 2026-08-14 | MIT OR Apache-2.0 |
| `read-fonts` | 0.37.0, 0.41.0 | 2026-01-07, 2026-07-03 | MIT OR Apache-2.0 |
| `rustc-hash` | 2.1.3 | 2026-07-02 | Apache-2.0 OR MIT |
| `self_cell` | 1.3.0 | 2026-07-16 | Apache-2.0 OR GPL-2.0-only |
| `serde_core` | 1.0.229 | 2026-07-18 | MIT OR Apache-2.0 |
| `serde_derive` | 1.0.229 | 2026-07-18 | MIT OR Apache-2.0 (build) |
| `skrifa` | 0.40.0, 0.44.0 | 2026-01-07, 2026-07-04 | MIT OR Apache-2.0 |
| `slotmap` | 1.1.1 | 2025-12-06 | Zlib |
| `smallvec` | 1.16.5 | 2026-11-06 | MIT OR Apache-2.0 |
| `smol_str` | 0.3.7 | 2026-10-20 | MIT OR Apache-2.0 |
| `strict-num` | 0.1.1 | 2023-05-27 | MIT |
| `swash` | 0.2.10 | 2026-07-17 | Apache-2.0 OR MIT |
| `syn` | 3.0.10 | 2026-11-09 | MIT OR Apache-2.0 (build) |
| `sys-locale` | 0.3.2 | 2024-11-01 | MIT OR Apache-2.0 |
| `tiny-skia-path` | 0.12.0 | 2026-02-02 | BSD-3-Clause |
| `tinyvec` | 1.13.3 | 2026-09-13 | Zlib OR Apache-2.0 OR MIT |
| `ttf-parser` | 0.25.1 | 2024-11-29 | MIT OR Apache-2.0 |
| `unicode-bidi` | 0.3.18 | 2024-12-16 | MIT OR Apache-2.0 |
| `unicode-linebreak` | 0.1.5 | 2023-07-25 | Apache-2.0 |
| `unicode-script` | 0.5.9 | 2026-11-02 | MIT OR Apache-2.0 |
| `unicode-segmentation` | 1.13.3 | 2026-06-01 | MIT OR Apache-2.0 |
| `version_check` | 0.9.5 | 2024-07-25 | MIT OR Apache-2.0 (build) |
| `yazi` | 0.2.2 | 2026-11-01 | Apache-2.0 OR MIT |
| `zeno` | 0.3.3 | 2025-05-08 | Apache-2.0 OR MIT |
| `zmij` | 1.0.23 | 2026-07-13 | MIT |

Versions newer than the rule allowed at resolution time were pinned back: `arrayvec` 0.7.9 → 0.7.8, `rangemap` 1.9.0 → 1.8.0, and `smallvec` 1.16.6 → 1.16.5. The M1 pins (`anyhow` 1.0.104, `bytes` 1.12.1) are unchanged.

License handling (every license permits redistribution with TRIMASEL's MIT application):

- Every crate above is listed in `NOTICE.md` Section 2 with the notice of the license TRIMASEL uses, including BSD-3-Clause (`tiny-skia`, `tiny-skia-path`), BSD-2-Clause (`arrayref`), ISC (`libloading`), Zlib (`slotmap`), and Apache-2.0 (`unicode-linebreak`, which has no other option). Build-only crates are listed without notices, as for M1.
- Dual-licensed crates are used under their permissive option: `self_cell` under Apache-2.0 (not GPL-2.0-only), `memchr` under MIT, `bytemuck` and `tinyvec` under MIT.
- OpenVR: `openvr_api` is loaded from your SteamVR installation and is not redistributed. The FFI declarations in `crates/trimasel-openvr/src/ffi.rs` follow `openvr_capi.h` and `openvr.h` of OpenVR SDK v2.15.6 (2026-03-27, BSD-3-Clause); no SDK file is included. Its BSD-3-Clause notice is in `NOTICE.md` Section 7.1 as a precaution.
- Fonts: system fonts are read at run time; none is bundled (D8).

## 7. Verified, not verified, and open items

Verified on the Linux development host (x86_64, Rust 1.100.0) on 2026-12-01:

- `cargo test --workspace`: every test passes, including the 65 new M2 tests.
- `cargo clippy --workspace --all-targets` for `x86_64-unknown-linux-gnu` and `x86_64-pc-windows-msvc`: no findings. The Windows build was type-checked only; it was not linked or run.
- `OpenVrBackend` against a stand-in `libopenvr_api.so` compiled from the v2.15.6 headers (not committed): every function-table position called the intended function, struct sizes matched, and the quit event, pose prediction, UV flip, haptics, and shutdown behaved as written.
- `trimasel` on Linux found the installed SteamVR runtime through `openvrpaths.vrpath`, loaded its `libopenvr_api.so`, and stopped at `Hmd Not Found (108)` because no headset was connected.
- Rendered PNGs of all sample states were reviewed with Noto Sans CJK JP.

The following checks were still open on 2026-12-01 because the test environment lacked a Windows PC with SteamVR and a headset.

- Launch and rendering with SteamVR on Windows, and the unattended SERGULATH runs listed in Issue #7.
- The real-headset check of kanji and kana readability, curvature comfort, and frame time while typing beside a running VR scene.
- Assumptions in `OpenVrBackend` to confirm on a device: intersection UVs use a bottom-left origin (`TRIMASEL_OPENVR_FLIP_V` switches it), `SetOverlayCurvature` bends toward the viewer, `SetOverlayRaw` rows run top to bottom, `GetControllerState` delivers buttons to an overlay application while a game runs, the raw controller pose points where you aim (`ray_pitch_deg` corrects it), and the cost of `SetOverlayRaw` for a 1600 x 800 canvas.
- Windows font rendering (Yu Gothic UI and Meiryo).

Not in M2 (design items left for later work):

- Candidate pages beyond the engine's current page, and thumbstick scrolling (Section 3.4).
- Choosing a segment by pointing at the preview bar, and the segment shrink and extend buttons (Sections 3.4 and 3.5).
- The optional click sound (Section 3.3).
- Summoning by a SteamVR binding, tray, or hotkey (Section 3.1); the wrist button is the only way to reopen.
- Text delivery (M4, M5) and the two-way `英 / あ` override (M3). Both were connected on 2026-12-09 (Section 8).

### 7.1 Repeated uploads on Windows (2026-12-30)

On Windows 11 build 26320.9877 with SteamVR build 27305959 and a virtual headset, the [standalone comparison](../tools/overlay-upload/README.md) updated a 1600 × 800 image. Each mode ran in five separate processes. The waits below are requested delays after each upload.

| Upload | Wait | Uploads per run | Image checks matching on the first read |
|---|---|---|---|
| `SetOverlayRaw` | 65 ms | 201, then `RequestFailed` at 202 in every run | 15 of 15 before the failures |
| `SetOverlayTexture` with one Direct3D 11 texture | 65 ms | 220 | 30 of 30 |
| Same texture path | 12 ms | 1,100 | 61 of 80 |

In all 19 mismatches the first pixel held the preceding update number. After one more 16 ms wait, the whole image matched without resubmission. All five short-wait runs therefore failed the first-read check. The test did not measure what a person would see in a headset. The app still uses `SetOverlayRaw`.

#### Did the whole preceding image come back? (2026-12-31)

When all 1,280,000 pixels changed, five first reads returned the entire preceding image. None of the sampled images mixed old and new pixels. With only the first pixel changing, the rest of the image cannot distinguish the two updates.

The comparison used a virtual headset on Windows 11 Home Insider Preview 26320.9877 with SteamVR build 27305959 and OpenVR 2.15.6 headers. The PC had a Core i7-1255U, a GeForce RTX 3060 Ti (driver 32.0.16.1742) and Iris Xe (32.0.101.7085). SteamVR selected adapter 0.

Each process reused one 1600 × 800 Direct3D 11 texture with `SetOverlayTexture`. After one control run, the two short-wait modes ran alternately in fresh processes. Waits are requested delays after each upload.

| Mode | Wait | Uploads per run | First reads matching | Runs passing every check |
|---|---|---|---|---|
| `texture` | 65 ms | 220 | 6 of 6 | 1 of 1 |
| `texture-fast` (first pixel) | 12 ms | 1,100 | 65 of 80 | 0 of 5 |
| `texture-full` (all pixels) | 12 ms | 1,100 | 75 of 80 | 2 of 5 |

Every upload succeeded. All 20 mismatches cleared on the next read after a 16 ms wait without resubmission. Each affected run still exited with code 1. These checks sample the images returned by SteamVR. What a wearer sees remains unverified.

### 7.2 Scene frame intervals during conversion (2026-12-30)

A separate OpenVR scene submitted the same 512 × 512 Direct3D 11 image to both eyes after each `WaitGetPoses`. It recorded `QueryPerformanceCounter` after the second `Submit` returned. The interval between adjacent readings includes the wait for the next frame. It does not measure GPU rendering time, display latency or the number of frames a headset showed.

- Windows 11 Home Insider Preview build 26320.9877, Core i7-1255U, GeForce RTX 3060 Ti (32.0.16.1742) and Iris Xe (32.0.101.7085). SteamVR build 27305959 selected adapter 0.
- SERGULATH `f925233` with a virtual headset reporting 90 Hz and two virtual controllers. TRIMASEL `8e0207e`, release build, Rust 1.100.1. The keyboard used `SetOverlayRaw`.
- Mozkey 1.4.0, live conversion on, history and feedback learning off. Each run started a new keyboard process with an empty profile and the same verified Zenz v3.2 small Q5_K_M file.

The local test field started with `淹れたてのお茶が`. The controllers took turns typing `atsui`, starting with the left hand. Each trigger stayed down for about 130 ms. The test kept the pointer on the key for another 260 ms after release.

With `0` for off and `1` for on, the four blocks used Zenz settings `0110`, `1001`, `1001`, `0110`. Each keyboard process opened a field twice, with a fresh scene and field client each time. This gave eight first openings and eight reopenings per setting. The two openings shared a conversion server and, when enabled, the same scoring processes.

An idle window lasted five seconds with the keyboard visible. The input window began as the first controller moved to the keys. It ended eight seconds after the last letter was released, before aiming at Enter. Only intervals with both endpoints inside a window counted.

#### Intervals between submissions

All times are in milliseconds. For each of the eight trials in a row, we calculated the median and the 95th and 99th percentiles (nearest rank). The table gives the median of each statistic across trials, the range of the eight p95 values and the single longest interval. Counts cover all eight trials.

| Field | Zenz | Window | Intervals | Median | p95 | p99 | p95 range | Longest |
|---|---|---|---:|---:|---:|---:|---:|---:|
| First | Off | Idle | 2,392 | 16.67 | 18.01 | 18.79 | 17.71–18.22 | 20.59 |
| First | On | Idle | 2,392 | 16.67 | 18.10 | 18.86 | 17.84–18.72 | 22.02 |
| First | Off | Input | 5,752 | 16.68 | 18.32 | 19.93 | 18.20–18.52 | 32.64 |
| First | On | Input | 5,751 | 16.67 | 18.16 | 19.59 | 18.10–18.47 | 28.17 |
| Reopened | Off | Idle | 2,392 | 16.66 | 18.19 | 18.84 | 18.01–18.48 | 21.70 |
| Reopened | On | Idle | 2,391 | 16.66 | 18.12 | 19.21 | 17.90–19.89 | 32.02 |
| Reopened | Off | Input | 5,751 | 16.69 | 18.33 | 20.58 | 18.22–18.43 | 28.64 |
| Reopened | On | Input | 5,750 | 16.68 | 18.07 | 19.23 | 17.96–18.36 | 31.66 |

We paired the first two runs and the last two runs of each block separately. The difference in input p95 (on minus off) ranged from -0.37 to 0.23 ms on first opening and -0.40 to -0.08 ms on reopening. Restricting the window to typing, through the release of `i`, gave median p95 values of 18.86 ms off and 18.58 ms on for first openings, then 19.12 and 18.29 ms for reopenings.

#### Conversion results and limits of the test

All 32 trials committed once without a chat submission. With Zenz off, all 16 results ended in `暑い`. With Zenz on, the preedit changed from `暑い` to `熱い` before commit on 7 of 8 first openings and all 8 reopenings. One first opening kept `暑い`.

The CPU time of `llama-server` increased in all 16 trials with Zenz on. This covers the whole trial and does not identify which correction ran during a given frame. The virtual headset reported 90 Hz, but the scene typically sent images about 16.7 ms apart. Frame indices sometimes repeated. A physical headset and a game under load remain untested.

### 7.3 Two virtual controllers on Windows (2026-12-30)

For [Issue #7](https://github.com/kein5/trimasel/issues/7), the tests used the Windows hardware, SteamVR build, virtual devices and TRIMASEL build in Section 7.2. Each of the three tests used a new keyboard process and a fresh test profile. Zenz, live conversion, history and feedback learning were off. No VR scene was running.

Build the [test client](../crates/trimasel-protocol-tools/src/bin/trimasel-protocol-client.rs) with `cargo build --locked --release -p trimasel-protocol-tools --bin trimasel-protocol-client`. Start TRIMASEL and run this command from the client's directory to open an empty local field.

```powershell
.\trimasel-protocol-client.exe demo --field m2-synthetic --name m2-local-check --timeout 120 --close-after 1
```

Start each test by typing `a` with the left hand on QWERTY. Check that the first `composition_update` contains `あ` with the cursor at 1. Finish with Enter. Each test produced one accepted insertion with `submit_field` set to `false`.

#### Cancelling a press, repeating keys and restoring a draft

Hold the trigger on `q`, move to `r`, return to `q` and release. Try each hand. Neither press changed the text or cursor.

Type nine more `a` characters, alternating hands. Hold Left, Right and Backspace in turn for 710 ms each. Check for repeated single steps.

In this run, each hold produced five updates. The cursor moved from 10 to 5, back to 10 and then to 5. Five `あ` characters remained.

Dismiss the keyboard. The client received `has_draft: true` without a commit. Run the same command again while keeping TRIMASEL open. The new connection received the five characters and cursor position 5 before the next key press. Enter inserted them once.

#### Moving and recentering

Use the right grip on the drag bar to move the keyboard 11.5 cm to the right. Press **Recenter** with the left hand. The keyboard returned to its starting position.

Use **Place** to switch to view mode. The initial position remained the same. The headset stayed still.

Switch to hand mode. Raising the left controller 8.5 cm raised the keyboard by the same amount.

Switching to play space restored the width from 36 cm to 62 cm. Lowering the hand left the keyboard in place. Recentering restored its starting position. Type `a` again and confirm `ああ`.

#### Releasing a trigger across a dashboard change

- Hold `q` with the left hand. Open the SteamVR dashboard with the right system button. Point the left ray away from the panel and release while the dashboard is visible. Check whether it has already closed before pressing the system button again.
- Keep the right trigger down on `q` while the left system button opens and closes the dashboard. Release on `q` after the dashboard closes.

Both releases left the original `あ` and cursor position 1 unchanged. The next `a` registered, and Enter inserted `ああ`.

#### Scope of the checks

Each test completed once. We excluded three interrupted attempts.

The test required an optional field on one attempt and failed to encode a log message on another. In the third, the test expected the dashboard to stay open after a release outside it.

Reading kanji and kana in a headset, comfort on the curved keyboard and stutter while typing alongside a VR scene still need a physical headset.

## 8. Connections added on 2026-12-09

On 2026-12-09 the keyboard was connected to the M3 to M6 crates. Design Section 3.9 describes the screens and design Section 4.1 the wiring. This section lists what changed in the M2 crates.

| Crate | Change |
|---|---|
| `trimasel-ui` | A panel that covers the keyboard below the top bar (`PanelView`: title, note, wrapped text or six large buttons, and a row of up to five buttons), the `メニュー` button in the top bar, the status and hint of private typing, and the `英 / あ` key showing which side the word being typed is on. |
| `trimasel-overlay` | `Menu` (the menu and its screens, behind the `MenuServices` trait). `EmitterSink` (an `OutputSink` over any `TextEmitter`). Delivery errors on `OutputSink` (`DeliveryError::Blocked` with the text that was not sent) and the notice that offers to send again or to drop. The private-typing switch (`ModelessControl`). The ASTAROT path: `KeyboardController::attach_host` takes the `HostHandle` and the `HostEvent` receiver of a `ServerRuntime`; while an application's field is open, keys go to the server and its events update the keyboard. |
| `trimasel-app` | Builds the `SharedEngine`, one `ModelessEngine` for the keyboard and one for the server, the Generic sink (`Win32SendInputEmitter` on Windows), the `ServerRuntime`, and `AppServices` (the Zenz model, the licenses, and erasing saved data). `--render-preview` also writes every menu screen (`screen-*.png`). |

Behavior:

- A build for an OS other than Windows has no Generic delivery adapter. Committed text is shown on the keyboard only, and a line on standard error says so at startup.
- An `open_keyboard` request shows a closed keyboard. When that session ends, the keyboard hides again if the request had opened it.
- In ASTAROT mode the keyboard shows the server's composition. The first state the server reports within 1 s of a key press is shown at once; other updates take the hover-lock path of Section 3.2.
- `閉じる ×` during an ASTAROT session ends the session with `user_dismissed`; the server keeps the draft (D6).
- If the protocol endpoint cannot be opened, for example because another program owns it, TRIMASEL prints the reason and runs in Generic mode only.

The 2026-12-09 integration tests ran on Linux (x86_64, Rust 1.100.0) with a fake conversion server, `MockVrBackend`, a scripted `TextEmitter`, and a real protocol connection over a Unix socket. They did not cover Windows with SteamVR.

## 9. Trigger input in a test scene

On 2026-12-30 a single trigger pull operated a switch behind a letter key. Releasing the trigger typed the letter.

The result was the same on TRIMASEL `7f3f6bc` and `05b177e`. Both builds ran on Windows 11 with SteamVR build 27305959, a virtual headset, two virtual controllers and a local test scene without graphics. Input in VRChat and on physical controllers remains unverified.

1. Use a local field that accepts ASCII without submitting it. Close the dashboard. Check that the test scene has SteamVR scene focus and can read input throughout the trial.

2. In the scene, read the trigger through `IVRSystem::GetControllerState`. Toggle a switch when the trigger changes from released to pressed while the ray intersects it. Place one switch 16 cm behind A, another 16 cm behind K and a third outside the keyboard. Keep all three fixed.

3. Use the left hand for A and the right for K. Check both the overlay intersection and the highlighted key. With each hand, compare the switch state with the text received in the field.

| Action | Switch | Field |
|---|---|---|
| Point at the key without pulling, or pull while pointing at empty space | Unchanged | Unchanged |
| Pull and release over the outside switch | Toggles once | Unchanged |
| Pull over the letter and hold | Toggles once | Unchanged |
| Release over the same letter | No further change | One letter |
| Pull over the letter, move off the keyboard and release | Toggles once on pull | Unchanged |
| Pull over the letter, disconnect and reconnect with the trigger released | Toggles once on pull | Unchanged |
| Move the keyboard clear of the switches with the grip, then press and release the same letter | Unchanged | One letter |

Moving the keyboard worked here because the scene checked where the ray pointed. A game that acts on every trigger pull can still respond wherever you put the keyboard.

---

# 日本語

状態: M2（Issue #7）の作業単位、2026-12-01。英語版を正本とします。

## 1. この作業単位に含まれるもの

| パス | 役割 |
|---|---|
| `crates/trimasel-vr` | `VrBackend` 境界（D16、設計書 4.7節）。オーバーレイ、姿勢、レーザーの交点、コントローラー入力、触覚振動を、OpenVR や OpenXR の型を出さずに扱います。剛体変換の計算、平面と湾曲面のソフトウェア交差判定（`OverlayGeometry`。OpenXR と試験向け）、ヘッドレス試験用の `MockVrBackend` も含みます。依存クレートなし。 |
| `crates/trimasel-openvr` | Windows v1 の実装 `OpenVrBackend`。お使いの SteamVR から `openvr_api` を `libloading` で読み込み、フラット C API を関数テーブル経由で呼びます。Linux の SteamVR 向けにもビルドできます。 |
| `crates/trimasel-ui` | キーボードのキャンバス（D4、D5、D8、D15）。配列と当たり判定、表示モデル、フォントに依存しない表示リスト（`Scene`）、`tiny-skia` と `cosmic-text` の上のラスタライザ、`FontProvider` の実装、見本の状態、小さな PNG 書き出し。 |
| `crates/trimasel-overlay` | OS に依存しないオーバーレイ中核。手ごとのレーザー状態（押下ロック、ヒステリシス、リピート）、One Euro Filter による平滑化、配置モード、原子的に書き込む設定、`ConversionEngine` への橋渡し、任意の `VrBackend` 上で動くフレーム処理 `OverlayApp`。 |
| `crates/trimasel-app` | `trimasel.exe`。SteamVR に接続し、変換エンジンを裏で起動して `OverlayApp` を動かします。`--render-preview <フォルダー>` は VR なしで見本状態の PNG を書き出します。 |

UI とオーバーレイのクレートは Windows API を呼ばず、OpenVR の型も扱いません。変換は M1 の `ConversionEngine` トレイトだけを通します。オーバーレイはキー入力とエンジン操作を送り、エンジンが返した状態を表示するだけです。

## 2. 1フレームの流れ

1. `VrBackend::poll` が、ヘッドセットの姿勢、両手のコントローラー（照準の姿勢、トリガーの引き量、グリップ）、ダッシュボードの表示状態、ヘッドセットの活動状態、終了要求を返します。
2. SteamVR ダッシュボードの表示中やヘッドセットのスタンバイ中は、押下中のキーを発火させずに取り消し、トリガーを一度離すまで入力を受け付けません。OpenVR がボタン状態を取得できない場合、そのフレームでは該当する手のコントローラーを未接続として扱います。キーボードの表示中にコントローラーの接続が切れると、その手のキー押下やグリップによる移動だけを取り消します。再接続後は次のキーを押す前にトリガーを、再び移動する前にグリップを一度離してください。移動中の手の追跡が途切れると、ドラッグを取り消します。再び移動するには、グリップを一度離し、移動バーを指して握り直してください。
3. 配置モードがキーボードの姿勢を決めます（3.4節）。
4. 手ごとに、コントローラーの `-Z` 軸方向（`ray_pitch_deg` で傾けられます）のレイとキーボードの交点を求めます（OpenVR では `ComputeOverlayIntersection`）。交点のテクスチャ座標をキャンバス上の点に直し、One Euro Filter で平滑化してから当たり判定にかけます。レーザーの状態機械が、ホバーの変化、トリガーの引き、離しをイベントに変えます。
5. 発火したキーは `KeyboardController` へ渡り、`ConversionEngine` 境界越しに `KeyStroke` か `EngineAction` として送られます。確定した文字と、エンジンが使わなかったキーは `OutputSink` へ渡ります。2026-12-09 以降、`trimasel.exe` は汎用モード用に、M4 の `TextEmitter` へ送る `EmitterSink` をコントローラーに渡します。ASTAROT モードではキーを M5 のサーバーへ送り、`OutputSink` は使いません（8節）。
6. キャンバスは、表示内容（ホバー先、押下状態、変換中文字列、候補、状態表示）が変わったときだけ描き直し、`SetOverlayRaw` で送ります。
7. 手ごとの小さなポインター用オーバーレイを交点に置き、短いレーザー（0.25 m）をコントローラーに追従させます。

## 3. 動作

### 3.1 レーザー入力（設計書 3.3節）

- 既定ではトリガーを 0.70 以上引くとキーを押し、0.40 以下に戻すと離します。軸の値が非有限でデジタルボタンの押下も確認できない場合、OpenVR では入力せずに押下を取り消します。
- 押した時点で指していたキーを固定します。通常のキーでは幅か高さの40%を超えて外に出ると操作を取り消します。どの配列でもキーが使えなくなったときやキーボードから外れたときは取り消します。別のキーを使うにはいったん離して押し直してください。
- フリック面の12キーだけは1600 × 800の画面で押した位置からの移動量を測ります。キーを選ぶときは手ぶれ補正を使えます。素早く離しても動きを捉えられるように、移動量は始点も終点も補正前の光線から求めます。
- 縦横とも28 px以内なら中央を選びます。縦か横に34 px以上動かし、もう片方の移動量の1.25倍以上になるとその方向を選びます。
- 方向が曖昧なときや文字がないときは「×」を表示します。離すまでは選び直せます。縦か横に152 pxを超えて動かすと、元の位置に戻しても操作は取り消されます。
- ホバーは要素の周囲 12 px まで維持するので、境界で強調表示がちらつきません。
- `Backspace`、`←`、`→` は 400 ms 後から 70 ms ごとにリピートします（1フレームに最大2回。フレームが詰まっても一気に削除しません）。短い押下は離したときに1回だけ発火します。文字キーはリピートしません。
- 振動の既定値はキーを指したときが 300 µs、押したときが 1500 µs です。`haptics.hover_amplitude` または `haptics.press_amplitude` を 0 にすると、該当する振動をオフにできます。OpenVR では正の値を指定しても振動時間だけが反映されます。
- `dismiss_on_outside_click`（既定は無効）を有効にすると、キーボードの外を指してトリガーを引くだけで閉じられます。追跡が途切れた状態で引いても閉じません。追跡が戻ってからトリガーを引き直してください。

### 3.2 キーボードと変換中文字列（設計書 3.4節、3.5節）

- 配列: 常設の数字行（`1`〜`0`、`-`、`BackSpace`）、`q`〜`p` と `[` `]`、`a`〜`l` と `確定 / Enter`、`Shift` と `z`〜`m` `,` `.` `?` `!`、そして `記号`、`英 / あ`、`Space / 変換`、`←`、`→`、`取消`。`記号` レイヤーは文字の行を ASCII 記号32種に置き換え、数字行は残します（D5）。記号は ASCII のキーとして送り、日本語での形はエンジンが決めます（例: Mozc では `[` が `「` になります）。
- `Shift` は1回だけ有効です。450 ms 以内に2回押すと、次に押すまで固定されます。
- 文節に焦点がある変換で候補が出ていて、文字レイヤーで `Shift` がオフの間は、数字キー `1`〜`7` が候補バーの同じ番号の候補を選びます（キーに点で印が付きます）。`Shift` がオンのときや `記号` レイヤーでは、最上段のキーは表示どおりの文字を入力します。それ以外でも数字を入力します。
- 候補バーにはエンジンの現在のページから最大7件を表示します。`▼ 他の候補` でキーの上に 3 x 5 のグリッドを開き、そのページの最大15件を表示します。
- ホバーロック: レーザーが候補バー、グリッド、`他の候補` を指している間に、操作なしで候補が変わった場合（Zenz の再評価など）、画面上の候補を最大 1.5 秒、またはレーザーが離れるまで動かしません。表示が固定されている間にトリガーを離すと、新しい候補一覧から同じ文字列の候補を選びます。見つからない場合は一覧を更新するだけです。候補欄や一覧で候補を押している間に、その位置の文字が変わると操作は取り消されます。最新の表示を確認して、入力したい候補を押し直してください。
- `英 / あ` は変換中に `TransliterateHalfAscii` を送ります。学習付きの双方向の切り替えは M3 の判定層の担当です。2026-12-09 以降、キーボードの後ろにあるエンジンは M3 の `ModelessEngine` で、この操作を受けると語を英語と日本語の間で切り替え、選択を学習します（8節）。
- `取消` は `Revert` を送り、下書きを捨てます。
- プレビューでは変換中文字列の前に直近の最大24文字を薄く表示します。汎用モードでは、入力先に直接送った空白や文字も含みます。汎用モードで変換中文字列がないときは、`Backspace` を送ると末尾の1文字が消え、`Enter` か矢印キーを送ると全部消えます。

### 3.3 開く・閉じる（D6）

- `閉じる ×` はキーボードを隠し、変換中文字列をエンジン内に残します。確定も取り消しもしません。
- 閉じている間は、基準のコントローラー（既定は左手）に小さな `あ` ボタンが付きます。SteamVR ダッシュボードを閉じた後やヘッドセットのスタンバイから復帰した後は、トリガーを一度離してください。もう片方のレーザーでボタンを指してトリガーを引くとキーボードが再び開きます。そのときに引いたままのトリガーでキーが押されることはありません。
- 空間固定モードでは、開くたびに正面に現れます。保持した下書きがあるときは `下書きを保持中` の表示が出ます。

### 3.4 配置（設計書 3.2節、3.8節）

| モード | 動作 | 既定値 |
|---|---|---|
| 空間固定（既定） | 目から 0.75 m、目の高さより 20° 下に、こちらを向いて現れ、その場に留まります。 | 幅 0.62 m、湾曲 0.10（半径 約 0.99 m） |
| 視線（`視線`） | 頭の向きと位置に滑らかに追従します（時定数 0.25 秒）。頭の上下の傾きと左右の傾きは無視します。 | 上と同じ |
| 手元（`手元`） | 基準のコントローラーの上に、こちらへ傾けて付きます。 | 幅 0.36 m、平面 |

`配置` ボタンを押すたびにモードが切り替わり、TRIMASELが設定の保存を試みます。保存に失敗しても選んだモードは使えますが、再起動すると元に戻ることがあります。

配置の保存に失敗したときのお知らせは、起動ごとに一度だけです。別の画面を開いているときは、キーボードに戻ってからお知らせします。それまでに保存できれば、お知らせは表示しません。

移動バーを指してグリップを握ると、コントローラーと一緒にキーボードを移動・回転できます。視線モードと手元モードでは新しい位置関係を保ちます。ダッシュボードを開いたときやスタンバイに入ったときは移動を中断します。復帰後に移動を再開するには、グリップをいったん離して握り直してください。`正面に戻す` はキーボードを正面の既定位置へ戻します。

拡縮を始めるにはコントローラー同士を5 cm以上離し、移動バーを指して両手のグリップを握ります。手元モードでは先に空いている手でバーをつかんでください。次に基準のコントローラーでバーを指してグリップを握ります。

片方のグリップを離すと表示中の幅を保ちます。もう一方の手でその位置から移動できます。

空間固定と視線モードの幅は共通で30〜150 cmです。手元モードでは別に20〜80 cmの範囲で調整できます。アプリを起動し直すと設定ファイルの幅に戻ります。

ヘッドセットか片方のコントローラーの追跡が途切れると元の幅に戻ります。ダッシュボードを開いたときやスタンバイに入ったとき、キーボードを閉じたときも拡縮を取り消します。再開する前に両手のグリップを離してください。

### 3.5 変換の起動待ち（設計書 3.7節）

変換エンジンは別スレッドで起動します。準備ができるまでは、キーを M1 の `AsciiFallbackEngine` へ送り、打ったとおりに確定します。状態表示は `日本語変換を起動中…` です。準備ができると `日本語変換オン`、日本語変換が使えないときは `変換停止中・英字で入力` を表示します。

自動再起動を打ち切ると、モデルの設定が使えない場合でも「変換の設定」に「変換を再起動」が出ます。キーボードとローカルプロトコルが共有するサーバーの起動中も、どちらからでも直接入力が可能です。設定画面で変更中の内容はそのまま残ります。

手動でも起動できなかった場合は、入力に合わせて再び回数を限って自動再起動を試みます。

### 3.6 設定ファイル

TRIMASEL のデータフォルダーの `config.json`（Windows では `%LOCALAPPDATA%\trimasel\config.json`）です。項目: `version`（ファイル形式の番号で、いまは1）、`placement`（`mode`、`distance_m`、`below_eye_deg`、`width_m`、`curvature`、`follow_time_s`、`anchor_hand`、`anchored_width_m`）、`laser`（しきい値、`cancel_margin`、`hover_margin_px`、平滑化の係数、`ray_pitch_deg`、`dismiss_on_outside_click`）、`key_repeat`、`haptics`、`language`（`japanese` または `english`）、`font_family`、`conversion`（`live_conversion`、`zenz`、`feedback_learning`、`delay_ms`、`history`）。

- UTF-8 のファイルは先頭のバイト順マーク（BOM）の有無にかかわらず読み込めます。保存時は BOM を付けません。
- 古い版のファイルも新しい版のファイルも読めます。欠けている項目は既定値になります。名前の綴り間違いや新しい版で増えた設定のように、お使いの版が知らない項目は無視し、起動時のメッセージに名前を出します。
- 読み込み時と保存前に設定値を使える範囲に補正します。手で編集したファイルでも、キーボードが手の届かない位置に行くことはありません。
- 保存のたびに同じフォルダーに一時ファイルを作ります。同名のファイルがあれば別の名前を試します。ディスクに書き込んでから、名前を変えて `config.json` を置き換えます。
- JSON の書き間違いや UTF-8 以外の文字コードなどで読めないファイルがあるときは、既定値を使います。`mode` の綴り間違いのように一部の値だけが使えないときは、その値だけを既定値にし、ほかの値はそのまま使います。どちらの場合も、キーボード上で設定を変えるまでファイルはそのまま残ります。
- `conversion.history` の既定値は `learn`（覚えて使う）ですが、値が読めないときは `off` とみなします。履歴を使わない設定にしていたかもしれないためです。`history` か `conversion` が2つあるときと、`conversion` かファイル全体が読めないときも同じです。`history` がないだけなら既定値になります。名前の綴りを間違えたときも、ないものとして扱います。3つの設定のどれで動いているかは起動時のメッセージに出ます。次にキーボード上で設定を変えると、`off` も一緒に保存されます。もう一度履歴を使うには、`変換の設定` で選び直すかファイルを直します。
- 保存で書き込むのは、お使いの版が知っている項目だけです。読めない部分や知らない項目があるファイルと、`version` が新しいファイルは、置き換える前に同じフォルダーへ `config.backup.json` という名前でコピーを残します。同名のファイルがあれば `config.backup.1.json` のように番号を付けます。コピーを保存できないときは `config.json` を書き換えず、変更は終了するまでの間だけ有効です。メニューから保存データを消すと、コピーも消えます。

## 4. M2 で決めたこと

Issue #7 で M2 中に確認するとされた4項目と、実装に必要だった2項目の判断です。

| 項目 | M2 での判断 | 理由 |
|---|---|---|
| ポインターの平滑化と描画 | キャンバス上の点に One Euro Filter（最小カットオフ 2.0 Hz、beta 0.01）をかけ、手ごとの小さなポインター用オーバーレイをキーボード面に置きます。ホバー中の要素はキャンバス上で強調します。 | ポインターは毎フレーム動きます。別のオーバーレイなら姿勢の更新だけで動かせるため、1600 x 800 のキャンバスは内容が変わったときだけ送れば済みます。 |
| SteamVR Input のアクションセットかコントローラー状態の取得か | M2 はコントローラー状態の取得（`IVRSystem::GetControllerState` とデバイス姿勢）。2段階のアクションセットは保守担当者の判断待ちです（7節）。 | アクションマニフェストやコントローラーごとの割り当てファイルが要りません。移動用スティックを割り当てずに入力を読めるので、VR 内の移動も妨げません。 |
| Windows のフォントの探索先 | `%WINDIR%\Fonts` と利用者別の `%LOCALAPPDATA%\Microsoft\Windows\Fonts` の両方。設定の `font_family` で好みのフォントを最優先にできます。 | 「このユーザーのみ」にインストールしたフォントは利用者別のフォルダーに入ります。 |
| デスクトッププレビュー | 開発用のみ。`trimasel --render-preview <フォルダー>` で PNG を書き出します。ウィンドウは作りません。 | ウィンドウがあると汎用モードで入力先アプリのキーボードフォーカスを奪うおそれがあり、ウィンドウ用の依存も増えます。 |
| テクスチャの送り方 | OpenVR は CPU のバッファを `SetOverlayRaw` で送ります。模擬環境と OpenVR の両方で幅と高さが正で、RGBA バッファが1画素あたり正確に4バイトあることを確認し、バイト数が桁あふれする場合は拒否します。 | 描画側に Direct3D を持ち込まずに済み、Linux の SteamVR でも動きます。負荷は実機確認で調べます。 |
| `openvr_api` の入手元 | お使いの SteamVR から読み込みます（`TRIMASEL_OPENVR_API` か `trimasel.exe` と同じフォルダーにあればそれを使います）。同梱しません。 | OpenVR のバイナリを再配布せずに済み、ライブラリは SteamVR の更新で新しくなります。 |

## 5. ビルドと試験

```bat
cargo test --workspace --locked
```

現在の環境での試験一覧は `cargo test --workspace --locked -- --list` で確認できます。

次のコマンドにヘッドセットは不要です。2行目は結合試験のうちフリック入力だけを試す場合に使います。

```bat
cargo test --locked -p trimasel-overlay --test headless_vr --test grip_resize --test integration
cargo test --locked -p trimasel-overlay --test integration -- flick::
```

| 試験 | 確かめること |
|---|---|
| `trimasel-vr` | `cargo test --locked -p trimasel-vr` はヘッドセットなしで実行できます。方向ベクトルの正規化、姿勢の計算（180度回転の中間点での逆変換を含む）、平面と湾曲面での UV 座標の往復を検証します。曲率が小さい場合の端も対象です。裏側からのレーザーや寸法が不正なオーバーレイでは、交点が返らないことを確認します。モックバックエンドではコントローラーの照準、破棄したハンドルが無効なままであること、アップロードを拒否しても前のテクスチャが残ることを検証します。 |
| `trimasel-ui` 単体 | 配列（常設の数字行、キーの重なりなし、必須キーの存在、`記号` レイヤーに ASCII 記号32種、当たり判定の優先順位、開いたパネルが上部バーより下の当たりをすべて受けること、UV 変換）、押せないパネルのボタン、字下げした文章の折り返し、フォントの探索先、PNG のチェックサム、画素座標の範囲チェック。 |
| `trimasel-ui` スナップショット | 1件のテストで14状態（待機、両手のホバー、押下ロック、複数文節の変換中文字列と候補バー、展開グリッド、記号レイヤー、Shift 固定、直接入力中の保持した下書き、文脈付きの起動待ち、英語側の語、プライベート入力、メニュー、文章のパネル、通知）の表示リストを `tests/snapshots/*.scene.txt` と比較します。フォントなしの描画結果の指紋を x86_64 で作成した基準値と照合します。debug と release のビルドで同じ値になります。キーの状態、候補の文字、カーソル位置、語の下線も確認します。繰り返し描画した結果が一致することを確認します。システムフォントがある場合は、スペースキーの文字が描かれることも確認します。レーザーのテストでは、不透明度に応じてグラデーションと両端のアルファ値が変わり、RGB 値が変わらないことを確認します。 |
| `trimasel-overlay` 単体 | レーザーの状態機械、時計で表せる範囲を超えるリピート時刻、One Euro Filter、配置モードとグリップ移動、設定の読み込み・丸め・原子的な保存、読めない部分や知らない項目がある設定ファイルのコピー、メニューの各画面、`TextEmitter` への送出。 |
| `trimasel-overlay` ヘッドレス | `MockVrBackend` と台本どおりに動くエンジンで、全体の流れを確かめます。両手の入力と触覚振動、ずれによる取り消し、フレーム停止後のリピート、配置モードの切り替えと設定の保存、読めない設定ファイルのコピー、グリップ移動と正面復帰、下書きを残した閉じる・再表示、領域外の押下、ダッシュボードとスタンバイでの解除、復帰時のトリガーの半押し、トリガーを引いたままの再接続、ホバーロック、並べ替えや一覧への切り替えに伴う押下の取り消し、非同期更新の時刻が時計の範囲を超えた場合の候補選択、数字キーでの候補選択、グリッド、Shift、Enter の素通し、変化時だけの再描画、終了、起動待ち。 |
| `trimasel-overlay` 拡縮 | `grip_resize` では両手での拡縮と幅の上限・下限を確認します。追跡が途切れたときやダッシュボードを開いたときに拡縮を取り消す動作も試します。 |
| `trimasel-overlay` 結合 | `MockVrBackend` の上で、実際の `ModelessEngine`、`SharedEngine`、`ServerRuntime` を使って全体の流れを確かめます（8節）。語ごとの言語の判定と学習付きの `英 / あ`、編集キーを送った後のプレビューの文字と変換の文脈、送出の失敗と送り直し・破棄、入力欄の再表示後に届く承認、プライベート入力、学習の消去、ライセンス、保存データの削除、ローカルプロトコル経由でのアプリの入力欄への入力。 |
| `trimasel-app` | 模擬のダウンローダーを使った Zenz モデルの機能、ライセンスの項目、保存データの削除、起動時のフォント確認、CLI オプションの処理、メニュー全画面のプレビュー画像。 |
| `trimasel-openvr` | 関数テーブルの位置、空の項目、`openvr_api` の探索順、追跡行列の変換、コントローラー状態の取得失敗。 |

UI のスナップショットテストだけを実行するには、`cargo test --locked -p trimasel-ui --test snapshots` を使います。

便利な環境変数:

- `TRIMASEL_UPDATE_SNAPSHOTS=1` で比較用ファイルを書き直します。`TRIMASEL_SNAPSHOT_DIR=<フォルダー>` を付けると、見本状態の PNG も書き出します。
- `TRIMASEL_OPENVR_API=<絶対パス>` で特定の `openvr_api` を読み込みます。
- `TRIMASEL_OPENVR_FLIP_V=0` または `1` で、OpenVR の交点 UV の原点の想定を上書きします（7節）。
- `TRIMASEL_MOZC_DIR=<フォルダー>` で変換バンドルの場所を指定します。既定では `trimasel.exe` と同じ場所の `mozc` フォルダーを探し、なければ直接入力になります。

## 6. 固定した版とライセンス（14日ルール、2026-12-01 に確認）

M2 で追加した直接の依存:

| クレート | 版 | 公開日 | ライセンス | 用途 |
|---|---|---|---|---|
| `tiny-skia` | 0.12.0 | 2026-02-02 | BSD-3-Clause | 図形の描画（`std`、`simd`。PNG 機能は使わない） |
| `cosmic-text` | 0.19.0 | 2026-04-22 | MIT OR Apache-2.0 | 文字の整形とグリフ描画（`std`、`swash`。Fontconfig 機能は使わない） |
| `libloading` | 0.9.1 | 2026-11-13 | ISC | `openvr_api` の読み込み |
| `serde` | 1.0.229 | 2026-07-18 | MIT OR Apache-2.0 | 設定 |
| `serde_json` | 1.0.154 | 2026-10-11 | MIT OR Apache-2.0 | 設定、`openvrpaths.vrpath` |

M2 で追加した推移的な依存（2026-12-01 の時点ですべて公開から14日以上）:

| クレート | 版 | 公開日 | ライセンス |
|---|---|---|---|
| `arrayref` | 0.3.9 | 2024-09-14 | BSD-2-Clause |
| `arrayvec` | 0.7.8 | 2026-07-02 | MIT OR Apache-2.0 |
| `bitflags` | 2.13.2 | 2026-09-10 | MIT OR Apache-2.0 |
| `bytemuck` | 1.25.2 | 2026-07-19 | Zlib OR Apache-2.0 OR MIT |
| `bytemuck_derive` | 1.12.1 | 2026-09-11 | Zlib OR Apache-2.0 OR MIT |
| `cfg-if` | 1.0.5 | 2026-09-16 | MIT OR Apache-2.0 |
| `core_maths` | 0.1.1 | 2025-02-01 | MIT |
| `font-types` | 0.11.3, 0.12.7 | 2026-04-13, 2026-10-15 | MIT OR Apache-2.0 |
| `fontdb` | 0.23.0 | 2024-10-09 | MIT |
| `harfrust` | 0.5.2 | 2026-03-04 | MIT |
| `itoa` | 1.0.19 | 2026-11-09 | MIT OR Apache-2.0 |
| `libc` | 0.2.191 | 2026-10-16 | MIT OR Apache-2.0 （Linux のみ） |
| `libm` | 0.2.16 | 2026-01-24 | MIT |
| `linebender_resource_handle` | 0.1.1 | 2025-09-16 | Apache-2.0 OR MIT |
| `log` | 0.4.35 | 2026-10-30 | MIT OR Apache-2.0 |
| `memchr` | 2.8.3 | 2026-07-08 | Unlicense OR MIT |
| `memmap2` | 0.9.12 | 2026-10-21 | MIT OR Apache-2.0 |
| `once_cell` | 1.21.4 | 2026-03-12 | MIT OR Apache-2.0 |
| `rangemap` | 1.8.0 | 2026-08-14 | MIT OR Apache-2.0 |
| `read-fonts` | 0.37.0, 0.41.0 | 2026-01-07, 2026-07-03 | MIT OR Apache-2.0 |
| `rustc-hash` | 2.1.3 | 2026-07-02 | Apache-2.0 OR MIT |
| `self_cell` | 1.3.0 | 2026-07-16 | Apache-2.0 OR GPL-2.0-only |
| `serde_core` | 1.0.229 | 2026-07-18 | MIT OR Apache-2.0 |
| `serde_derive` | 1.0.229 | 2026-07-18 | MIT OR Apache-2.0 （ビルド時のみ） |
| `skrifa` | 0.40.0, 0.44.0 | 2026-01-07, 2026-07-04 | MIT OR Apache-2.0 |
| `slotmap` | 1.1.1 | 2025-12-06 | Zlib |
| `smallvec` | 1.16.5 | 2026-11-06 | MIT OR Apache-2.0 |
| `smol_str` | 0.3.7 | 2026-10-20 | MIT OR Apache-2.0 |
| `strict-num` | 0.1.1 | 2023-05-27 | MIT |
| `swash` | 0.2.10 | 2026-07-17 | Apache-2.0 OR MIT |
| `syn` | 3.0.10 | 2026-11-09 | MIT OR Apache-2.0 （ビルド時のみ） |
| `sys-locale` | 0.3.2 | 2024-11-01 | MIT OR Apache-2.0 |
| `tiny-skia-path` | 0.12.0 | 2026-02-02 | BSD-3-Clause |
| `tinyvec` | 1.13.3 | 2026-09-13 | Zlib OR Apache-2.0 OR MIT |
| `ttf-parser` | 0.25.1 | 2024-11-29 | MIT OR Apache-2.0 |
| `unicode-bidi` | 0.3.18 | 2024-12-16 | MIT OR Apache-2.0 |
| `unicode-linebreak` | 0.1.5 | 2023-07-25 | Apache-2.0 |
| `unicode-script` | 0.5.9 | 2026-11-02 | MIT OR Apache-2.0 |
| `unicode-segmentation` | 1.13.3 | 2026-06-01 | MIT OR Apache-2.0 |
| `version_check` | 0.9.5 | 2024-07-25 | MIT OR Apache-2.0 （ビルド時のみ） |
| `yazi` | 0.2.2 | 2026-11-01 | Apache-2.0 OR MIT |
| `zeno` | 0.3.3 | 2025-05-08 | Apache-2.0 OR MIT |
| `zmij` | 1.0.23 | 2026-07-13 | MIT |

依存関係を解決した時点で14日ルールより新しかった版は、古い版に固定し直しました: `arrayvec` 0.7.9 → 0.7.8、`rangemap` 1.9.0 → 1.8.0、`smallvec` 1.16.6 → 1.16.5。M1 で固定した版（`anyhow` 1.0.104、`bytes` 1.12.1）は変えていません。

ライセンスの扱い（いずれも TRIMASEL の MIT のアプリとともに再配布できます）:

- 上の表のクレートはすべて、TRIMASEL が使うライセンスの表記とともに `NOTICE.md` 2節に載せています。BSD-3-Clause（`tiny-skia`、`tiny-skia-path`）、BSD-2-Clause（`arrayref`）、ISC（`libloading`）、Zlib（`slotmap`）、Apache-2.0（選択肢がほかにない `unicode-linebreak`）も含みます。ビルド時にだけ使うクレートは、M1 と同じく表記なしで一覧にだけ載せています。
- 複数ライセンスのクレートは許容的なほうを選びます: `self_cell` は Apache-2.0（GPL-2.0-only は選ばない）、`memchr` は MIT、`bytemuck` と `tinyvec` は MIT。
- OpenVR: `openvr_api` はお使いの SteamVR から読み込み、再配布しません。`crates/trimasel-openvr/src/ffi.rs` の FFI 宣言は OpenVR SDK v2.15.6（2026-03-27、BSD-3-Clause）の `openvr_capi.h` と `openvr.h` に従っており、SDK のファイルは含めていません。念のため BSD-3-Clause の表示を `NOTICE.md` 7.1節に載せています。
- フォント: システムフォントを実行時に読むだけで、同梱しません（D8）。

## 7. 確認したこと、確認していないこと、未決の事項

Linux の開発環境（x86_64、Rust 1.100.0）で 2026-12-01 に確認したこと:

- `cargo test --workspace`: M2 で追加した65件を含め、すべて成功。
- `cargo clippy --workspace --all-targets` を `x86_64-unknown-linux-gnu` と `x86_64-pc-windows-msvc` で実行し、指摘なし。Windows 版は型検査のみで、リンクも実行もしていません。
- v2.15.6 のヘッダーからコンパイルした代用の `libopenvr_api.so`（コミットしていません）に対して `OpenVrBackend` を動かし、関数テーブルの各位置が意図した関数を呼ぶこと、構造体のサイズ、終了イベント、姿勢の予測、UV の反転、触覚振動、終了処理が書いたとおりに動くことを確認しました。
- Linux の `trimasel` が `openvrpaths.vrpath` からインストール済みの SteamVR を見つけて `libopenvr_api.so` を読み込み、ヘッドセット未接続のため `Hmd Not Found (108)` で止まることを確認しました。
- 見本状態をすべて Noto Sans CJK JP で PNG に描き、目で確認しました。

2026-12-01の試験ではSteamVRとヘッドセットを使えるWindows環境がなく、次の項目は未検証でした。

- Windows の SteamVR での起動と描画、Issue #7 の SERGULATH による無人試験。
- 実機ヘッドセットでの漢字・かなの読みやすさ、湾曲の操作感、VR シーンの横で入力したときのフレーム時間。
- 実機で確かめる `OpenVrBackend` の前提: 交点の UV は左下が原点（`TRIMASEL_OPENVR_FLIP_V` で切り替え可）、`SetOverlayCurvature` は見る人の側へ曲がる、`SetOverlayRaw` の行は上から下、ゲーム実行中もオーバーレイアプリに `GetControllerState` のボタン入力が届く、コントローラーの姿勢の向きが狙った方向と合う（ずれは `ray_pitch_deg` で補正）、1600 x 800 のキャンバスを `SetOverlayRaw` で送る負荷。
- Windows のフォント（游ゴシック UI、メイリオ）での見た目。

M2 に含めなかったこと（後の作業に残した設計項目）:

- エンジンの現在のページより先の候補ページと、スティックでのスクロール（3.4節）。
- プレビューバーを指して文節を選ぶ操作と、文節の縮小・拡大ボタン（3.4節、3.5節）。
- 任意のクリック音（3.3節）。
- SteamVR の割り当て、タスクトレイ、ホットキーからの呼び出し（3.1節）。再表示の手段は手元のボタンだけです。
- 文字の送り先（M4、M5）と、双方向の `英 / あ` 切り替え（M3）。どちらも 2026-12-09 に接続しました（8節）。

### 7.1 Windowsで画像を連続更新する試験（2026-12-30）

Windows 11ビルド26320.9877で、SteamVRビルド27305959と仮想ヘッドセットを使いました。[比較用のプログラム](../tools/overlay-upload/README.md#日本語)で1600×800の画像を更新しました。

各条件でプロセスを毎回起動し直して5回ずつ試しました。待ち時間は画像を送るたびに指定した値です。

| 送り方 | 待ち時間 | 1試行で送れた回数 | 最初の読み戻しで画像が一致した回数 |
|---|---|---|---|
| `SetOverlayRaw` | 65ミリ秒 | 毎回201回まで。202回目で `RequestFailed` | 失敗前の15回すべて |
| Direct3D 11のテクスチャ1枚を `SetOverlayTexture` で送信 | 65ミリ秒 | 220回 | 30回すべて |
| 同じテクスチャ方式 | 12ミリ秒 | 1,100回 | 80回のうち61回 |

一致しなかった19回はすべて、先頭の画素に1つ前の更新番号が残っていました。再送せずに16ミリ秒待って読み直すと全画素が一致しました。

12ミリ秒待つ試験では5試行とも最初の読み戻しで不一致がありました。装着時の見え方は未検証です。本体は引き続き `SetOverlayRaw` を使います。

#### 直前の画像が丸ごと返るかを確かめた結果（2026-12-31）

128万画素をすべて変えると、最初の読み戻しで直前の画像が丸ごと返ったのは5回でした。調べた画像に新旧の画素が混ざった例はありませんでした。先頭の1画素だけを変える試験では、残りの画素がどちらの画像のものかを区別できません。

Windows 11 Home Insider Preview 26320.9877 と SteamVR ビルド27305959で仮想ヘッドセットを使いました。ビルドには OpenVR 2.15.6 のヘッダーを使いました。

CPU は Core i7-1255U です。GPU は GeForce RTX 3060 Ti（ドライバー32.0.16.1742）と Iris Xe（32.0.101.7085）です。SteamVR はアダプター 0 を選びました。

各試行で1600×800の Direct3D 11 テクスチャ1枚を使い回し、`SetOverlayTexture` で送りました。対照の試験を1回行い、待ち時間の短い2通りを交互に試しました。

試行ごとにプロセスを起動し直しました。待ち時間は画像を送るたびに指定した値です。

| 試験 | 待ち時間 | 1試行の送信回数 | 最初の読み戻しで一致した回数 | 全項目に合格した試行 |
|---|---|---|---|---|
| `texture` | 65ミリ秒 | 220回 | 6回中6回 | 1試行中1試行 |
| `texture-fast`（先頭の1画素） | 12ミリ秒 | 1,100回 | 80回中65回 | 5試行中0試行 |
| `texture-full`（全画素） | 12ミリ秒 | 1,100回 | 80回中75回 | 5試行中2試行 |

送信はすべて成功しました。読み戻しで一致しなかった20回は、再送せずに16ミリ秒待って読み直すと一致しました。不一致があった試行の終了コードは1です。

照合したのは SteamVR が返した画像です。装着時の見え方は未検証です。

### 7.2 変換中に試験用のシーンが画像を送る間隔（2026-12-30）

キーボードとは別にOpenVRの試験用シーンを動かしました。`WaitGetPoses`の後、両目に同じ512×512の固定画像をDirect3D 11で送りました。

2回目の`Submit`から戻った時点で`QueryPerformanceCounter`の値を記録しました。隣り合う記録の差には次のフレームを待つ時間も含まれます。

GPUの描画時間や表示までの遅延は測っていません。ヘッドセットに何枚表示されたかも未検証です。

- Windows 11 Home Insider Previewのビルドは26320.9877です。CPUはCore i7-1255Uです。
- GPUはGeForce RTX 3060 Ti（32.0.16.1742）とIris Xe（32.0.101.7085）です。SteamVRのビルド27305959はアダプター0を選びました。
- SERGULATHの`f925233`で仮想ヘッドセットと仮想コントローラー2台を使いました。ヘッドセットが返した周波数は90 Hzです。
- TRIMASELの`8e0207e`をRust 1.100.1でリリース用にビルドしました。キーボードは`SetOverlayRaw`を使います。
- Mozkey 1.4.0でライブ変換を有効にしました。履歴とフィードバック学習は無効です。毎回空のプロファイルと検証済みの同じZenz v3.2 small Q5_K_Mのファイルを用意してキーボードを起動しました。

ローカルの試験用入力欄に「淹れたてのお茶が」を入れ、左手から交互に`atsui`と打ちました。トリガーを約130ミリ秒引き、離してから260ミリ秒は同じキーを指し続けます。

Zenzの無効を0、有効を1とすると、4組の試験で使った順序は `0110 → 1001 → 1001 → 0110` です。キーボードを起動するたびに入力欄を2回開きました。

シーンと入力欄のプロセスは毎回新しくしました。どちらの設定も初回と再表示が8回ずつです。

初回と再表示で同じ変換サーバーを使いました。補正が有効なときは補正用のプロセスも共通です。

待機区間はキーボードを表示してから操作を始める前の5秒間です。入力区間は先頭のキーを指す動作から、最後の文字のトリガーを離した8秒後までです。

Enterを指す動作は区間に含めません。両端が同じ区間内にある間隔だけを数えました。

#### 画像を送った間隔

時間の単位はミリ秒です。各試行で中央値と、小さい順に並べて95%と99%の位置にある値を求めました。順位は端数を切り上げました。

表の中央値、p95、p99は各行8試行で求めた値の中央値です。範囲は8個のp95の最小値と最大値を示します。

間隔の数は8試行の合計です。最大の列には8試行で最も長い間隔を載せました。

| 入力欄 | Zenz | 区間 | 間隔の数 | 中央値 | p95 | p99 | p95の範囲 | 最大 |
|---|---|---|---:|---:|---:|---:|---:|---:|
| 初回 | 無効 | 待機 | 2,392 | 16.67 | 18.01 | 18.79 | 17.71〜18.22 | 20.59 |
| 初回 | 有効 | 待機 | 2,392 | 16.67 | 18.10 | 18.86 | 17.84〜18.72 | 22.02 |
| 初回 | 無効 | 入力 | 5,752 | 16.68 | 18.32 | 19.93 | 18.20〜18.52 | 32.64 |
| 初回 | 有効 | 入力 | 5,751 | 16.67 | 18.16 | 19.59 | 18.10〜18.47 | 28.17 |
| 再表示 | 無効 | 待機 | 2,392 | 16.66 | 18.19 | 18.84 | 18.01〜18.48 | 21.70 |
| 再表示 | 有効 | 待機 | 2,391 | 16.66 | 18.12 | 19.21 | 17.90〜19.89 | 32.02 |
| 再表示 | 無効 | 入力 | 5,751 | 16.69 | 18.33 | 20.58 | 18.22〜18.43 | 28.64 |
| 再表示 | 有効 | 入力 | 5,750 | 16.68 | 18.07 | 19.23 | 17.96〜18.36 | 31.66 |

各組を前半と後半の2試行ずつに分け、入力区間のp95を比べました。Zenzを有効にした値から無効にした値を引いています。差は初回が-0.37〜0.23ミリ秒、再表示が-0.40〜-0.08ミリ秒です。

先頭のキーを指してから最後の`i`を離すまでに限っても集計しました。p95の中央値は初回が無効で18.86ミリ秒、有効で18.58ミリ秒です。再表示では無効で19.12ミリ秒、有効で18.29ミリ秒でした。

#### 変換結果と試験の限界

32試行とも確定は1回で、チャットの送信要求はありません。Zenzが無効だと16回とも「暑い」で終わりました。

有効な場合は初回の8回中7回と再表示の全8回で、確定前に「暑い」が「熱い」に変わりました。初回の残る1回は「暑い」のままです。

有効にした16試行すべてで`llama-server`のCPU時間が増えました。試行全体の値なので、どのフレームでどの補正が走ったかまでは分かりません。

仮想ヘッドセットが返す周波数は90 Hzですが、試験シーンが画像を送る間隔はおおむね16.7ミリ秒でした。フレーム番号が繰り返されることもあります。実機を装着した場合や負荷のかかるゲームでの挙動は未検証です。

### 7.3 Windowsで仮想コントローラー2台を使った入力試験（2026-12-30）

[Issue #7](https://github.com/kein5/trimasel/issues/7)の試験には7.2節と同じWindows環境と仮想機器を使いました。SteamVRとTRIMASELのビルドも同じです。

3つの試験では毎回新しい保存先でキーボードを起動します。

Zenzとライブ変換を無効にし、履歴の保存と補正結果の学習も止めます。VRシーンは起動しません。

[試験用クライアント](../crates/trimasel-protocol-tools/src/bin/trimasel-protocol-client.rs)を `cargo build --locked --release -p trimasel-protocol-tools --bin trimasel-protocol-client` でビルドします。

TRIMASELが起動したら、クライアントのフォルダーで次のコマンドを実行して端末内の空の入力欄を開きます。

```powershell
.\trimasel-protocol-client.exe demo --field m2-synthetic --name m2-local-check --timeout 120 --close-after 1
```

各試験の初めにQWERTYの `a` を左手で押します。最初の `composition_update` で「あ」とカーソル位置1を確認します。

各試験の終わりにEnterで確定します。どの試験でも入力欄が挿入を受け付けたのは1回で、`submit_field` は `false` でした。

#### 取り消しと長押し、下書きの復元

`q` でトリガーを引いたまま `r` に移り、`q` に戻って離します。左右の手で試すと、どちらも文字とカーソル位置は変わりませんでした。

左右交互に `a` をあと9回押します。左矢印と右矢印、Backspaceの順に各710ミリ秒押し続けます。確認するのはカーソルの移動や削除が1文字ずつ繰り返されることです。

各キーで観測した更新は5回です。カーソル位置は10から5に戻り、10に進んでから再び5になりました。「あ」が5文字残りました。

キーボードを閉じたときに届いたのは `has_draft: true` で、文字の確定はありません。TRIMASELを終了せずに同じコマンドで接続し直すと、何も押す前に5文字とカーソル位置5が戻りました。Enterで5文字が1回だけ入りました。

#### キーボードの移動と正面への復帰

移動バーを指して右手のグリップを握り、キーボードを右へ11.5 cm動かします。左手で「正面に戻す」を押します。元の位置に戻ることを確認してから「配置」で「視線」に切り替えました。

「視線」に切り替えた直後も同じ位置でした。ヘッドセットは動かしていません。

「手元」に切り替えます。左手を8.5 cm上げるとキーボードも同じだけ上がりました。

「固定」にすると幅が36 cmから62 cmに戻り、手を下げてもキーボードはその位置に残りました。「正面に戻す」を押すと元の位置に戻りました。もう一度 `a` を押して「ああ」を確定します。

#### ダッシュボードの開閉とトリガーを離すタイミング

- 左手で `q` を押したまま、右手のシステムボタンでSteamVRのダッシュボードを開きます。ダッシュボードの表示中に左手でパネルの外を指してトリガーを離します。システムボタンをもう一度押す前に、すでに閉じていないか確認します。

- 右手で `q` を押し続けながら左手のシステムボタンでダッシュボードを開閉します。閉じてから `q` の上でトリガーを離します。

どちらの操作でも「あ」の1文字とカーソル位置1がそのまま残りました。続けて `a` を押すと入力を受け付け、Enterで「ああ」が入りました。

#### 試験の範囲

各試験を1回ずつ最後まで実施しました。試験の途中で止まった3回は除外しました。

試験側で任意の項目を必須として扱ったために1回、記録時の文字コードのエラーで1回中断しました。残る1回はすでに閉じたダッシュボードを表示中と想定したためです。

ヘッドセット内での漢字やかなの読みやすさと曲面を使ったときの疲れは未検証です。VRシーンを動かしながら入力したときに表示が引っかかるかも装着して確認する必要があります。

## 8. 2026-12-09 に追加した接続

2026-12-09 に、キーボードを M3〜M6 のクレートにつなぎました。画面は設計書 3.9節、接続の構成は設計書 4.1節に書いています。この節は、M2 のクレートで変わった点をまとめます。

| クレート | 変更 |
|---|---|
| `trimasel-ui` | 上部バーより下でキーボードを覆うパネル（`PanelView`: 見出し、注記、折り返した本文または大きなボタン6つ、最大5つのボタンの行）、上部バーの `メニュー` ボタン、プライベート入力の状態表示と案内文、入力中の語が英語側か日本語側かを示す `英 / あ` キーの表示。 |
| `trimasel-overlay` | `Menu`（メニューとその画面。`MenuServices` トレイトの裏側にアプリの機能があります）。`EmitterSink`（任意の `TextEmitter` に送る `OutputSink`）。`OutputSink` の送出エラー（`DeliveryError::Blocked`。送れなかった文字を持ちます）と、送り直すか捨てるかを選ぶ通知。プライベート入力のスイッチ（`ModelessControl`）。ASTAROT の経路: `KeyboardController::attach_host` が `ServerRuntime` の `HostHandle` と `HostEvent` の受信口を受け取り、アプリの入力欄が開いている間は、キーをサーバーへ送り、サーバーのイベントでキーボードの表示を更新します。 |
| `trimasel-app` | `SharedEngine`、キーボード用とサーバー用の `ModelessEngine`、汎用モードの送出先（Windows では `Win32SendInputEmitter`）、`ServerRuntime`、`AppServices`（Zenz モデル、ライセンス、保存データの削除）を組み立てます。`--render-preview` はメニューの全画面（`screen-*.png`）も書き出します。 |

動作:

- Windows 以外のビルドには汎用モードの送出部がありません。確定した文字はキーボード上に表示するだけで、起動時に標準エラー出力へその旨を1行出します。
- `open_keyboard` の要求は、閉じているキーボードを表示します。そのセッションが終わると、要求で開いたキーボードはまた隠れます。
- ASTAROT モードでは、サーバーの変換中文字列をキーボードに表示します。キーを押してから1秒以内にサーバーが最初に知らせた状態はすぐに表示し、それ以外の更新は 3.2節のホバーロックの経路を通します。
- ASTAROT のセッション中に `閉じる ×` を押すと、セッションを `user_dismissed` で終えます。下書きはサーバーが保持します（D6）。
- ほかのプログラムが使っているなどの理由でプロトコルの待ち受けを開けなかった場合、TRIMASEL は理由を出力し、汎用モードだけで動きます。

2026-12-09 の結合試験は Linux（x86_64、Rust 1.100.0）で実施しました。模擬の変換サーバーと `MockVrBackend` に加え、台本どおりに動く `TextEmitter` と Unix ソケット上の実際のプロトコル接続を使いました。この試験では SteamVR が動く Windows での動作は未検証でした。

## 9. 試験用シーンでのトリガー入力

2026-12-30 の試験ではトリガーを引くと文字キーの奥にあるスイッチが切り替わり、離すと文字が入りました。

TRIMASEL の `7f3f6bc` と `05b177e` で同じ結果になりました。Windows 11 と SteamVR ビルド 27305959 で仮想ヘッドセットと左右の仮想コントローラーを使いました。

確認には描画を行わないローカルの試験用シーンを使いました。VRChat と実物のコントローラーでは未検証です。

1. ASCII 文字を入力でき、投稿しないローカルの欄を使います。ダッシュボードを閉じます。試験中は SteamVR の操作対象が試験用シーンであり、入力を受け取れることを確認します。

2. 試験用シーンでは `IVRSystem::GetControllerState` でトリガーを読み取ります。光線がスイッチに当たった状態でトリガーを引くとスイッチが切り替わります。A と K の各キーの 16 cm 奥とキーボードの外にスイッチを固定します。

3. 左手で A を指し、右手で K を指します。キーボードとの交点とキーの強調表示を確認します。左右それぞれでスイッチの状態と入力欄に届いた文字を照合します。

| 操作 | スイッチ | 入力欄 |
|---|---|---|
| キーを指すだけ、または何もない場所でトリガーを引く | 変化なし | 変化なし |
| キーボードの外のスイッチを指して引き、離す | 1回切り替わる | 変化なし |
| 文字キーを指して引いたままにする | 1回切り替わる | 変化なし |
| そのキーの上で離す | 変化なし | 1文字入る |
| キーの上で引き、キーボードの外に移して離す | 引いたときに1回切り替わる | 変化なし |
| キーの上で引き、接続を切ってトリガーを離した状態で再接続する | 引いたときに1回切り替わる | 変化なし |
| グリップでキーボードをスイッチと重ならない場所に移し、同じ文字キーを押して離す | 変化なし | 1文字入る |

移動で誤操作を防げたのは、試験用シーンが光線の向きを判定していたためです。指す場所に関係なくトリガーに反応するゲームでは、キーボードを移しても操作が伝わることがあります。
