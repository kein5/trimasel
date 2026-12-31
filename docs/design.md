# TRIMASEL Design Specification

Status: Design with decisions D1–D16 recorded (updated 2026-12-09). Code from the first work packages of milestones M1 to M6 ([Section 9](#9-milestone-sketch)) is in `crates/` and `scripts/`, and `trimasel.exe` connects these packages since 2026-12-09 ([Section 4.1](#41-process-topology), "Current wiring"). The notes of each package ([m1-conversion-core.md](m1-conversion-core.md) to [m6-beta-packaging.md](m6-beta-packaging.md)) record what was built and how it was checked.
Authoritative language: English. The Japanese edition follows in the same file ([日本語版](#日本語版)).

## 1. Purpose, target users, and problem statement

TRIMASEL is a standalone SteamVR overlay keyboard for Japanese text input on Windows. It solves the practical friction of typing Japanese inside VR without removing the headset or depending on the Windows OS Input Method Editor (IME) pipeline.

### Problems with Japanese text input in VR today

- **Weak built-in VR keyboards**: SteamVR's built-in virtual keyboard provides limited Japanese conversion quality and poor candidate navigation compared to desktop kana-kanji engines.
- **Fragile OS IME coupling**: Desktop IMEs (such as Windows Text Services Framework clients) assume desktop window focus and visible system candidate popups. Inside fullscreen or OpenVR scene applications, OS candidate windows are invisible in the headset or break focus.
- **Mode-switching friction**: Switching between hiragana and half-width ASCII on a laser-pointed VR keyboard costs extra aim-and-trigger actions per language switch, which slows mixed Japanese-English chat (names, game terms, URLs, commands).
- **Limits of voice input**: Voice recognition is unavailable or undesirable in quiet environments, noisy rooms, late-night sessions, for non-verbal users, or when entering exact spellings, identifiers, or private text.

### Target users

1. **Primary consumers (ASTAROT mode)**: Japanese-speaking VR users running Windows and SteamVR with ASTAROT (for example in VRChat and other social VR apps), who want typing alongside ASTAROT's voice pipeline.
2. **General SteamVR users (Generic mode)**: Japanese-speaking Windows SteamVR users who want to type into any focused VR or desktop application without custom integration.

### Repository identity and naming

TRIMASEL lives in its own public repository ([kein5/trimasel](https://github.com/kein5/trimasel)). ASTAROT is its first consumer, not its owner. The name (`TRIMASEL` in display text, `trimasel` for the repository and identifiers) comes from the demon-naming table in [kein5/astarot#689](https://github.com/kein5/astarot/issues/689), chosen for the table's data-transformation (alchemy) association that matches kana-kanji conversion.

TRIMASEL is a recursive acronym for **Trimasel's Romaji Input Method: Accurate Selection, Effortless Lines**.

## 2. Scope and non-goals

### In scope

- Standalone Windows SteamVR overlay application (`trimasel.exe`).
- VR controller laser-pointer input onto an on-screen QWERTY romaji keyboard.
- No-mode-switch romaji typing UX where the conversion pipeline decides what becomes Japanese and what stays English, with a fast per-word manual override.
- Local, on-device kana-kanji conversion using a bundled conversion server (first candidate: [koyasi777/mozkey](https://github.com/koyasi777/mozkey) with local Zenz neural context correction; fallback: upstream [google/mozc](https://github.com/google/mozc)).
- Two text delivery modes:
  - **ASTAROT mode**: local protocol exchanging field context and committed text with a thin receiver in ASTAROT (or any other adopting app).
  - **Generic mode**: Unicode key injection to the currently focused Windows window.
- Strict offline privacy: typed text, field context, and learning data never leave the user's PC.

### Non-goals

- **No voice input or microphone pipeline**: voice recognition, audio capture, and speech synthesis remain ASTAROT's job.
- **No Windows OS IME**: TRIMASEL does not register as a TSF Text Input Processor (TIP) or replace the user's desktop IME.
- **Not part of ASTAROT**: TRIMASEL does not depend on ASTAROT's source code, build system, or runtime. Patterns proven in ASTAROT's VR work (OpenVR overlays, laser input, grip grabbing) are re-implemented cleanly inside TRIMASEL.
- **No cloud conversion or telemetry**: no external API calls for conversion, crash reports containing user text, or usage analytics.
- **No code or proof-of-concept in this document**: application code lives in `crates/` and `scripts/`, and each milestone's notes describe it. The verification work in [Section 7](#7-verification-plan-phase-0-work-package) ran before any application code was written.
- **Non-Windows platforms in v1**: Windows + SteamVR is the initial implementation target. However, every OS-specific layer is kept behind an explicit platform boundary so Linux support can be added later without redesigning the core ([Section 4.7](#47-platform-boundaries-and-linux-portability)). Standalone headset builds are out of scope for v1.

## 3. UX design

### 3.1 Summoning and dismissing

- **ASTAROT mode summon**: ASTAROT sends an `open_keyboard` request when the user activates a text input field in VR. TRIMASEL appears in front of the user, pre-populated with field context.
- **Standalone / Generic mode summon**: the keyboard is shown when TRIMASEL starts. While it is closed, a small `あ` button rides on the anchor controller (the left one by default); pointing the other controller's laser at it and pulling the trigger opens the keyboard again. As of M2 (2026-12-01) this wrist button is the only way to reopen the keyboard. A SteamVR input binding (controller chord) and a system tray or desktop hotkey trigger are not implemented.
- **Dismissing**:
  - Explicit close button (`閉じる ×`; `Close ×` with English labels) in the top bar.
  - ASTAROT mode `close_keyboard` request when the consumer closes its text field.
  - Optional dismiss by pulling the trigger while pointing away from the keyboard (`laser.dismiss_on_outside_click` in `config.json`; off by default to prevent accidental closure during rapid aiming).
- **Uncommitted text on dismiss**: TRIMASEL preserves uncommitted drafts locally when closed and clears them only on commit or an explicit `取消` (`Clear`) action ([D6](#d6-uncommitted-draft-behavior-on-dismiss), decided 2026-11-28). A `下書きを保持中` chip shows that a kept draft is waiting.

### 3.2 Placement and attachment

TRIMASEL supports three placement modes, with playspace-locked as the default during active typing:

| Mode | Behavior | Primary use |
|---|---|---|
| **Playspace-locked (default)** | Spawns centered in front of the user's current HMD pose (yaw-aligned, level pitch) and stays fixed in the playspace while typing. | Two-handed laser typing without head movement shifting keys away from the laser. |
| **HMD-follow (optional)** | Follows HMD orientation smoothly or rigidly at a configured offset. | Seated or reclined users who turn frequently and prefer the keyboard to stay in view. |
| **Controller-attached** | Anchored to the non-dominant controller (compact scale or dock launcher). | Quick one-handed entry or summoning anchor. |

- **Manual repositioning**: squeezing grip while aiming at the keyboard's drag bar moves and rotates the overlay directly in 3D space (the same grip-grab ergonomic pattern proven in ASTAROT's VR overlays). A one-press `Recenter` button snaps the keyboard back in front of the HMD.
- **Grip the bar with both hands to resize the keyboard.** Its center and orientation stay fixed. The width changes in proportion to the distance between the controllers. The width stays within 30 to 150 cm in playspace and head modes, or 20 to 80 cm in controller mode. A release keeps the width for the session. Loss of tracking cancels the resize.
- **Default geometry**: spawned at roughly 0.65–0.85 m from the headset, pitched 15–25 degrees below eye level, with gentle horizontal curvature (via OpenVR `IVROverlay::SetOverlayCurvature`) so outer keys stay within a comfortable wrist sweep.

### 3.3 Laser input behavior

- **Dual-hand laser typing**: both left and right VR controllers project independent laser rays and can press keys alternately. Single-handed typing works identically with either controller.
- **Hit testing**: controller poses are intersected against the keyboard overlay using OpenVR `IVROverlay::ComputeOverlayIntersection`. Each controller shows a short beam (0.25 m) and its own small pointer at the hit point on the keyboard surface, and the hovered key is highlighted on the canvas ([Section 4.2](#42-overlay-rendering-approach)).
- **Press mechanics and tremor tolerance**:
  - A trigger reading of 0.70 or more locks the hovered key. A reading of 0.40 or less releases it at the default settings.
  - If the field changes between pressing a key and processing the input, TRIMASEL cancels that input. Press the key again to type in the new field.
  - **Press lock** keeps the original key under small hand movements. Moving more than 40% of the key's width or height outside it cancels the press. Only the twelve flick keys use the stroke rules in Section 3.4. Neither path fires a neighboring key.
  - **Feedback**: light haptic pulse on hover-enter and a distinct crisp haptic pulse on press. The optional click sound is not implemented (M2, 2026-12-01).
  - **Key repeat**: holding `BackSpace`, `←`, or `→` repeats after an initial delay (400 ms by default) at a steady interval (70 ms by default). Letter keys never repeat, to avoid unintended romaji streams.
- **Game input**. TRIMASEL reads the trigger without blocking the scene's input. A scene that acts on a pull can change state before the letter key fires on release. Cancelling the key cannot undo the scene action. TRIMASEL leaves SteamVR bindings unchanged. See the [controlled test](m2-overlay.md#9-trigger-input-in-a-test-scene).
- **SteamVR state handling**: SteamVR suppresses application controller buttons while the SteamVR dashboard is open and reports no overlay intersection while a headset is in standby (verified in SERGULATH measurements). TRIMASEL detects dashboard visibility and pauses laser clicks cleanly instead of sticking keys in a pressed state.

### 3.4 Key layout

The primary typing surface is an on-screen QWERTY layout designed for romaji input with large hit targets and clear gutters between keys:

- **Top bar (overlay frame)**: from left to right, the mode badge (`汎用` for Generic, or `ASTAROT`), the engine status, the drag bar, the menu button, the placement-mode button (`配置`), the recenter button (`正面に戻す`), and the close button (`閉じる ×`).
- **Preview bar**: displays preceding field context (muted, when provided by ASTAROT) and active preedit/composition text with clear segment underlines (active conversion segment highlighted). Long text scrolls to the caret or the focused conversion segment.
- **Candidate strip**: sits directly between the preview bar and the key grid to minimize eye travel. Displays up to 7 conversion candidates of the engine's current page as laser-sized buttons. `▼ 他の候補` opens a 3 x 5 grid over the keys with up to 15 candidates of that page. Long labels keep both ends around an ellipsis. Even a single candidate can be expanded. The strip then shows the full candidate under the laser without covering the composition. Page arrows for candidates beyond the engine's current page and thumbstick scrolling are not implemented (M2, 2026-12-01).
- **Saved phrases** (after 0.1.0). With no composition or candidates, the letter layer uses the first candidate slot for `Phrases` (`定型文`). The panel shows six choices per page and previews the entire selected phrase before insertion or deletion. Private typing, password fields and ASCII-only fields hide this feature.
  - An insertion requires the same focused Windows control and thread or the same local field opening. Generic mode cannot distinguish fields sharing a window handle. The server checks the field and composition again before committing. A phrase is a single literal without Enter or a field submission.
  - A page change cancels held presses. Opposing choices released together have no effect. A changed file invalidates an insertion or deletion. Deletion requires separate confirmation and replaces the file atomically, preserving the other lines.
- **Optional gojuon keyboard** (after 0.1.0). The right end of the idle letter strip switches between `Kana` and `ABC`. Private typing and connected password or ASCII-only fields hide the switch. Opening a connected field puts the local layout and draft aside. Closing the field restores them without a pending modifier.
  - Five rows share the QWERTY key area. Ten columns run from あ on the right to わ on the left. The side columns hold editing keys, ー and three one-shot modifiers for voiced, semi-voiced and small kana. A modifier changes eligible keys in place. Blank cells have no action. Switching layouts or variants cancels held letter presses.
  - The same conversion engine takes kana as individual characters. `Clear` removes a pending modifier first, then backs out of conversion or discards the reading. While composing, Commit requests only a conversion commit, so a duplicate release cannot submit a connected field. When idle, that key is Enter.
- **Optional flick keyboard** (after 0.1.0). The first slot on the idle kana strip switches between the grid and a three-column, four-row keypad. Both layouts share modifiers, editing keys, field restrictions and conversion. The bottom row holds `、`, `わ` and `。`. On わ, slide left for を or up for ん.
  - Only a press on one of these twelve keys starts a stroke. Each hand measures movement from its own press. A tap selects the center. On the first nine keys, the other vowels follow in order to the left, above, to the right and below. Only a valid release enters a character and consumes the modifier. See [laser input](m2-overlay.md#31-laser-input-design-section-33) for the thresholds.

- **Main key grid**:
  - Standard QWERTY rows (`q`–`p` with `[` `]`, `a`–`l`, `z`–`m`) plus `,`, `.`, `?`, and `!`. The keys send ASCII and the engine decides the Japanese form (for example `[` becomes `「` in Mozc). There is no separate `ー` key; `-` is in the number row.
  - Permanent top number row (`1`–`0`, `-`, `BackSpace`) above the alpha rows ([D5](#d5-qwerty-top-number-row-vs-123-layer), decided 2026-11-28); the layout engine remains row-configurable.
  - **Action keys**:
    - `Shift`: one-shot uppercase / symbol shift (double-press for caps lock; holding is avoided as a requirement because holding with a laser pointer is awkward). The no-mode-switch layer does not look at how `Shift` was pressed: it checks whether each letter it receives is uppercase, and it never reads uppercase letters as Japanese romaji ([Section 3.6](#36-the-no-mode-switch-romaji-flow)).
    - `記号`: switches the letter rows to a layer with all 32 ASCII symbols and keeps the number row; the same key (then `ABC`) switches back. When composition and candidates are empty, `JP` (`和文`) opens a separate 5 × 3 grid with 14 literal choices and an `ABC` return key. A choice commits one string without conversion or submission. Application fields use the existing field-bound commit path. The server rechecks the composition before insertion. Password and ASCII-only application fields do not offer the palette.
    - `Space / 変換`: context-sensitive (triggers conversion or next candidate during composition; inserts an ASCII space when the active token is in English/ASCII state or no composition is active).
    - `BackSpace`: deletes last romaji/kana unit or previous character; holds to repeat.
    - `←` / `→`: moves cursor or focused conversion segment. The `縮小` / `拡大` (segment shrink/extend) buttons are not implemented (M2, 2026-12-01).
    - `英 / あ` (word override key): flips the current composition word between Japanese conversion and raw Latin/English without changing a global mode.
    - `取消` (`Clear` with English labels): reverts conversion and discards the current composition.
    - `確定 / Enter`: commits the current composition; when no composition is active, sends submit/newline (in ASTAROT mode, signals `submit_field` or inserts newline per `field_hint`).

### 3.5 Composition and candidate display

- **Immediate visual feedback**: every laser key press updates the preview bar on the next rendered frame (target <16 ms key-to-photon for key echo).
- **Non-blocking neural rescoring**: base Mozc conversion candidates appear immediately. When Zenz context correction finishes asynchronously (or synchronously within budget), updated rankings refresh smoothly without locking input or discarding keys typed in the meantime. If a user is already aiming at a candidate button, candidate positions freeze (hover-lock) for up to 1.5 s or until the laser leaves, so the list does not jump underneath the laser right before a click. If the text at the pressed position in the strip or grid changes before you release the trigger, the press is cancelled. Press the candidate you want again.
- **Segment editing**: multi-clause sentences show each segment with its own underline, and the focused segment is highlighted. `←` and `→` move the focus. Selecting a segment by pointing at it in the preview bar is not implemented (M2, 2026-12-01).

### 3.6 The no-mode-switch romaji flow

The defining UX idea, inspired by [Meltype](https://github.com/yksr-melt/Meltype) (GPL-3.0; idea only, no code or OS IME form adopted), is that the user types continuously on a single QWERTY romaji keyboard without manually toggling between Japanese and English modes.

For a reading consisting only of hiragana, ー, 、 or 。, the keyboard skips the romaji decision and uses Japanese conversion. A candidate matching that reading is still Japanese.

The keyboard adds no Latin alternative and learns no language override from this selection.

Direct field hints take precedence.

#### What Mozc already provides

Based on [google/mozc](https://github.com/google/mozc) (`src/protocol/commands.proto`, `src/protocol/config.proto`, composer and predictor architecture):

1. **Raw Latin retention and transliteration (`t13n`)**: while composing in `HIRAGANA` mode, Mozc retains the original ASCII key sequence and can emit half-width Latin transliteration (`transliteration::HALF_ASCII`) as a candidate or via explicit transliteration commands (the equivalent of desktop `F10`).
2. **English words in prediction**: Mozc's dictionary predictor and user history already surface common English words, acronyms, and previously committed ASCII strings among prediction candidates in Hiragana mode.
3. **Shift-key and URL hooks**: `config.proto` supports `shift_key_mode_switch` (temporarily entering `ASCII_INPUT_MODE` on Shift) and `use_auto_ime_turn_off` for narrow patterns such as URL prefixes.
4. **Zenz context rescoring (Mozkey)**: in [koyasi777/mozkey](https://github.com/koyasi777/mozkey), Zenz evaluates Japanese candidates in sentence context inside the session layer, improving Japanese homophone and particle accuracy.

#### Where Mozc falls short and extra work is needed

Mozc alone does **not** deliver Meltype-style automatic Japanese/English mixing:

1. **Kana-first ranking**: lowercase English words typed without Shift (for example `hello`, `discord`, `steamvr`, `vrchat`, `github`, `pull`, `update`) are eagerly parsed into romaji-kana fragments (`へっぉ`, `でぃｓこｒｄ`, `ｓてあｍｖｒ`) and rarely placed at candidate rank 1, especially for proper nouns, technical terms, or multi-word English phrases.
2. **Invalid romaji clusters**: consonant clusters that cannot form valid kana (such as `str`, `vr`, `ctrl`, `http`, `pdf`, `tsx`) produce mixed Latin-and-kana preedit noise until explicitly converted to `HALF_ASCII`.
3. **Space behavior in mixed text**: pressing `Space` during Hiragana composition converts Japanese rather than separating English words, making multi-word English typing awkward without mode awareness.
4. **Short-word ambiguity**: short strings that are valid in both languages (`in`, `no`, `me`, `to`, `do`, `go`, `ai`, `ok`, `ka`) cannot be classified from spelling alone and require context or user preference.

#### TRIMASEL's decision layer

To bridge this gap without coupling to a specific conversion engine, TRIMASEL places a **Language Decision & Reranking Layer** above the `ConversionEngine` boundary. M3 implements it as `ModelessComposer` in `crates/trimasel-modeless`; [m3-modeless-romaji.md](m3-modeless-romaji.md) describes it in detail.

1. **Decision from the raw keys on each keystroke**: the layer classifies the token typed since the last commit or `Space` from the raw keys alone; it does not read Mozc's preedit or candidates to decide. Signals, strongest first:
   - `field_hint` `ascii_only`, `url`, or `password` from ASTAROT ([Section 4.5](#45-astarot-protocol-local-ipc)): keys are typed directly.
   - The user's earlier choice for the same token (local override store, [Section 5.4](#54-learning-data-location-and-privacy)).
   - `field_hint` `ascii_preferred`: English first.
   - Syntax: URLs (`http://`), e-mail addresses, paths, mentions, tags, identifiers (`foo_bar`, `camelCase`), versions (`v1.2`), and number blocks.
   - Segmentation of the letters into Japanese runs (letters that TRIMASEL's own romaji reader accepts as natural romaji) and English runs (words of the compact English list in [Section 5.2](#52-dictionary-and-data-files), English words the user taught, or letters that do not read as romaji, such as unparseable consonant clusters). Uppercase letters, judged from each letter received rather than from the `Shift` key state, never belong to a Japanese run.
2. **Zenz is not used for the language decision**: the V3 baseline ([Issue #4](https://github.com/kein5/trimasel/issues/4), 2026-11-30) showed that Mozc's romaji table consumes English letters before conversion and that Zenz declines most mixed input, so English is split off before conversion. Zenz still corrects the Japanese runs and sees the split-off English text as preceding context.
3. **Non-destructive candidates**: every key of the token is also sent to the engine, so Mozc's Japanese reading and candidates stay available. For a token judged English, the candidate strip shows the keys as typed first and the Japanese reading or Mozc's candidates after them; for a Japanese token, it shows Mozc's candidates with the keys as typed in second place. `Space` after an English word commits the word plus a half-width space.
4. **One-press override with local learning**: pressing `英 / あ` immediately flips the active token between Japanese conversion and the keys as typed. The choice is written to TRIMASEL's local override store when the token is committed, so future occurrences follow the user's preference.
5. **Honest limit**: short ambiguous tokens (`no`, `to`, `me`, `in`) will occasionally guess wrong on first encounter; the UX prioritizes making correction a single press rather than claiming zero misclassifications.

### 3.7 Error and empty states

- **During startup**, the keyboard overlay opens even while `mozc_server.exe` or the Zenz scorer is still initializing. The engine status in the top bar reads `日本語変換を起動中…` ("Starting Japanese conversion..."). Until conversion is ready, each character goes straight to the field as shown, including kana.
- **If the conversion server fails** (`mozc_server.exe` crashes or times out), TRIMASEL automatically attempts a bounded restart (3 attempts, after 250 ms, 1 s, and 4 s). Until it recovers, the keyboard types characters directly. The status shows `Conversion off, typing kana` on the kana keyboard and `Conversion stopped: typing in English` on QWERTY. After the last automatic attempt fails, **Conversion settings** offers **Restart**. This action runs on a background thread. Automatic retries still run on the thread that requested conversion and can delay drawing.
- **Zenz scorer failure or timeout**: if the Zenz scorer process fails to start, runs out of memory, or misses its latency budget, Mozkey/TRIMASEL falls back to standard Mozc dictionary conversion without interrupting typing. The "Context correction off" indicator is not implemented (M2, 2026-12-01).
- **With an empty preview**, the keyboard shows a hint for the current layout. With no composition or candidates, the strip can show the shortcuts described in Section 3.4.
- **Generic mode focus notice**: the mode badge in the top bar reads `汎用` ("Generic"). A separate "Typing to focused window" badge is not implemented (M2, 2026-12-01).

### 3.8 Fatigue and reach considerations

- **Preventing gorilla arm**: default placement sits 15–25 degrees below eye level at 0.65–0.85 m so users can keep upper arms relaxed at their sides and aim primarily with wrist motion.
- **Bounded angular sweep**: target overlay width of roughly 0.55–0.70 m (curved) keeps all keys inside a ~30–40 degree horizontal arc.
- **Visual comfort**: dark neutral surfaces with high-contrast key legends minimize VR lens glare (god-rays). Canvas resolution (for example 1280×640 to 1600×800 px, tuned on real headsets) keeps complex kanji candidates legible without shimmer.
- **Hover-lock and forgiving hit boxes**: generous key padding and trigger hysteresis reduce the precision strain of holding a laser still in mid-air.

### 3.9 Menu, private typing, and delivery notices

These screens were added on 2026-12-09, when the M3 to M6 crates were connected to `trimasel.exe` ([Section 4.1](#41-process-topology)). Their words say what happens, so no screen needs a manual. Japanese labels are quoted with their meaning.

- **Menu button**: the top bar has a `メニュー` (Menu) button. It opens a panel that covers the keyboard below the top bar, and the same button (then labelled `戻る`, Back) closes it. The six large buttons show their state or action on a second line. `Back to the keyboard` sits below them.
- **`変換の設定` (conversion settings)**: with Mozkey, choose live conversion, Zenz correction while typing, whether to remember and reuse accepted Zenz corrections, the delay after typing (0–5000 ms in 100 ms steps), and how to use conversion history (learn and use, read only, or neither). History settings leave `英 / あ` choices and Zenz feedback separate. Zenz correction requires a model verified at startup and forces live conversion on while enabled. Save applies all five choices through `ZenzExtension` under the shared engine lock. Accepted choices go into `config.json` and are reapplied on startup and server recovery. Without saved choices, a verified model enables Zenz, feedback stays off, the server keeps its delay, and history learning is on. If a saved history choice cannot be read, conversion history is neither recorded nor used (decided on 2026-12-25).
- **`英 / あ` key**: while you type a word, the selected side is bright and underlined and the other side is dim. While you hold the key down, both labels turn dark and a dark underline marks the selected side. Pressing the key switches the word to the other side, and the choice is learned ([Section 3.6](#36-the-no-mode-switch-romaji-flow)).
- **`パスワードなどを入力する` (private typing)**: a switch. While it is on, keys are typed as they are, without conversion and without Zenz, and nothing is learned. The status chip reads `変換せず・覚えずに入力中` and the preview bar says the same in a sentence. Turning the switch on discards the draft being composed and stops showing the text typed before. The switch is off at every start. An ASTAROT `password` field has the same effect without the switch.
- **`変換の学習を消す` (clear learning)**: asks once, then deletes TRIMASEL's override store and Mozc's learning data ([Section 5.4](#54-learning-data-location-and-privacy)) and reports the result. If a part could not be deleted, for example because conversion is stopped, the result screen says so.
- **`文脈から漢字を選ぶ（Zenz）` (Zenz model)**: the second line reports file status. A verified file does not confirm that correction is running. While no model is installed, the button opens the consent screen of [D2](#d2-zenz-model-distribution-strategy): what Zenz does, the model name, author, size in bytes, SHA-256, source URL, license, and attribution text, over several pages. `ダウンロード` stays disabled until the last page has been shown, and it is the only control that starts a network request. `ファイルから追加…` verifies a file the user copied into the model folder, without the network; the overlay has no file picker. TRIMASEL passes the verified path at the next start. The package build [prepares the scorer](m6-beta-packaging.md) to read this path from `TRIMASEL_MOZC_ZENZ_MODEL`.
- **`ライセンス` (licenses)**: shows TRIMASEL's license, the attribution of an installed model, and `NOTICE.md`. `NOTICE.md` is split at its headings so `次の項目` jumps to the next part, and its Japanese half comes first when the display language is Japanese.
- **`保存データを消して終了` (erase saved data and quit)**: asks once and names the folder. It stops conversion, deletes the settings, saved phrases, learning data, user dictionary, and downloaded models, and quits. It is for use before deleting TRIMASEL's own folder. If deleting fails, TRIMASEL stays open and shows the folder to delete by hand.
- If you release both buttons in the same frame when asked to erase learning or all saved data, TRIMASEL keeps your data and leaves the question open. Press **Erase** or **Erase and quit** again to confirm. Press **Cancel** to return to the menu.
- **Delivery notice**: in Generic mode, when the focused window does not accept committed text (`EmitError::Blocked`, [Section 4.6](#46-generic-mode-unicode-key-input)), a notice titled `The text was not sent` covers the keyboard. It shows the reason and the unsent text. For more than 32 characters it shows `…` followed by the last 32 characters. `Send again` retries all unsent text and `Discard this text` drops it. The notice waits for one of these answers, so nothing typed later overtakes the kept text. Closing the keyboard keeps the text too. In private typing the notice shows only the number of characters. If a key fails in Generic mode, the notice says `The key was not sent` and offers only `Close`. In ASTAROT mode a notice with the same retry and discard options appears when the application answers a `commit` with `accepted: false`. In either mode, releasing retry and discard in the same frame cancels both actions. The notice keeps the unsent text until you choose again.

## 4. Architecture

### 4.1 Process topology

```text
+-------------------------------------------------------------------+
|  trimasel.exe  (SteamVR Overlay Host & Keyboard App)              |
|                                                                   |
|  - OpenVR overlay & laser input   - 2D canvas renderer            |
|  - Romaji / no-mode-switch UX     - Local override store          |
|  - ConversionEngine boundary      - Process supervisor (Job Obj)  |
|  - ASTAROT local protocol server  - Generic text emitter     |
+---------------------+-------------------------------+-------------+
                      |                               |
     Mozc IPC         | (Windows Named Pipe,          | Local Protocol (ASTAROT mode)
     (commands.proto) |  isolated profile & pipe)     | OR focused control (Generic mode)
                      v                               v
+---------------------------------------+   +-----------------------+
|  mozc_server.exe (bundled)            |   | ASTAROT thin receiver |
|  First candidate: koyasi777/mozkey    |   | OR focused Windows    |
|  Fallback: upstream google/mozc       |   | VR/desktop app        |
+---------------------+-----------------+   +-----------------------+
                      |
     Local IPC        | (Mozkey only; omitted in upstream Mozc fallback)
                      v
+---------------------------------------+
|  Zenz Scorer helper (bundled)         |
|  mozc_zenz_scorer.exe                 |
|    -> llama-server.exe (127.0.0.1)    |
|    -> zenz-*.gguf (on-device model)   |
+---------------------------------------+
```

- **Process lifetime.** On Windows, `trimasel.exe` starts the Mozc launcher in a Job Object with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`. The server and its descendants inherit the job. With upstream Mozc, TRIMASEL adds the local scorer (`trimasel_zenz.exe`) to the same job before sending it any input. If the scorer cannot join, the original Mozc candidates remain available. When TRIMASEL exits or crashes, Windows ends the processes in the job.
- **Scorer sub-process detail**: according to [koyasi777/mozkey](https://github.com/koyasi777/mozkey) documentation (`docs/security/offline_guarantee.md`), `mozc_server.exe`'s session layer (`src/session/zenz_*`) invokes `mozc_zenz_scorer.exe`, which manages a local `llama-server.exe` bound strictly to `127.0.0.1` on an ephemeral high port. Exact invocation flags and whether `mozc_zenz_scorer.exe` embeds or spawns `llama-server.exe` in the target commit are confirmed in Verification Item V2.
- **Profile and IPC isolation**: Mozc's Windows IPC (`IPCPathManager`) derives its Named Pipe endpoint and lock files from the product identifier (`kProductNameInEnglish`) and user profile directory. To guarantee zero collision with an existing desktop installation of Google Japanese Input, Mozc, or Mozkey on the user's PC, TRIMASEL's bundled `mozc_server.exe` must run with an isolated user profile directory and a TRIMASEL-private pipe namespace (verified in V2/V3).
- **Current wiring (checked 2026-12-09)**: `trimasel.exe` (`crates/trimasel-app`) connects every box of the diagram. One conversion engine serves the keyboard and the ASTAROT local protocol server: a `SharedEngine` around `ResilientEngine` with the bundled conversion server, or direct ASCII input when no bundle is found. The no-mode-switch layer and the local override store (`crates/trimasel-modeless`) sit in front of it as `ModelessEngine`. In Generic mode, committed text and editing keys go to `Win32SendInputEmitter` (`crates/trimasel-platform`); a build for another OS has no Generic delivery adapter and shows committed text on the keyboard only. The local protocol server (`crates/trimasel-protocol`) starts with the application and drives the same keyboard while an application's field is open; if its endpoint cannot be opened, TRIMASEL runs in Generic mode only. With a Mozkey scorer present, `ModelStore::check` (`crates/trimasel-models`) checks local files at startup. Only a verified model enables the Zenz launch setting. The consent, license, and data removal screens are in the keyboard's menu ([Section 3.9](#39-menu-private-typing-and-delivery-notices)). The keyboard still opens at its saved placement and ignores `anchor_pose` in `open_keyboard`. The menu cannot remove a downloaded model separately from other saved data. This wiring is checked with mock engines, a mock OpenVR runtime, and a real local protocol connection on Linux; it is not verified on Windows with SteamVR, because that needs a Windows PC with a headset.

### 4.2 Overlay rendering approach

TRIMASEL reuses the OpenVR patterns proven in ASTAROT's VR work (dynamic loading of `openvr_api.dll`, `IVROverlay` management, `ComputeOverlayIntersection` laser raycasting, grip-based repositioning) without depending on any ASTAROT code.

- **Why a dedicated 2D overlay renderer instead of off-screen browser capture**:
  - ASTAROT's VR settings panel captures an off-screen WebView2 window, which is suited to complex settings forms but introduces capture latency, higher memory overhead, and OS window-focus risks.
  - A VR keyboard requires low key-to-photon latency (<16 ms target), crisp real-time kanji candidate updates, and zero OS windows that could steal foreground focus in Generic mode.
- **Planned rendering pipeline**:
  - TRIMASEL renders the keyboard, preview bar, candidate strip, and the highlight of the hovered element on a Rust CPU 2D canvas ([D4](#d4-overlay-2d-rendering-stack), decided 2026-11-28), redrawing only on state or hover change and uploading frames to SteamVR through a platform overlay adapter (`IVROverlay::SetOverlayTexture` or `IVROverlay::SetOverlayRaw`).
  - Text shaping and Japanese glyph rasterization support full JIS/Unicode Japanese kanji, kana, punctuation, and Latin glyphs. On Windows v1, TRIMASEL loads Windows system fonts at runtime behind an abstract font-loader interface so Linux font discovery can be plugged in later ([D8](#d8-japanese-font-sourcing-for-the-overlay), decided 2026-11-28; [Section 4.7](#47-platform-boundaries-and-linux-portability)). If no font loads, Windows shows recovery instructions and TRIMASEL exits before opening the keyboard.
  - Because SteamVR and OpenVR run on Linux as well as Windows, the overlay layout, raycast interaction, and 2D rendering core do not depend on Windows-only graphics or windowing APIs.
  - Each hand has two small OpenVR overlays of its own: a beam (`trimasel.beam.left` / `trimasel.beam.right`, 0.25 m long) that follows the controller, and a pointer (`trimasel.pointer.left` / `trimasel.pointer.right`) placed at the hit point, 3 mm in front of the keyboard surface. The pointer is not drawn on the keyboard texture: it moves every frame, and a separate overlay moves by transform only, so the 1600 x 800 canvas is uploaded only when its content changes ([m2-overlay.md](m2-overlay.md) Section 4).

### 4.3 Mozc protocol client boundary

TRIMASEL communicates with `mozc_server.exe` using Mozc's native Protocol Buffers session protocol (`src/protocol/commands.proto`, [google/mozc](https://github.com/google/mozc/blob/master/src/protocol/commands.proto)) over Windows Named Pipes:

- **Session lifecycle**:
  - `CREATE_SESSION`: creates an isolated conversion session; returns `Output.id` (`session_id`).
  - `DELETE_SESSION`: releases the session using the session ID assigned by Mozc. The request omits the text around the cursor. Resetting the context uses `RESET_CONTEXT` within the session.
- **Key and command flow**:
  - `SEND_KEY`: sends `Input.key` (`KeyEvent`: `key_code`, `special_key`, `modifier_keys`) and optional `Input.context` (`preceding_text`, `following_text`) so Mozkey's Zenz scorer and Mozc's context converter can use surrounding text provided by ASTAROT.
  - `SEND_COMMAND`: sends explicit UI commands via `SessionCommand`: `SELECT_CANDIDATE`, `HIGHLIGHT_CANDIDATE`, `SUBMIT`, `REVERT`, `RESET_CONTEXT`, `TURN_ON_IME` (in Hiragana mode, right after `CREATE_SESSION`), and the command that Mozc requests in `Output.callback` (for example Zenz rescoring), sent after the requested delay ([Section 4.4](#44-engine-boundary-keeping-upstream-mozc-swappable)). Segment moves and resizes, conversion, and transliteration are sent as `SEND_KEY` key events instead (arrow keys, `Shift` + arrow keys of the MS-IME keymap, `Space`, `F10`, `F7`).
  - **Reserved commands**: `SWITCH_INPUT_MODE` and `COMMIT_RAW_TEXT` are not used by the current code (checked 2026-12-02). The no-mode-switch layer keeps Mozc in Hiragana mode and commits English text itself ([Section 3.6](#36-the-no-mode-switch-romaji-flow), [m3-modeless-romaji.md](m3-modeless-romaji.md) Section 3), so neither command is needed. They stay listed as options if the engine is driven differently later.
  - `GET_CONFIG` / `SET_CONFIG`: reads the server's config, writes TRIMASEL-owned settings into it, and sends it back, without touching any desktop IME config (the server runs on its isolated profile). The settings TRIMASEL owns are the keymap (`session_keymap = MSIME`), history learning (`history_learning_level`), and, for Mozkey only, live conversion and the Zenz switches (live correction, feedback learning, and the debounce delay). Every other field keeps the server's value; romaji input (`preedit_method`, default `ROMAN`) is not set by TRIMASEL.
- **Response handling (`Output`)**:
  - `Output.preedit`: ordered segments with text, reading, and `Annotation` (`UNDERLINE`, `HIGHLIGHT`, `NONE`), plus the cursor, for rendering the preview bar.
  - `Output.candidate_window`: candidate entries with stable IDs, display text, optional descriptions, the focused entry, and the total count.
  - `Output.result`: committed string ready for delivery or buffer append (only results of type `STRING`).
  - `Output.consumed`: whether the server used the key; an unused key goes to the target field.
  - `Output.callback`: a command that Mozc asks to be sent after a delay (for example Zenz rescoring); it sets `ConversionState::async_pending` ([Section 4.4](#44-engine-boundary-keeping-upstream-mozc-swappable)). Mozkey's Zenz live-correction state also sets `async_pending` and `zenz_applied`.
  - `Output.all_candidate_words` and `Output.status` are not read by the current code (checked 2026-12-02).

### 4.4 Engine boundary (keeping upstream Mozc swappable)

[ADR 0002](adr/0002-mozc-zenz.md) specifies an isolated upstream Mozc server with a fresh profile and local Zenz reordering of existing candidates only. Preserve the old profile on upgrade.

[ADR 0003](adr/0003-mozc-space-selection.md) adds the candidate position selected after Space to the comparison in ADR 0002. Keep Mozkey as the default until the existing checks pass and a repeat comparison confirms that the same keystrokes select the same position on both servers.

To ensure TRIMASEL can swap cleanly between Mozkey and upstream `google/mozc` (or another future local engine) without rewriting the UI, UX controller, or delivery layers, all conversion calls pass through an internal `ConversionEngine` interface:

```text
ConversionEngine (internal interface, crates/trimasel-conversion)
├── flavor() -> EngineFlavor { Mozkey, UpstreamMozc, AsciiFallback }
├── start() / stop() / health() -> EngineHealth
├── capabilities() -> EngineCapabilities { zenz_rescoring, live_conversion, kana_kanji }
├── create_session() -> SessionHandle
├── delete_session(session)
├── set_context(session, preceding_text, following_text)
├── set_field_hint(session, FieldHint)
├── key_delivered(session, KeyStroke)
├── text_discarded(session, text)
├── send_key(session, KeyStroke) -> ConversionState
├── send_action(session, EngineAction) -> ConversionState
│     (Convert, SelectCandidate(id), HighlightCandidate(id), Submit, Revert,
│      MoveSegment, ResizeSegment, TransliterateHalfAscii,
│      TransliterateKatakana, ResetContext)
├── next_async_delay(session) -> Option<AsyncDelay>
├── poll_async(session) -> Option<ConversionState>
├── zenz() -> Option<&mut dyn ZenzExtension>   (Mozkey only)
├── clear_user_history()                       (outside any session)
└── provided helpers: commit_candidate(session, id), revert(session),
      reset(session), settle_async(session, limit)
```

Fallible calls return `EngineResult<T>`; the diagram leaves that out.

- **Settings at construction**: `start()` takes no arguments. Each backend receives its settings when it is created; for example `MozcIpcBackend::new(MozcBackendConfig, supervisor, transport)` takes the server folder, the isolated profile, the pipe prefix, time limits, and Zenz settings. Zenz settings can be changed later through `ZenzExtension`.
- **Asynchronous updates by polling**: there is no subscription. When a step leaves an update pending (`ConversionState::async_pending`, for example Zenz rescoring that Mozc requests as a delayed callback), the caller asks `next_async_delay` how long to wait and then calls `poll_async`, which returns the new state when something the UI shows has changed. The UI loop polls from its own timer; `settle_async` polls until nothing is pending, for headless use and tests.
- **Session reset and learning history**: `EngineAction::ResetContext` makes the engine forget the conversion history and surrounding context of one session (Mozc `RESET_CONTEXT`). `SharedEngine` and `ResilientEngine` discard the context saved for replay when the session is recreated. `reset()` also explicitly calls `set_context` with empty strings. Neither deletes learning data. Deleting learning data is the separate trait method `clear_user_history()`, added in M3 because Mozc handles `CLEAR_USER_HISTORY` and `CLEAR_USER_PREDICTION` outside any session. "Clear learning history" ([Section 5.4](#54-learning-data-location-and-privacy)) is the menu item `変換の学習を消す` ([Section 3.9](#39-menu-private-typing-and-delivery-notices)). The keyboard calls `clear_user_history()` on its engine, which is a `ModelessEngine` in `trimasel.exe`. `ModelessEngine::clear_learning_history` then deletes TRIMASEL's override store, calls the same method on the engine it wraps, and returns the result of each part. `clear_user_history()` returns the first failure, and the menu shows whether everything was deleted. `MozcIpcBackend` sends both commands, `ResilientEngine` forwards the call to the primary engine (`Unavailable` while that engine is down), `AsciiFallbackEngine` returns `Ok` because it stores nothing, and the default implementation returns `Unsupported`.
- **Field kind**: `set_field_hint` tells the engine which kind of field a session types into. `FieldHint` is one typed enum in `crates/trimasel-conversion`. Conversion backends ignore the call (the default implementation returns `Ok`); the no-mode-switch layer uses it to prefer English in `ascii_preferred` fields and to keep direct and private fields away from conversion and learning. The local protocol turns its own `field_hint` value into this enum with an exhaustive `match`, so no layer reads the name a second time ([Section 4.5](#45-astarot-protocol-local-ipc)).
- **Keys the field received**: a key the engine leaves unused goes to the target field, for example `Backspace` with nothing composed. In Generic mode the keyboard then calls `key_delivered`, and the no-mode-switch layer updates its record of the text before the cursor ([m3-modeless-romaji.md](m3-modeless-romaji.md) Section 3). When you discard text the field refused, the keyboard calls `text_discarded`, and the layer takes that text out of the record. Conversion backends ignore both calls (the default implementations return `Ok`). The local protocol server makes neither, because it passes the field's real text to `set_context`.
- **One engine for two callers**: `SharedEngine` is a handle that the keyboard (UI thread) and the local protocol server (its own thread) both hold; each call takes a lock for its duration. `SharedEngine::start_in_background` starts the conversion server on a worker thread, and until it is ready the handle answers like `AsciiFallbackEngine`, so the overlay opens at once ([Section 3.7](#37-error-and-empty-states)). Two calls are answered differently while the conversion server is still starting: `health()` reports `Starting`, and `clear_user_history()` returns `Unavailable` instead of `AsciiFallbackEngine`'s `Ok`, so that it does not report a deletion that did not happen. If a caller stops the shared engine or installs a replacement during startup, the worker finishes starting its engine and stops it without installing it. `ModelessEngine` wraps such a handle and is itself a `ConversionEngine`: `TransliterateHalfAscii` flips the current word between English and Japanese, and `clear_user_history()` deletes the override store and then Mozc's learning data.
- **Shared IPC adapter**: `MozcIpcBackend` (`crates/trimasel-mozc`) implements the `commands.proto` Named Pipe client and maps Mozc's `Output` into TRIMASEL's normalized `ConversionState`.
- **Mozkey vs upstream Mozc difference**: both servers speak the same core `commands.proto` session protocol. Mozkey-specific knobs (Zenz scorer launch, Zenz config fields, scorer health monitoring) live behind an optional `ZenzExtension` capability in the Mozc adapter. To test the upstream `google/mozc` fallback, replace the bundled `mozc_server.exe` and disable `ZenzExtension`. The UI, no-mode-switch layer, ASTAROT protocol and generic delivery remain unchanged.

### 4.5 ASTAROT protocol (local IPC)

**Windows outbound input (Protocol 2, ASTAROT ADR-044).** For each fresh, non-private Generic conversion commit, TRIMASEL checks the current user's ASTAROT input pipe and nonce. It opens a new connection, verifies the ready greeting, sends one LF-terminated JSON input frame and reads one reply. The busy-pipe wait and the entire exchange each have a one-second limit. Queue admission completes delivery for TRIMASEL. Missing or unverified receivers and explicit rejections leave delivery to the original focused field. An uncertain result after writing suppresses both retry and field delivery. Forwarded keys, private typing, field retries, review messages and dedicated v1 fields bypass this route. ASTAROT manages its listener independently.

**Optional text review.** The `--astarot-review` flag starts a separate [ADR-041](https://github.com/kein5/astarot/blob/main/docs/adr/adr-041-trimasel.md) receiver for ASTAROT 0.11.0. On Linux both ends check the peer UID at `$XDG_RUNTIME_DIR/trimasel/astarot.sock`. On Windows the user-only pipe `\\.\pipe\trimasel-astarot-<SID>` advertises a fresh nonce published in `%LOCALAPPDATA%\TRIMASEL\astarot.nonce`. Each connection accepts one review request of up to 256 KiB before LF. A positive reply means the text entered the in-memory queue (eight waiting plus one on screen). The receiver never opens a field or submits a message. If the original text contains a Unicode control character (Cc) or a line or paragraph separator (U+2028 or U+2029), the entire message is limited to review and discard. This integration is outside the 1.0.0 release criteria.

[ASTAROT PR #2203](https://github.com/kein5/astarot/pull/2203) uses only the conversion engine for a message field. The shipping UI and the overlay protocol below remain unconnected. Explicit selection on Windows supplies absolute server and private profile paths and disables history and Zenz. A host setting of `history_learning = false` keeps history off across settings changes. Switching back to system input or losing the connection releases the session and stops the server group.

ASTAROT mode defines a small, versioned, local-only protocol so ASTAROT (and any other future VR application) keeps only a thin receiver. M5 implements version `v1` in `crates/trimasel-protocol`, and [m5-local-protocol.md](m5-local-protocol.md) is the wire reference with every field, limit, and error code. This section follows that implementation (updated 2026-12-02). Where the original section and [Issue #10](https://github.com/kein5/trimasel/issues/10) differed, M5 followed Issue #10 ([m5-local-protocol.md](m5-local-protocol.md) Section 5 lists the changes).

#### Transport and framing

- **Windows transport (decided 2026-11-28, [D3](#d3-transport-for-the-astarot-local-protocol))**: Windows Named Pipe scoped to the current user (`\\.\pipe\trimasel-ipc-v1-<user-sid>`) with a DACL restricting access to the current Windows user only. This choice applies to the Windows transport layer; the protocol itself is not Windows-specific. On Linux and other Unix systems, M5 uses the socket file `$XDG_RUNTIME_DIR/trimasel/ipc-v1.sock`.
- **Framing (transport-independent)**: one UTF-8 JSON object per line (newline-delimited JSON, NDJSON), at most 1 MiB per frame. M5 chose NDJSON rather than a length prefix because scripts can use it and a malformed frame does not break the stream. Every frame carries the protocol version (`"v": 1`) and a `"type"`; fields a peer does not know are ignored. Keeping framing independent of the transport allows Linux implementations to substitute a Unix domain socket without changing message schemas or session behavior ([Section 4.7](#47-platform-boundaries-and-linux-portability)).

#### Message catalogue

Fields marked `?` are optional.

| Message | Direction | Key fields | Purpose |
|---|---|---|---|
| `hello` | Client → TRIMASEL | `client_name`, `client_version?`, `capabilities?` | First message on a connection. |
| `welcome` | TRIMASEL → Client | `protocol_version`, `server_version`, `engine_status` (`ready` \| `starting` \| `degraded`), `capabilities` | Confirm connection and report readiness. |
| `open_keyboard` | Client → TRIMASEL | `session_id` (chosen by the client), `request_id?`, `field_id`, `initial_text?`, `cursor_pos?`, `selection_end?`, `field_hint?` (`chat` \| `search` \| `multiline` \| `ascii_preferred` \| `ascii_only` \| `url` \| `password`), `purpose?`, `max_length?`, `anchor_pose?` | Request the keyboard for a specific input field with existing text and cursor context. `purpose` is a label; `anchor_pose` is a pose in SteamVR's standing tracking space. |
| `keyboard_opened` | TRIMASEL → Client | `session_id`, `request_id?` | Acknowledge that the keyboard is visible and bound to the field. |
| `composition_update` | TRIMASEL → Client | `session_id`, `preedit`, `segments`, `active_segment`, `cursor` | Optional live preview while composing (clients may ignore it if they only handle commits). Not sent for `password`, `ascii_only`, or `url` fields. |
| `commit` | TRIMASEL → Client | `session_id`, `commit_id`, `text`, `edit_mode` (`insert_at_cursor` \| `replace_selection` \| `replace_all`), `submit_field` (`bool`), `cursor_pos?` | Deliver committed text to the client field; `submit_field: true` indicates the user pressed final Send/Enter. `cursor_pos` places the cursor after `replace_all`. |
| `commit_ack` | Client → TRIMASEL | `session_id`, `commit_id`, `accepted`, `updated_text?`, `updated_cursor_pos?` | Confirm receipt and refresh surrounding context for subsequent sentences. |
| `close_keyboard` | Client → TRIMASEL | `session_id`, `reason` (`field_closed` \| `app_hidden` \| `user_action`) | Tell TRIMASEL to dismiss the keyboard for this session. |
| `keyboard_closed` | TRIMASEL → Client | `session_id`, `reason` (`submitted` \| `user_dismissed` \| `cancelled` \| `client_closed` \| `superseded`), `has_draft` | Notify client that the keyboard session ended. |
| `ping` / `pong` | Bidirectional | `ts_ms` | Detect dead peers cleanly (TRIMASEL pings a client that has been silent for 10 s). |
| `error` | Bidirectional | `code`, `message`, `session_id?`, `request_id?`, `recoverable` | Structured error reporting (`unsupported_version`, `busy`, `invalid_field`, `engine_unavailable`, `invalid_message`, `handshake_required`, `unknown_session`, `unknown_commit`, `frame_too_large`). |

**`field_hint` values.** `chat` (the default), `search`, and `multiline` use normal composition. `ascii_preferred` makes English the default for every word while Japanese stays one press away. `ascii_only` and `url` type keys directly without conversion (`ascii_only` accepts printable ASCII only). `password` turns on private mode ([Section 5.4](#54-learning-data-location-and-privacy)). `ascii_only` and `url` come from [Issue #8](https://github.com/kein5/trimasel/issues/8); the M3 and M5 code (2026-12-01) accepts them together with the other five values. The local protocol rejects any other value with `invalid_message` (`recoverable: true`): the connection stays open and the client can send `open_keyboard` again with a known value. Since 2026-12-09 this is the only rule. The no-mode-switch layer used to read an unknown name as `chat`; that reading was removed, and the layer now receives the typed `FieldHint` from the protocol ([Section 4.4](#44-engine-boundary-keeping-upstream-mozc-swappable)). An unknown value is rejected rather than treated as `chat` because a field kind this version does not know may be one that must not be converted or learned, such as a new kind of secret field. [ADR 0001](adr/0001-reject-unknown-field-hint.md) records the options.

#### Session lifecycle and what ASTAROT must provide

1. **Startup / discovery**: ASTAROT connects to TRIMASEL's local endpoint, sends `hello`, and waits for `welcome` (it may optionally launch `trimasel.exe` if configured and not already running).
2. **Opening**: when the user focuses a text box in ASTAROT's VR UI, ASTAROT sends `open_keyboard` with a `session_id` it has never used successfully on this connection, the field's current text, cursor offset, and `field_hint`.

   Reuse returns `invalid_field` and leaves the current session open. Send each `commit_ack` on the connection that received the commit.
3. **Typing and committing**: TRIMASEL handles all laser input, composition, candidate selection, and Zenz context correction (feeding up to 256 characters of `initial_text` before `cursor_pos` into Mozc's `preceding_text`, and after it into `following_text`, unless the field is typed directly: `password`, `ascii_only`, or `url`). On commit, TRIMASEL sends `commit`; ASTAROT applies the text to its field, optionally triggers send if `submit_field` is true, and replies with `commit_ack`.

   Retry and discard apply only to the field and the exact retry list at the time the notice appeared. If either changes before the action takes effect, TRIMASEL cancels the action. Check the updated notice and press again if any text remains.

   If the client refuses a commit without returning `updated_text`, the preview hides the text before the cursor. The composition and retry notice remain visible. A successful retry alone does not restore the preview context. TRIMASEL restores it when it can apply a newer field snapshot.

   If the client accepts an edit without returning the field text and an older snapshot arrives later, TRIMASEL ignores that snapshot. It hides the preview context and suspends whole-field replacements by `Backspace` and `Delete` until it can apply a snapshot newer than the accepted edit.
4. **Closing and disconnects**: either side can close the session cleanly. Only one active session owns the keyboard at a time; a new `open_keyboard` from any client supersedes the current session (its client receives `keyboard_closed` with `reason: "superseded"`). If a client disconnects or stays silent for 30 s, TRIMASEL ends its session (`client_closed`) and keeps serving other clients without crashing.
5. **Boundary on ASTAROT**: ASTAROT only needs to provide (a) connection management, (b) `open_keyboard` / `close_keyboard` triggers from its text fields, and (c) applying `commit` payloads and returning `commit_ack`. ASTAROT does not render candidates, manage romaji, or talk to Mozc.

### 4.6 Generic mode (Unicode key input)

In Generic mode, TRIMASEL sends committed text to the focused Windows control. For Unicode Edit and supported Rich Edit controls, it sends one undoable UTF-16 string with `EM_REPLACESEL`. If the call fails, it reports the failure without automatically sending the text again. Other targets use `SendInput`.

For a standard Unicode EDIT, TRIMASEL first checks whether the whole run of text fits after replacing the selection. It queries only the limit, text length and selection offsets. If the run would exceed the limit or the check fails, the selection stays intact and the unsent text waits for a manual retry. This check does not apply to Rich Edit.

For controls that accept direct text, TRIMASEL checks the selection before each editing key. Before the next input it checks that the same field still has focus and that the caret or selection changed as expected. Delete can leave the caret in place, so it also checks that the text length decreased. If it cannot confirm the change, only the unsent part of the commit waits for retry. It never repeats an injected key. See [editing key order](m4-generic-delivery.md#decision-628).

- **SendInput path**
  - For each committed UTF-8 string, encode to UTF-16 code units.
  - Emit paired `INPUT_KEYBOARD` records with `wVk = 0`, `wScan = code_unit`, and `KEYEVENTF_UNICODE` (down, then down + `KEYEVENTF_KEYUP`).
  - Supplementary Unicode characters outside the Basic Multilingual Plane (emojis, rare CJK) are split into UTF-16 High/Low surrogate pairs and emitted as sequential code-unit events, as required by Win32 `SendInput` ([Microsoft Learn: `KEYBDINPUT`](https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-keybdinput)).
  - Editing keys pressed outside composition are sent as standard virtual-key `SendInput` events (`VK_BACK`, `VK_RETURN`, `VK_TAB`, `VK_LEFT`, `VK_RIGHT`, `VK_HOME`, `VK_END`, `VK_DELETE`; Issue #9). Implementation details: [docs/m4-generic-delivery.md](m4-generic-delivery.md).
  - `trimasel.exe` owns no focusable foreground window (or marks any diagnostic window `WS_EX_NOACTIVATE`) so interacting with the VR overlay never steals Windows keyboard focus from the target app.
- **Known limits of Generic mode (stated plainly)**:
  1. **No in-app composition display**: the target application does not see preedit text or underlines; all composition occurs on TRIMASEL's overlay until commit.
  2. **Foreground focus dependency**: `SendInput` targets the global foreground window. If another desktop window steals focus or the in-game text box loses focus, input lands in the wrong window or is dropped ([Microsoft Learn: `SendInput`](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendinput)).
  3. **UIPI (User Interface Privilege Isolation)**: Windows silently blocks `SendInput` from a standard-user process to an elevated (Administrator) window. TRIMASEL will not require Administrator privileges; typing into elevated windows is unsupported in Generic mode.
  4. **Per-app input quirks**: applications that read keyboards via DirectInput or Raw Input instead of `TranslateMessage`/`WM_CHAR` ignore `KEYEVENTF_UNICODE`. Some game engines (including specific Unity or Chromium text widgets) may drop rapid bursts if events are not paced slightly, mishandle surrogate pairs, or interfere if the user's Windows OS IME is left active on that window.
  5. **No surrounding field context**: TRIMASEL cannot read text already present in the target field, so Zenz context correction only sees text committed during the current TRIMASEL session.

### 4.7 Platform boundaries and Linux portability

Windows + SteamVR is the v1 implementation target, under an explicit design condition recorded on 2026-11-28: **leave room for a future Linux implementation**. All OS-dependent mechanisms must live behind platform boundaries so that the conversion controller, no-mode-switch UX logic, ASTAROT protocol logic, and 2D keyboard layout/rendering core remain OS-independent.

| Concern | OS-independent core | Windows v1 adapter | Future Linux adapter |
|---|---|---|---|
| **Process supervision** | Child lifecycle state machine (`start`, `stop`, restart backoff, orphan prevention) | Windows Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) | `PR_SET_PDEATHSIG` / process group or PID-fd supervision |
| **ASTAROT local protocol** | Versioned UTF-8 JSON framing and session state machine | Windows Named Pipe (`\\.\pipe\trimasel-ipc-v1-<user-sid>`) with current-user DACL ([D3](#d3-transport-for-the-astarot-local-protocol)) | Unix domain socket (for example under `$XDG_RUNTIME_DIR/trimasel/`) |
| **Mozc session IPC** | Protobuf `commands.proto` client and `ConversionEngine` mapping | Windows Named Pipe transport | Unix domain socket transport (matching Mozc's native Linux IPC) |
| **Generic text injection** | `TextEmitter` boundary receiving committed UTF-8 strings and control keys | Win32 `EM_REPLACESEL` / `SendInput` (`KEYEVENTF_UNICODE` + surrogate pairs) ([D7](#d7-generic-mode-clipboard-paste-fallback)) | OS-appropriate Linux input backend (for example X11/Wayland/uinput) |
| **Font loading** | `FontProvider` abstraction supplying font bytes/faces to the 2D text layout layer | Runtime Windows system font loader (Yu Gothic UI, Meiryo, Segoe UI) ([D8](#d8-japanese-font-sourcing-for-the-overlay)) | Linux system font discovery (for example Fontconfig) |
| **Overlay & VR runtime host (`VrBackend`)** | Overlay state, key geometry, laser raycast math, and thin Rust CPU 2D canvas over `tiny-skia` + `cosmic-text` ([D4](#d4-overlay-2d-rendering-stack), [D15](#d15-cpu-2d-canvas-implementation-stack)); `VrBackend` abstraction designed from M2 for both OpenVR and OpenXR ([D16](#d16-openvr-and-openxr-boundary-vrbackend)) | Runtime `openvr_api.dll` loader and Windows texture/raw submission (OpenVR v1) | Runtime `libopenvr_api.so` loader (OpenVR) or OpenXR overlay extension (`XR_EXTX_overlay` / Monado / WiVRn) |
| **Storage paths** | Logical roots (`profile`, `models`, `config`) | `%LOCALAPPDATA%\trimasel\` | XDG base directories (`$XDG_CONFIG_HOME`, `$XDG_DATA_HOME`) |

Key constraints enforced by this boundary:

1. **Protocol independence**: D3 selects Windows Named Pipes for Windows only. Message schemas, UTF-8 JSON framing, and session semantics carry zero Windows-specific assumptions so Linux can swap in a Unix domain socket directly.
2. **Font abstraction**: D8 loads Windows system fonts behind a `FontProvider` boundary rather than calling Win32/DirectWrite font APIs from UI or layout code, keeping the door open for Linux font configuration.
3. **OpenVR without Windows-only core coupling**: because SteamVR and OpenVR run on Linux as well, the overlay interaction loop and CPU 2D canvas do not bind to Windows-only graphics or windowing APIs.

## 5. Conversion design

### 5.1 Mozkey bundling shape

Based on [koyasi777/mozkey](https://github.com/koyasi777/mozkey) documentation, a Windows Mozkey conversion bundle consists of:

- `mozc_server.exe`: Mozkey-built conversion server containing the session layer (`src/session/zenz_*`), romaji composer, converter, and OSS system dictionary (embedded or side-by-side `.data`, confirmed in V2).
- `mozc_zenz_scorer.exe`: local helper binary bridging `mozc_server.exe` to the Zenz inference backend.
- `llama-server.exe`: local `llama.cpp` inference server managed by the scorer on `127.0.0.1`.
- Zenz GGUF model file (for example `zenz-v3.2-small-Q5_K_M.gguf` or verified target version): stored in TRIMASEL's user model directory after explicit on-demand download consent ([D2](#d2-zenz-model-distribution-strategy), decided 2026-11-28).

**Compute placement**: SteamVR and VR games rely heavily on GPU frame timing. TRIMASEL targets **CPU-only inference** for the small GPT-2-class Zenz model by default so neural rescoring does not compete with VR compositor VRAM or cause frame drops. Actual CPU latency and memory footprint are measured in Verification Item V3.

### 5.2 Dictionary and data files

- **System dictionary**: built from Mozc's open-source dictionary (`src/data/dictionary_oss/`). Google Japanese Input's proprietary dictionary is not available in Mozc and is not used.
- **Custom / user dictionary**: stored locally in TRIMASEL's profile folder so users can add VR slang, friend names, or custom readings without touching any desktop IME dictionary.
- **No-mode-switch English lexicon**: a compact list of English words with no frequency data (`crates/trimasel-modeless/data/english.txt`, compiled into the `trimasel-modeless` crate), used together with TRIMASEL's per-user override store. Words whose letters also read as natural romaji carry a marker: `+` for words that are English in practice, `?` for words whose kana reading is also common Japanese ([m3-modeless-romaji.md](m3-modeless-romaji.md) Sections 2 and 8). The list was written for TRIMASEL by topic and is covered by TRIMASEL's MIT License.
  - **Maintainer decision ([Issue #8](https://github.com/kein5/trimasel/issues/8), 2026-12-02)**: keep this hand-written list and add words topic by topic as needed. No external word list is adopted.

### 5.3 Zenz model handling

The [upstream comparison](../tools/local-zenz/README.md) runs the same verified model in a separate CPU process built with unmodified llama.cpp v0.7.0. When typing pauses at the end of a kana reading or the user requests conversion, Mozc supplies candidates. Zenz can promote an exact match for the focused segment only. Resuming typing restores the reading before applying the edit. The original Mozc ID controls selection and learning. The packaged default remains Mozkey.

- Every Zenz model version supported by TRIMASEL is pinned by exact upstream repository, commit/revision, filename, byte size, and SHA-256 checksum.
- Models are downloaded on demand ([D2](#d2-zenz-model-distribution-strategy), decided 2026-11-28): TRIMASEL displays the model name, download size, and license and requires explicit user consent before starting any network request.
- Model files are verified against their pinned SHA-256 checksum before loading into `llama-server.exe`.
- If no model is present (first launch before consent, offline install without model, or user opt-out), TRIMASEL runs `mozc_server.exe` with Zenz correction disabled rather than blocking Japanese input.

### 5.4 Learning data location and privacy

The [upstream validation build](../tools/upstream-mozc/README.md) uses a separate `profile/mozc-upstream` directory. It never imports the Mozkey profile. Removing all data covers both directories.

- **Dedicated storage root**: all mutable conversion and preference data lives under a TRIMASEL-owned directory (for example `%LOCALAPPDATA%\trimasel\`):
  - `profile\mozc\`: isolated Mozc/Mozkey user profile (user history DB, user dictionary, Mozc config).
  - `profile\overrides.json`: TRIMASEL's local Japanese/English override preferences (JSON with `"format": "trimasel-overrides"`, version 1; at most 2,000 entries; written atomically). An entry is written only when the user commits a word in a language they chose themselves, and holds the word, the chosen language, a count, and a change order, with no time stamps ([m3-modeless-romaji.md](m3-modeless-romaji.md) Section 4).
  - `models\`: verified Zenz model files (if downloaded on demand).
  - `phrases.txt` (optional). The user saves one plain-text phrase per line in UTF-8, up to 140 Unicode scalar values per phrase and 64 KiB per file. The keyboard ignores blank lines and trims surrounding whitespace. It rejects control characters within lines and Unicode line and paragraph separators. It never collects phrases from history. Clearing learning keeps this file.
  - `config.json`: placement, laser, key repeat, haptics, language, font, and conversion settings.
- **Privacy guarantees**:
  - Typed text, preedit buffers, surrounding field context, and learning databases never leave the device.
  - Mozkey already replaces Mozc's usage statistics and crash reporting with no-op implementations (`docs/security/offline_guarantee.md`); TRIMASEL never turns usage statistics on and never transmits logs containing typed content. The only usage-statistics field left in `config.proto` (`GeneralConfig.upload_usage_stats`) is used only on Android and defaults to `false`; TRIMASEL does not set it (checked 2026-12-02).
  - **Password / private mode**: when ASTAROT sets `field_hint: "password"` (or the user toggles Private mode manually), TRIMASEL bypasses kana-kanji conversion and Zenz scoring, types direct ASCII, and writes nothing to learning history.
  - **User control**: "Clear learning history" is the item `変換の学習を消す` in the keyboard's menu ([Section 3.9](#39-menu-private-typing-and-delivery-notices)). It removes both Mozc's learning data (`CLEAR_USER_HISTORY` and `CLEAR_USER_PREDICTION`, [Section 4.4](#44-engine-boundary-keeping-upstream-mozc-swappable)) and TRIMASEL's override store. It takes two presses in the menu: the item opens a confirmation screen, and `消す` (delete) on that screen removes the data.

## 6. Licence ledger

The validation server uses [Mozc 3.35.6354](https://github.com/google/mozc/blob/0136c35782536cb43d710575c311cd4185982738/LICENSE) (2026-10-27) under the Mozc and dictionary terms below. Audit the linked libraries before packaging.

Fetch [pstack skills](agent-tools.md) separately for development. The Windows package excludes them.

The repository includes [Impeccable](https://github.com/pbakaus/impeccable) for development only. Keep its [Apache 2.0 license](../skills/impeccable/LICENSE) and the [MIT notices for platform-design-skills and modern-screenshot](../skills/impeccable/NOTICE.md) with the skill. The Windows package excludes it.

Every third-party component named in this design is recorded below. No component is adopted or bundled until its "Still needs checking" items are resolved and written into `NOTICE.md`. Entries marked "(V1 verified 2026-11-29)" reflect primary-source findings from [Issue #2](https://github.com/kein5/trimasel/issues/2) (a reading of license texts and primary sources, not legal advice).

| Component | Role in TRIMASEL | Known license | Source | Still needs checking |
|---|---|---|---|---|
| **TRIMASEL** | Standalone VR keyboard application | MIT (`Copyright (c) 2026 Keisuke Namba`) | [LICENSE](../LICENSE) | Confirm compatibility of all bundled components with MIT distribution. |
| **koyasi777/mozkey** | First-candidate conversion server (`mozc_server.exe`, `src/session/zenz_*`, `mozc_zenz_scorer.exe`) | **BSD-3-Clause**. The upstream LICENSE explicitly covers Mozkey contributions. | [v1.4.0](https://github.com/koyasi777/mozkey/blob/1e1e7e4/LICENSE) (`1e1e7e4`, released 2026-12-13), [fork](https://github.com/kein5/mozkey/commit/5381ecda) | The maintainer approved a 14-day exception on 2026-12-18 to move directly to the latest stable release. Disable English exceptions, preset updates and external dictionaries. Exclude daily, Qt tools, the model and prebuilt servers. |
| **Romaji tables** | Embedded in the server | Simplified-AZIK, Shingetsu, Seoto and Seoto Plus use MIT. Both Seoto tables also carry a Google BSD notice. | [v1.4.0](https://github.com/koyasi777/mozkey/tree/1e1e7e4/src/gui/config_dialog/roman_table_presets) | Retain all four notices in [Section 3.3](../NOTICE.md). |
| **google/mozc** (and `dictionary_oss`) | Upstream base of Mozkey and fallback conversion engine | BSD-3-Clause (`Copyright 2010-2018, Google Inc.`); `src/data/dictionary_oss/` requires **IPAdic (NAIST)** and **ICOT ("NO WARRANTY")** notices; Okinawa dictionary is public domain (V1 verified 2026-11-29). | [github.com/google/mozc](https://github.com/google/mozc) (`src/data/dictionary_oss/README.txt`) | Ship NAIST and ICOT notices with binaries (compiled dictionary data inside `mozc_server.exe` counts); if fallback is used, pin a commit >=14 days old. |
| **mozc-ffi** | Evaluation only, no dependency or binary added | BSD-3-Clause plus embedded Mozc and dictionary terms | [v0.3.0](https://github.com/Malorn44/mozc-ffi/blob/v0.3.0/LICENSE), [notices](https://github.com/Malorn44/mozc-ffi/blob/v0.3.0/THIRD_PARTY_NOTICES.md) | Released 2026-11-13. Before adoption, verify all linked libraries and Rust dependencies and reproduce required notices. |
| **Zenz model** (`Miwa-Keita/zenz-v3.2-small-gguf`) | Optional local GPT-2-class neural model for kana-kanji context correction (downloaded by the user on demand, not bundled) | **`CC-BY-SA-4.0`** (V1 verified 2026-11-29 at revision `ef3e66e`; base model `ku-nlp/gpt2-small-japanese-char`, `CC-BY-SA-4.0`). Mozkey's `Apache-2.0` entry is outdated. | [huggingface.co/Miwa-Keita/zenz-v3.2-small-gguf](https://huggingface.co/Miwa-Keita/zenz-v3.2-small-gguf) (pinned revision `ef3e66e3665fe6a19598e6578e9b88a994b647fd`, 2026-11-07; passes 14-day rule) | Implement [D2](#d2-zenz-model-distribution-strategy) consent-based download from Hugging Face revision `ef3e66e` with the attribution text and four placement sites in [Section 6.2](#62-zenz-attribution-text-and-placement); never fetch from Mozkey's repository or MSI; re-verify on every model update. |
| **Mozkey libraries** | Server and launcher use Abseil and WIL. Server also links protobuf and utf8_range. Scorer uses Windows APIs. | Abseil 20260107.1 Apache-2.0, WIL 1.0.230629.1 and libc++ excerpts MIT, protobuf 34.1 BSD-3-Clause, utf8_range MIT | [Fork pins](https://github.com/kein5/mozkey/blob/5381ecda/src/MODULE.bazel), each archive's LICENSE, WIL ThirdPartyNotices.txt and protobuf third_party/utf8_range/LICENSE. [Notices](../NOTICE.md) §3.2 | Verified native Windows x64 Bazel link inputs and imports on 2026-12-18. zlib is a build tool dependency only. |
| **Generated data** | Server dictionary and accessibility data | Japanese Usage Dictionary 2025-01-25 BSD-2-Clause, Tamachi MIT notice retained, Japan Post permits free redistribution of both datasets | [Usage license](https://github.com/hiroyuki-komatsu/japanese-usage-dictionary/blob/2025-01-25/LICENSE), [credits](https://github.com/kein5/mozkey/blob/5381ecda/src/data/installer/credits_en.html), [postal](https://www.post.japanpost.jp/service/search/zipcode/download/readme.html), [office](https://www.post.japanpost.jp/service/search/zipcode/download/office/readme.html) | Check `//dictionary:zip_code_data` when updating the OSS inputs. |
| **llama.cpp** | CPU inference, no UI assets or TLS library | MIT including cpp-httplib, nlohmann/json, rotate-bits, sgemm, YaRN and ggllm.cpp. xxHash BSD-2-Clause. SHA-1, SHA-256, Base64, stb_image, miniaudio and subprocess.h public domain | [github.com/ggml-org/llama.cpp](https://github.com/ggml-org/llama.cpp) (`v0.7.0` `620d222`, released 2026-10-15; passes 14-day rule), [notices and source paths](../NOTICE.md) §4 | 2026-12-18 Windows x64 MSVC build with both Mozkey patches. Ninja link inputs and imports confirmed zero UI assets and no TLS libraries. |
| **OpenVR SDK / API** (`ValveSoftware/openvr`) | SteamVR overlay and controller pose/intersection API | BSD-3-Clause | [github.com/ValveSoftware/openvr](https://github.com/ValveSoftware/openvr) | **Decided in M2 (2026-12-01)**: `openvr_api.dll` is loaded at run time from the SteamVR installation and is not redistributed. The FFI declarations in `crates/trimasel-openvr/src/ffi.rs` follow SDK v2.15.6 headers (2026-03-27); no SDK file is included. The BSD-3-Clause notice is in `NOTICE.md` Section 7 as a precaution ([m2-overlay.md](m2-overlay.md) Section 6). |
| **Meltype** (`yksr-melt/Meltype`) | UX inspiration only (no-mode-switch romaji idea) | GPL-3.0 | [github.com/yksr-melt/Meltype](https://github.com/yksr-melt/Meltype) | **Not adopted.** Ensure zero code, models, or dictionaries are copied (clean-room implementation only). |
| **Overlay Japanese fonts** | Rendering Japanese kanji/kana glyphs on the overlay | Windows system fonts loaded at runtime (no bundling in v1) | [D8](#d8-japanese-font-sourcing-for-the-overlay) (decided 2026-11-28) | No font is bundled in v1; loaded behind an abstract `FontProvider` for Linux portability. M2 reads `%WINDIR%\Fonts` and the per-user folder `%LOCALAPPDATA%\Microsoft\Windows\Fonts`. If an OFL-1.1 font is bundled later, record its name, version, and license text in `NOTICE.md`. |
| **Rust crates of the M1 conversion core** (`prost` 0.14.6, `windows-sys` 0.61.2, and their dependencies) | Protobuf encoding and Win32 bindings in `trimasel.exe` | Apache-2.0 (`prost`, `prost-derive`); MIT (`bytes`); MIT OR Apache-2.0 (others); `unicode-ident` adds Unicode-3.0 (checked 2026-12-01 from crates.io metadata) | Versions, release dates, and licenses: [m1-conversion-core.md](m1-conversion-core.md) Section 5 | Apache-2.0 and Unicode-3.0 texts are in `NOTICE.md` (M6, 2026-12-01). The crates added in M2–M5 are in its Rust crates table (Section 2, 2026-12-01); a unit test compares the table with `Cargo.lock`. |
| **Rust crates of the M2 overlay** (`tiny-skia` 0.12.0, `cosmic-text` 0.19.0, `libloading` 0.9.1, `serde` 1.0.229, `serde_json` 1.0.154, and their dependencies) | CPU 2D canvas, text shaping, runtime loading of `openvr_api`, and settings in `trimasel.exe` | BSD-3-Clause (`tiny-skia`, `tiny-skia-path`); BSD-2-Clause (`arrayref`); ISC (`libloading`); Zlib (`slotmap`); Apache-2.0 (`unicode-linebreak`); `self_cell` used under Apache-2.0 (not GPL-2.0-only); MIT or MIT OR Apache-2.0 (others) (checked 2026-12-01 from crates.io metadata) | Versions, release dates, and licenses: [m2-overlay.md](m2-overlay.md) Section 6 | Listed with their notices in `NOTICE.md` Section 2 (2026-12-01). |
| **Microsoft Visual C++ runtime** | Static CRT for all five x64 executables | Microsoft toolchain terms | [Build settings](m1-conversion-core.md) and [Microsoft /MT](https://learn.microsoft.com/en-us/cpp/build/reference/md-mt-ld-use-run-time-library) | Verify the MSVC build on Windows. The ZIP rejects VC runtime DLLs and imports. |
| **Rust crates of the M5 local protocol** (`serde` 1.0.229, `serde_json` 1.0.154, and their dependencies `serde_core`, `serde_derive`, `itoa`, `memchr`, `zmij`, `syn` 3.0.10) | JSON encoding of the ASTAROT local protocol in `trimasel.exe` | MIT OR Apache-2.0; `memchr` Unlicense OR MIT; `zmij` MIT (checked 2026-12-01 from crates.io metadata and the packaged license files) | Versions, release dates, and licenses: [m5-local-protocol.md](m5-local-protocol.md) Section 7 | Listed with their notices in `NOTICE.md` Section 2 (2026-12-01); `serde_derive` and `syn` are marked as build only. |
| **English lexicon** (`crates/trimasel-modeless/data/english.txt`) | Assisting no-mode-switch English/Japanese decision | **MIT** as part of TRIMASEL (M3, 2026-12-01): written for TRIMASEL by topic; not copied or derived from any third-party word list | [m3-modeless-romaji.md](m3-modeless-romaji.md) Section 8 | None: the list has no third-party data, and `NOTICE.md` Section 7 records that no separate notice is needed. By maintainer decision ([Issue #8](https://github.com/kein5/trimasel/issues/8), 2026-12-02), TRIMASEL keeps this hand-written list, adds words topic by topic, and adopts no external word list ([Section 5.2](#52-dictionary-and-data-files)). |
| **actions/checkout 7.0.1, Cocogitto 7.0.0, cargo-deny 0.22.2, mise 2026.11.14, mise-action 5.4.0** | Development and CI. No tools ship in the ZIP. | MIT (checkout, Cocogitto, mise, mise-action), Apache-2.0 (cargo-deny) | [checkout](https://github.com/actions/checkout/blob/v7.0.1/LICENSE), [Cocogitto](https://github.com/cocogitto/cocogitto/blob/7.0.0/LICENSE), [cargo-deny](https://github.com/EmbarkStudios/cargo-deny/blob/0.22.2/LICENSE-APACHE), [mise](https://github.com/jdx/mise/blob/v2026.11.14/LICENSE), [mise-action](https://github.com/jdx/mise-action/blob/v5.4.0/LICENSE) | If redistributed, retain MIT notices and include the Apache license, applicable notices and modification statements. |
| **Gitleaks 8.30.1, hk 2.14.0, actionlint 1.7.12, OSV-Scanner 2.7.1, ShellCheck 0.11.0** | Standalone development and CI tools outside the ZIP. | MIT (Gitleaks, hk, actionlint), Apache-2.0 (OSV-Scanner), GPL-3.0 (ShellCheck) | [Gitleaks](https://github.com/gitleaks/gitleaks/blob/v8.30.1/LICENSE), [hk](https://github.com/jdx/hk/blob/v2.14.0/LICENSE), [actionlint](https://github.com/rhysd/actionlint/blob/v1.7.12/LICENSE.txt), [OSV-Scanner](https://github.com/google/osv-scanner/blob/v2.7.1/LICENSE), [ShellCheck](https://github.com/koalaman/shellcheck/blob/v0.11.0/LICENSE) | On redistribution retain MIT notices, include the Apache license, notices and change statements, and provide GPL terms and corresponding source for ShellCheck binaries. |

### 6.1 V1 license audit findings and handling rules (2026-11-29)

Verification Item V1 ([Issue #2](https://github.com/kein5/trimasel/issues/2)) completed on 2026-11-29 and established the following verified facts and operational rules:

1. **Zenz license is `CC-BY-SA-4.0`**:
   - On 2026-11-07 (commit `ef3e66e`), the author (`Miwa-Keita`) updated `Miwa-Keita/zenz-v3.2-small-gguf`'s `README.md` metadata from `apache-2.0` to `cc-by-sa-4.0`. Mozkey's `Apache-2.0` notice copied the earlier `c67e03e` card value from 2026-05-06.
   - GGUF metadata inside `ggml-model-Q5_K_M.gguf` identifies the base model as `ku-nlp/gpt2-small-japanese-char` (`CC-BY-SA-4.0`), matching `zenz-v3.1-small` and Mozkey's tokenizer patch. Under CC BY-SA 4.0 Section 3(b)(1), `Apache-2.0` is not a BY-SA Compatible License, so a fine-tuned model derived from a CC BY-SA 4.0 base model cannot be offered under `Apache-2.0`.
   - *Not verified*: the v3.x training dataset is unpublished; the v3.2 base model is inferred from GGUF metadata; and whether model weights are copyrightable is legally unsettled (this design assumes the license applies).
2. **D2 is lawful; D12 premise holds; D9/D14 fallback is not triggered**:
   - Under [D2](#d2-zenz-model-distribution-strategy), the user downloads the unmodified model directly from the author's Hugging Face repository after explicit consent and attribution. This satisfies CC BY-SA 4.0 without affecting TRIMASEL's MIT license.
   - Although CC BY-SA 4.0 also permits redistributing unmodified copies in a collection, TRIMASEL keeps D2 (no bundling) to avoid ~74 MB installer growth and keep MIT and BY-SA assets cleanly separated; D2's condition for revisiting bundling (a permissive license such as `Apache-2.0`) is not met.
3. **Pinned download source**:
   - Pin the download URL to Hugging Face revision `ef3e66e3665fe6a19598e6578e9b88a994b647fd`:
     `https://huggingface.co/Miwa-Keita/zenz-v3.2-small-gguf/resolve/ef3e66e3665fe6a19598e6578e9b88a994b647fd/ggml-model-Q5_K_M.gguf`
   - File identity: `ggml-model-Q5_K_M.gguf`, `73,871,936` bytes, SHA-256 `29c223d4c23327b80fd13ebb5ab2555057a46317997d5da391584ffbef0db673`.
   - Never download the model from Mozkey's repository or MSI (which ship an outdated `Apache-2.0` notice), and never commit the model file to TRIMASEL's repository. Repeat the license check whenever the pinned model or revision changes.
4. **ShareAlike boundary**:
   - CC BY-SA 4.0 ShareAlike (Section 3(b)) applies only to the model file and adaptations of it (for example distributing re-quantized, converted, fine-tuned, or merged weights, distributing trained adapters/LoRA, or embedding weights in a binary).
   - It does **not** reach TRIMASEL's MIT application code, which loads the unmodified model file through `llama-server.exe` over loopback HTTP. Add no extra legal restrictions, encryption, or locks to the model file (SHA-256 verification is not an Effective Technological Measure), and do not imply endorsement by the model author.
5. **Mozkey fork and bundling conditions**:
   - **BSD-3-Clause**: keep `LICENSE` in the fork source; reproduce the Google copyright notice, conditions, and disclaimer in `NOTICE.md` and the license screen; do not use Google's name for endorsement; include attribution for Mozkey additions (for example `Includes code from Mozkey (https://github.com/koyasi777/mozkey), distributed under the same BSD-3-Clause terms as Mozc.`).
   - **Dictionary notices**: include the IPAdic (NAIST) copyright notice/terms and ICOT "NO WARRANTY" text with every binary carrying compiled `dictionary_oss` data; Okinawa dictionary is public domain (notice recommended).
   - **Exclusions**: do **not** build or use the `daily` dictionary profile (uncleared third-party rights in Mozkey's `DICTIONARY_NOTICES.md`) and do **not** ship Qt GUI tools (LGPL-3.0). Build from source with the OSS dictionary only, and verify in V2 that `mozc_server.exe` and `mozc_zenz_scorer.exe` link no Qt libraries.
   - **Notice hygiene**: do **not** reuse Mozkey's `src/win32/installer/zenz_runtime/licenses/` files (outdated Zenz notice and incomplete `llama.cpp` vendor list). Never bundle the committed GGUF model or the prebuilt `llama-server.exe`: they stay in TRIMASEL's fork (decision on Issue #5, 2026-12-01), `scripts/assemble-mozc-bundle.ps1` refuses every file that lies inside the fork's source tree, and `llama-server.exe` is built from source ([m1-conversion-core.md](m1-conversion-core.md)).
   - **14-day rule candidates confirmed in V1 (as of 2026-11-29)**: Mozkey `v1.1.0` (`7f8af6b`, 2026-11-11, 18 days — pass; do not pin `main`), Zenz `ef3e66e` (2026-11-07, 22 days — pass), `llama.cpp` `v0.7.0` (`620d222`, 2026-10-15, 45 days — pass), Bazel `9.0.2` (2026-04-09, 234 days — pass). Visual Studio / MSVC, Windows SDK, Python, and WiX versions are checked in V2.

### 6.2 Zenz attribution text and placement

Display the required attribution in all **four** locations:

1. **Download consent dialog**, together with byte size and SHA-256 ([D2](#d2-zenz-model-distribution-strategy), [Section 5.3](#53-zenz-model-handling)).
2. **About / License screen** inside TRIMASEL while the model is installed.
3. **Companion text file next to the model** (for example `models/zenz-v3.2-small-gguf.ATTRIBUTION.txt`), so attribution stays with the file if copied.
4. **`NOTICE.md`** (M6), under a heading for optional downloadable components not bundled in the package.

Attribution text (English — `NOTICE.md` and English UI):

```text
Zenz v3.2 small (GGUF, Q5_K_M) - optional download, not included in TRIMASEL
Author: Miwa-Keita (Hugging Face)
Source: https://huggingface.co/Miwa-Keita/zenz-v3.2-small-gguf
        revision ef3e66e3665fe6a19598e6578e9b88a994b647fd, file ggml-model-Q5_K_M.gguf
        73,871,936 bytes, SHA-256 29c223d4c23327b80fd13ebb5ab2555057a46317997d5da391584ffbef0db673
License: Creative Commons Attribution-ShareAlike 4.0 International (CC BY-SA 4.0)
         https://creativecommons.org/licenses/by-sa/4.0/legalcode
Based on: ku-nlp/gpt2-small-japanese-char (CC BY-SA 4.0)
          https://huggingface.co/ku-nlp/gpt2-small-japanese-char
Modifications: none. TRIMASEL downloads the file as published and only checks its SHA-256.
The model is provided "as is", without warranties (see Section 5 of the license).
TRIMASEL's MIT License does not apply to this model.
```

### 6.3 Maintainer decisions on V1 findings (2026-11-29)

Recorded in [Issue #2](https://github.com/kein5/trimasel/issues/2) on 2026-11-29:

1. **Mozkey contributions** (updated 2026-12-18). The explicit BSD-3-Clause grant in v1.4.0 resolves the attribution question. Reproduce both copyright notices, conditions and disclaimers. No upstream contact is needed.
2. **Mozkey's outdated Zenz license notice (`Apache-2.0`)**: do **not** report upstream. TRIMASEL maintains its own verified notices and downloads the model directly from Hugging Face revision `ef3e66e`.

## 7. Verification plan (Phase 0 work package)

Before writing any TRIMASEL application code, execute these four verification items in order. Ordering the license check first avoids investing build time in a model whose redistribution terms do not fit. All measurements must record the Windows version, CPU/RAM, commit SHAs, and tool versions.

**Status (2026-12-02)**: all four items ran in this order before application code was written. V1 was completed on 2026-11-29 ([Issue #2](https://github.com/kein5/trimasel/issues/2), [Section 6.1](#61-v1-license-audit-findings-and-handling-rules-2026-11-29)). V2, V3, and V4 reported their results on 2026-11-29 and 2026-11-30 ([Issue #3](https://github.com/kein5/trimasel/issues/3), [Issue #4](https://github.com/kein5/trimasel/issues/4), [Issue #5](https://github.com/kein5/trimasel/issues/5)). On 2026-12-01 the maintainer decided the V4 items: M0 is Go, and M1 uses Mozkey pinned to a release tag (Issue #5). The first application code (M1) was committed after that decision on the same day. The results stay in those issues; the plan below is kept as written.

### V1. Zenz model and Mozkey license audit (legal gate)

- **Question**: What are the exact redistribution, attribution, and ShareAlike terms for the Zenz model version Mozkey uses, and for Mozkey's own fork additions and Mozc OSS dictionaries?
- **Steps**:
  1. Read the official Hugging Face model card and `LICENSE` file for the exact Zenz model pinned by Mozkey (for example `Miwa-Keita/zenz-v3.2-small-gguf` and `zenz-v3.1-small`), plus its base model/dataset attributions.
  2. Read `LICENSE` and all third-party notice files in `koyasi777/mozkey` at the candidate commit/tag.
  3. Confirm whether bundling the model in an installer vs downloading it on demand with consent satisfies all obligations (especially if `CC-BY-SA-4.0` applies, verify aggregate vs derivative boundaries and required attribution placement).
  4. Verify that every pinned build tool and dependency version meets the repository's 14-day maturity rule.
- **Success criteria**:
  - Written license verification note with primary-source URLs, commit/revision IDs, and exact required notice text.
  - Clear determination of whether bundling, on-demand download, or neither is permitted for the target Zenz model.
- **Fallback trigger**: If no Zenz model version has clear, compatible redistribution/download terms, disable Zenz by default and proceed with upstream `google/mozc` (or make Zenz strictly user-supplied).

### V2. Standalone Windows Bazel build of Mozkey and bundle inventory

- **Question**: Can `koyasi777/mozkey`'s conversion server and Zenz scorer build reproducibly on Windows via Bazel without installing the OS IME, and what exact files belong in a minimal standalone bundle?
- **Steps**:
  1. Follow Mozkey's Windows build guide (`docs/build_mozc_in_windows.md`) on a Windows build environment using pinned Bazel/Bazelisk and MSVC toolchain versions (>=14 days old).
  2. Build only the server and scorer targets needed for headless conversion (excluding TSF/IME DLLs, installer WiX targets, and GUI config tools if separable).
  3. Inspect binary dependencies (DLL imports via `dumpbin /dependents`), required data files, and total uncompressed/compressed bundle size.
  4. Verify how `mozc_server.exe` locates its user profile directory, Named Pipe name, `mozc_zenz_scorer.exe`, `llama-server.exe`, and `.gguf` model file when placed in an arbitrary portable folder (outside `C:\Program Files (x86)\Mozc`).
  5. Test coexistence on a Windows PC that already has Google Japanese Input or system Mozc installed, confirming zero pipe/profile/registry interference.
- **Success criteria**:
  - Reproducible Windows build command producing `mozc_server.exe`, scorer/inference binaries, and required data files.
  - Complete file manifest with sizes and DLL dependencies.
  - Confirmed mechanism to run from a portable folder with an isolated profile and isolated Named Pipe without colliding with an installed OS IME.
- **Fallback trigger**: If the Windows Bazel build fails due to undocumented private dependencies, hard-coded system-wide `Program Files`/registry paths that cannot be cleanly isolated, or unreasonable build fragility, switch to upstream `google/mozc` and run the same standalone build check against upstream.

### V3. Minimal Mozc session-protocol client and Zenz correction check

- **Question**: Does a minimal client speaking `commands.proto` over Windows Named Pipes obtain accurate conversions from the standalone Mozkey bundle, with Zenz context correction visibly applied and within interactive VR latency budgets?
- **Steps**:
  1. Using a throwaway verification harness (outside production code), spawn the isolated `mozc_server.exe` (inside a Windows Job Object) and connect to its private Named Pipe.
  2. Run a scripted sequence of `CREATE_SESSION`, `SEND_KEY` (romaji sentences with homophones sensitive to `Input.context.preceding_text`), `SEND_COMMAND` (`SELECT_CANDIDATE`, `SUBMIT`), and `DELETE_SESSION`.
  3. Compare conversion outputs on a fixed test set of 15–20 Japanese context-dependent phrases with Zenz enabled versus Zenz disabled (baseline Mozc).
  4. Test mixed Japanese-English inputs (for example `vrchatでworldにはいる`, `githubのprをみる`, `okわかった`) to record exact baseline Mozkey/Mozc behavior before designing the no-mode-switch reranker.
  5. Measure cold-start time, warm P50/P95 keystroke and conversion latency, peak RAM, and CPU usage on CPU-only inference.
  6. Verify that terminating the client closes the Job Object and leaves zero `mozc_server.exe`, `mozc_zenz_scorer.exe`, or `llama-server.exe` processes behind, and verify zero outbound network traffic.
- **Success criteria**:
  - Client receives valid `Preedit`, `CandidateWindow`, and committed `Result` messages over the isolated Named Pipe.
  - Zenz correction visibly improves context-sensitive homophone choices compared to Zenz-off baseline on the test set.
  - Warm conversion latency stays interactive (target P95 <= 100 ms for base keystrokes; Zenz rescoring non-blocking or <= 150 ms) with zero orphan processes on exit and zero external network connections.
- **Fallback trigger**: If Zenz cannot be triggered over the standard `commands.proto` session protocol without TSF-specific hooks, or if CPU latency/memory overhead degrades VR frame-time unacceptably, document the gap and fall back to upstream `google/mozc`.

### V4. Fork maintenance cost assessment (Mozkey vs upstream Mozc)

- **Question**: What is the ongoing engineering cost of tracking a fast-moving fork (`koyasi777/mozkey`) compared to tracking upstream `google/mozc`?
- **Steps**:
  1. Inspect `koyasi777/mozkey`'s commit history, release cadence, divergence diff against upstream `google/mozc` (`git diff` scope), and bus factor / issue activity.
  2. Identify whether TRIMASEL needs local patches on top of Mozkey (for example isolated Named Pipe / portable path overrides) and estimate rebase effort when Mozkey updates.
  3. Compare against the cost of pinning a stable Mozkey tag (updating quarterly/semi-annually) versus tracking upstream `google/mozc` directly (lower conversion context quality without Zenz, but minimal fork risk).
- **Success criteria**:
  - Written comparison matrix covering build stability, patch carry cost, security/CVE exposure (especially `llama.cpp` updates), and conversion quality trade-off.
  - Explicit recommendation to the maintainer to lock the M1 engine choice (Mozkey pinned tag vs upstream Mozc).

## 8. Risks and open questions

| Risk / Open Question | Impact | Mitigation / Next step |
|---|---|---|
| **IPC & profile collision with installed IME** | Bundled `mozc_server.exe` could connect to or corrupt the user's desktop Mozc/Mozkey/Google Japanese Input. | Verify isolated profile path and distinct pipe namespace in V2/V3; never share `%LOCALAPPDATA%\Mozc` or default pipe names. |
| **Zenz model license (`CC-BY-SA-4.0`) and label drift** | ShareAlike obligations or upstream license-label changes could create compliance errors if unpinned or sourced from outdated third-party copies. | **V1 completed (2026-11-29)**: confirmed `CC-BY-SA-4.0` at Hugging Face revision `ef3e66e`, verified [D2](#d2-zenz-model-distribution-strategy) consent-based download is lawful and does not reach TRIMASEL's MIT code ([Section 6.1–6.3](#61-v1-license-audit-findings-and-handling-rules-2026-11-29)). Pin revision + SHA-256 and re-verify on every model update. |
| **VR frame-time impact during Zenz inference** | GPU contention or CPU spikes during rescoring could cause reprojection or stutter in SteamVR. | Run Zenz CPU-only with capped thread count; measure CPU/RAM/latency in V3 and validate alongside a running VR scene in M2. |
| **No-mode-switch false positives on short words** | Ambiguous words (`in`, `no`, `to`, `me`, `go`, `ai`) may flip unexpectedly between Japanese and English. | Non-destructive candidate promotion (keep both options one press away), one-press `英/あ` override with local memory, and empirical tuning using V3 test traces. |
| **Mozkey fork churn or abandonment** | Fast-moving fork may break standalone builds or stop updating `llama.cpp` / upstream Mozc. | Keep engine strictly behind `ConversionEngine`; pin known-good tags; verify upstream `google/mozc` fallback path. |
| **Generic mode incompatibilities** | DirectInput games, elevated apps (UIPI), or apps that throttle `KEYEVENTF_UNICODE` may drop characters. | Document Generic mode limits transparently; build a per-app test matrix in M4; [D7](#d7-generic-mode-clipboard-paste-fallback) fixes `SendInput` only for v1, revisiting clipboard fallback only if major targets fail in M4. |
| **SteamVR dashboard / standby / OpenVR ecosystem** | Dashboard suppresses buttons; headset standby breaks `ComputeOverlayIntersection`; OpenVR is legacy relative to OpenXR (though SteamVR overlays still rely on OpenVR). | Handle dashboard and standby states gracefully; isolate OpenVR calls behind an internal overlay/input adapter so an OpenXR overlay extension can be evaluated if it matures. |
| **Japanese glyph clarity in VR** | Small or thin kanji strokes shimmer on VR displays, especially on lower-PPD headsets. | Use bold-leaning high-contrast sans-serif fonts, generous candidate cell sizing, and real-headset readability checks in M2. |

## 9. Milestone sketch

| Milestone | Goal | Key deliverables & verification |
|---|---|---|
| **M0: Phase 0 Verification** | De-risk legal, build, protocol, and maintenance unknowns before writing app code. | Decisions D1–D9 recorded (2026-11-28); completed V1–V4 reports, verified license entries, Go/No-Go choice on Mozkey vs upstream Mozc ([D9](#d9-sequencing-of-mozkey-vs-upstream-mozc)). |
| **M1: Headless Conversion Core** | Stand up `ConversionEngine` boundary and `MozcIpcBackend` without VR dependencies. | Isolated child-process supervision (Job Object), `commands.proto` Named Pipe client, automated conversion tests (Japanese context + fallback switch check), zero-network and zero-orphan verification. |
| **M2: Minimal VR Keyboard Overlay** | Render the QWERTY keyboard, preview bar, and candidate strip in SteamVR with laser input. | OpenVR dynamic loader, 2D overlay renderer, dual-hand laser raycast + press-lock + haptics, placement modes + grip drag; unattended automated checks via SERGULATH virtual HMD/controllers plus real-headset readability test. |
| **M3: No-Mode-Switch Romaji Flow** | Deliver continuous Japanese/English typing with fast manual override. | Language decision & reranking layer, `英/あ` override with local persistence, password/private mode, curated mixed-language evaluation suite. |
| **M4: Generic Mode Delivery** | Type into arbitrary focused Windows VR/desktop applications. | `EM_REPLACESEL` / `SendInput` (`KEYEVENTF_UNICODE` + surrogate pairs + control keys), non-focus-stealing verification, real-app compatibility matrix (VRChat, browser, Discord, Notepad). |
| **M5: ASTAROT Protocol & Integration** | Connect TRIMASEL to ASTAROT's thin receiver with full field context. | Versioned local IPC server (`hello`..`commit_ack`), standalone test client, integration testing with ASTAROT's VR text fields and `preceding_text` Zenz context. |
| **M6: Packaging & First Beta** | Prepare distributable Windows package with full license compliance. | Complete `NOTICE.md`, model consent/download flow ([D2](#d2-zenz-model-distribution-strategy)), clean install/uninstall preserving user learning data, [user guide in English and Japanese](user-guide.md) in the portable ZIP. |

## 10. Design decisions (D1–D16)

Decisions D1–D9 were resolved by the maintainer on 2026-11-28, adopting Option 1 (the recommended option) for every item. Decisions D10–D11 were resolved on 2026-11-29 following a comparative source review of [Harukoto-Project/vime](https://github.com/Harukoto-Project/vime). Decisions D12–D16 were resolved on 2026-11-29 to close the five open items from the similar-OSS comparison.

**Cross-cutting condition (2026-11-28)**: while Windows + SteamVR remains the v1 implementation target, TRIMASEL must **leave room for a future Linux implementation**. OS-specific concerns (process supervision, IPC transports, generic text injection, font loading, and overlay host glue) stay inside platform boundaries so the conversion core, protocol logic, and UI core remain OS-independent ([Section 4.7](#47-platform-boundaries-and-linux-portability)).

### D1. Implementation language for `trimasel.exe`

- **Status**: **Decided (2026-11-28): Option 1 (Rust) adopted.**
- **Options**:
  1. **Rust (Adopted)**: single native binary, no runtime install, strong memory and process-supervision safety, aligns with ASTAROT's `vr-overlay`/`openvr-client` and SERGULATH's driver stack. Mozc IPC is implemented cleanly using `prost` (Protobuf) + Win32 Named Pipes (`windows` crate) with no C++ link dependency on Mozc.
  2. **C++**: can reuse Mozc's generated C++ protobuf headers directly, but introduces a heavier build setup and diverges from the maintainer's Rust stack in ASTAROT and SERGULATH.
  3. **C# / .NET**: rapid UI prototyping, but adds .NET runtime distribution overhead and GC pause risk in a VR overlay loop.
- **Recommendation**: Option 1 (Rust).

### D2. Zenz model distribution strategy

- **Status**: **Decided (2026-11-28): Option 1 (On-demand download with explicit consent) adopted.**
- **Options**:
  1. **On-demand download with explicit consent (Adopted)**: TRIMASEL ships with base Mozc conversion working offline immediately; Zenz model download is offered with model size, SHA-256, and license shown before download (matching ASTAROT's model-download rule). Keeps installer small and cleanly separates a potentially `CC-BY-SA-4.0` model from the MIT application package.
  2. **Bundled inside the installer**: Zenz works offline immediately on first launch, but increases installer size (roughly 50–100+ MB) and requires full bundling compliance for the model license.
  3. **Both**: slim default installer (on-demand download) plus an optional offline bundle.
- **Recommendation**: Option 1 (on-demand download with explicit consent) as the default, revisiting Option 2 only if V1 confirms a permissive license (such as Apache-2.0) and acceptable package size.

### D3. Transport for the ASTAROT local protocol

- **Status**: **Decided (2026-11-28): Option 1 (Windows Named Pipe for Windows) adopted, with transport-independent UTF-8 JSON framing so Linux can substitute Unix domain sockets ([Section 4.7](#47-platform-boundaries-and-linux-portability)).**
- **Options**:
  1. **Windows Named Pipe (`\\.\pipe\trimasel-ipc-v1-<user-sid>`) (Adopted for Windows)** with current-user DACL: zero port conflicts, OS-enforced same-user isolation, no Windows Firewall prompts, native fit on Windows. The protocol itself is not Windows-specific.
  2. **Localhost WebSocket (`ws://127.0.0.1:<ephemeral-port>`)** with discovery file and per-session bearer token: familiar to web/Node clients, but requires port discovery and token file handling.
- **Recommendation**: Option 1 (Windows Named Pipe) with transport-agnostic UTF-8 JSON framing so a Unix domain socket or WebSocket transport can be added later without changing message schemas.

### D4. Overlay 2D rendering stack

- **Status**: **Decided (2026-11-28): Option 1 (CPU 2D canvas in Rust) adopted, keeping the overlay core free of Windows-only API coupling ([Section 4.7](#47-platform-boundaries-and-linux-portability)).**
- **Options**:
  1. **CPU 2D canvas in Rust (Adopted)** (for example `tiny-skia` + `cosmic-text`/`ab_glyph`) uploaded via `SetOverlayRaw` or a platform texture adapter: deterministic, simple, easy to snapshot-test headlessly in CI, proven pattern in ASTAROT's subtitle overlay, and directly reusable on Linux SteamVR.
  2. **Windows Direct2D + DirectWrite** into a D3D11 texture (`SetOverlayTexture`): native Windows Japanese font shaping, ClearType/grayscale AA, and system font fallback with zero extra shaping dependencies, but tightly Windows-only and harder to test headlessly.
  3. **Cross-platform GPU UI stack (`wgpu`)**: high flexibility, but heavier dependency footprint and GPU-driver edge cases inside SteamVR.
- **Recommendation**: Option 1 (CPU 2D canvas into platform texture / `SetOverlayRaw`) for deterministic rendering, zero GPU contention with SteamVR, and straightforward automated visual testing.
- [Continuous upload checks on Windows](m2-overlay.md#71-repeated-uploads-on-windows-2026-12-30) compare the existing CPU canvas upload with a reusable Direct3D 11 texture. The comparison does not change the renderer.

### D5. QWERTY top number row vs `123` layer

- **Status**: **Decided (2026-11-28): Option 1 (Permanent top number row) adopted.**
- **Options**:
  1. **Permanent top number row (`1`–`0`) (Adopted)**: faster input for room codes, numbers, and mixed passwords without layer switching, at the cost of ~15% taller overlay height.
  2. **Three alpha rows + `123` layer**: larger alpha keys and slightly less vertical reach, at the cost of extra presses whenever typing digits.
- **Recommendation**: Option 1 (permanent top number row) because numbers appear frequently in VR chat, room codes, and search queries.

### D6. Uncommitted draft behavior on dismiss

- **Status**: **Decided (2026-11-28): Option 1 (Preserve draft locally) adopted.**
- **Options**:
  1. **Preserve draft locally (Adopted)**: closing the keyboard hides the overlay and keeps uncommitted text in memory (for the same field/generic session) until committed or explicitly cleared.
  2. **Auto-commit on dismiss**: hides the overlay and sends any pending composition as committed text.
  3. **Discard on dismiss**: clears pending composition (optionally asking for confirmation if non-empty).
- **Recommendation**: Option 1 (preserve draft locally) with an explicit `Clear / Cancel` button so accidental dismiss never loses or prematurely sends text.

### D7. Generic mode clipboard-paste fallback

- **Status** — No clipboard fallback (2026-11-28). Decision 621 added direct edit-control delivery on 2026-12-28.
- **Options**:
  1. **Direct edit messages and `SendInput` (Adopted)**: clean, zero clipboard side effects, documenting incompatible apps honestly, isolated behind a platform `TextEmitter` boundary.
  2. **Opt-in clipboard-paste fallback (`Ctrl+V`)**: helps apps that drop `KEYEVENTF_UNICODE`, but risks clobbering clipboard history or leaking typed text into clipboard managers.
- **Recommendation**: Option 1; consider Option 2 only if M4 real-app testing reveals that a major target (such as VRChat) rejects `KEYEVENTF_UNICODE`.

### D8. Japanese font sourcing for the overlay

- **Status**: **Decided (2026-11-28): Option 1 (Windows system fonts at runtime) adopted, behind an abstract `FontProvider` layer so Linux font configuration can be plugged in later ([Section 4.7](#47-platform-boundaries-and-linux-portability)).**
- **Options**:
  1. **Load Windows system fonts at runtime (Adopted for Windows)** (ordered fallback such as Yu Gothic UI, Meiryo, Segoe UI): zero bundle size increase and zero font license obligations; abstracted behind `FontProvider` so Linux can supply system fonts via Fontconfig.
  2. **Bundle an OFL-1.1 Japanese font** (such as BIZ UDPGothic or Noto Sans JP): identical glyph metrics across machines and CI visual tests, adding ~5–15 MB to the bundle.
- **Recommendation**: Option 1 (Windows system fonts at runtime) for v1, switching to Option 2 only if cross-machine visual snapshot tests require bundled metrics.

### D9. Sequencing of Mozkey vs upstream Mozc

- **Status**: **Decided (2026-11-28): Option 1 (Run V1–V4 on Mozkey first, then decide with measured evidence) adopted.**
- **Options**:
  1. **Run V1–V4 on Mozkey first, then decide with measured evidence (Adopted)**: if V1–V4 pass, start M1 on Mozkey; if any gate fails, start M1 on upstream `google/mozc`.
  2. **Start M1 on upstream `google/mozc` unconditionally**, deferring Mozkey/Zenz integration to a later milestone.
- **Recommendation**: Option 1 (run V1–V4 first and decide with evidence), while preserving the `ConversionEngine` boundary so switching remains low-cost in either direction.

### D10. Implementation baseline: clean-room TRIMASEL vs adopting or forking ViME

- **Status**: **Decided (2026-11-29): Option 1 (Build TRIMASEL clean-room from scratch per this specification) adopted.**
- **Options**:
  1. **Build TRIMASEL clean-room from scratch per this specification (Adopted)**: do not use [Harukoto-Project/vime](https://github.com/Harukoto-Project/vime) as-is and do not fork it as a base. Preserves D1–D9, the Rust CPU 2D canvas ([D4](#d4-overlay-2d-rendering-stack)), Linux portability boundaries ([Section 4.7](#47-platform-boundaries-and-linux-portability)), Mozc/Zenz conversion without OS IME dependency, no-mode-switch UX, zero telemetry, and a pure MIT license.
  2. **Use ViME as-is or fork it as TRIMASEL's base**: provides an existing Rust SteamVR overlay (`eframe`/`egui_glow`), action bindings, and JIS keyboard UI, but conflicts with D4 (OpenGL FBO coupled to a desktop window), Section 4.7 (direct Win32 dependencies across 20 of 47 source files), OS-IME independence (`IFELanguage` COM), and zero-telemetry rules, while still requiring replacement of the conversion layer and Apache-2.0 license compliance.

### D11. Code reuse vs clean-room pattern adoption from ViME

- **Status**: **Decided (2026-11-29): Option 1 (Import no ViME code; adopt selected design patterns clean-room only) adopted.**
- **Options**:
  1. **Import no ViME code; adopt selected design patterns clean-room only (Adopted)**: zero source code from ViME is copied into TRIMASEL, preserving TRIMASEL's single MIT license without mixed Apache-2.0 obligations. Selected design patterns identified during evaluation (such as two-tier SteamVR action sets leaving movement joysticks unbound, separate pointer overlays with One Euro Filter, `BELOW_NORMAL_PRIORITY_CLASS` and `LLAMA_*` environment sanitization for child inference processes, atomic settings writes, and per-user Windows font directory discovery) may be implemented clean-room where appropriate.
  2. **Partially import standalone ViME modules (such as `src/steamvr/`) under Apache-2.0**: reduces initial OpenVR setup code, but introduces mixed MIT + Apache-2.0 licensing, mandatory per-file modification notices (Apache-2.0 Section 4(b)), Apache-2.0 text bundling, and ongoing `NOTICE.md` tracking.

### D12. Zenz model license discrepancy (`Apache-2.0` vs `CC-BY-SA-4.0`)

- **Status**: **Decided (2026-11-29): Option (a) adopted — Zenz stays a candidate on the basis that V1 confirms a lawful handling form (consent-based download plus attribution). V1 completed on 2026-11-29: `CC-BY-SA-4.0` confirmed at revision `ef3e66e`, D2 lawful handling confirmed, D12 premise holds, and D9/D14 fallback was not triggered ([Section 6.1–6.3](#61-v1-license-audit-findings-and-handling-rules-2026-11-29)).**
- **Options**:
  - **(a) Keep Zenz as a candidate contingent on V1 confirming a lawful handling form (Adopted)**: retain Zenz (such as `Miwa-Keita/zenz-v3.2-small-gguf`) as a candidate under consent-based on-demand download ([D2](#d2-zenz-model-distribution-strategy)) plus clear attribution and license display, provided Verification Item V1 confirms from primary upstream files that this handling satisfies all obligations without affecting TRIMASEL's MIT distribution.
  - **(b) Exclude non-permissive models from the default catalog unconditionally**: drop any model lacking a primary-verified permissive license (MIT/Apache-2.0) from TRIMASEL's download catalog and rely solely on upstream `google/mozc` or manual user-supplied model files.

### D13. Generic mode foreground-app guard and VRChat OSC scope

- **Status**: **Decided (2026-11-29): Option (a) adopted — Keep the current Generic mode design; VRChat OSC stays ASTAROT's job.**
- **Options**:
  - **(a) Keep the current design; OSC stays ASTAROT's job (Adopted)**: Generic mode sends text to the currently focused Windows foreground window without adding a mandatory SteamVR scene-PID gate or direct VRChat OSC output inside TRIMASEL. VRChat Chatbox OSC delivery remains ASTAROT's responsibility.
  - **(b) Default to a SteamVR scene-PID foreground guard and evaluate direct VRChat OSC**: restrict `SendInput` to the active SteamVR scene application PID by default (opt-out) and consider adding direct VRChat OSC transmission for standalone users.

### D14. Fallback conversion architecture when Mozkey is unavailable

- **Status**: **Decided (2026-11-29): Option (a) adopted — Upstream `mozc_server.exe` runs as a separate process on the same Named Pipe IPC boundary.**
- **Options**:
  - **(a) Separate `mozc_server.exe` process on the same `commands.proto` pipe boundary (Adopted)**: if V1–V4 conclude that Mozkey cannot be used, upstream `google/mozc` runs as an isolated child `mozc_server.exe` process speaking the exact same `commands.proto` Named Pipe protocol behind `ConversionEngine`, keeping future switching between Mozkey and upstream Mozc low-cost.
  - **(b) In-process C FFI wrapper over upstream Mozc**: embed upstream Mozc and its OSS dictionary in-process via C FFI (eliminating child supervision and pipe collisions at the cost of a custom C++ FFI build and in-process crash coupling).

### D15. CPU 2D canvas implementation stack

- **Status**: **Decided (2026-11-29): Option (a) adopted — Hand-rolled thin layer over `tiny-skia` plus `cosmic-text`.**
- **Options**:
  - **(a) Hand-rolled thin layer over `tiny-skia` + `cosmic-text` (Adopted)**: implement TRIMASEL's keyboard layout, hit-testing, hover-lock, and RGBA rendering as a thin custom Rust layer on top of `tiny-skia` and `cosmic-text` under [D4](#d4-overlay-2d-rendering-stack), keeping dependencies small, rendering deterministic, and VR interaction fully controlled.
  - **(b) Lightweight CPU software-rendered UI toolkit (such as Slint)**: delegate widget layout and painting to a software-rendered Rust UI framework, adding framework coupling and license/shaping verification overhead.

### D16. OpenVR and OpenXR boundary (`VrBackend`)

- **Status**: **Decided (2026-11-29): Option (b) adopted — Design the `VrBackend` boundary for both OpenVR and OpenXR from M2.**
- **Options**:
  - **(a) OpenVR-only loader in v1, deferring OpenXR boundary design**: isolate a minimal `libloading` OpenVR C ABI loader in v1 and postpone OpenXR abstraction design until Linux work starts.
  - **(b) Design `VrBackend` for both OpenVR and OpenXR from M2 (Adopted)**: define the internal `VrBackend` trait boundary in M2 so both OpenVR overlays (Windows v1 via dynamic `openvr_api.dll`) and OpenXR overlay runtimes (such as `XR_EXTX_overlay` / Monado / WiVRn for future Linux support under [Section 4.7](#47-platform-boundaries-and-linux-portability)) fit cleanly behind the same overlay, pose, laser-intersection, input, and haptics contract.

## References

- [kein5/astarot#689](https://github.com/kein5/astarot/issues/689): demon-naming table for ASTAROT companion projects.
- [koyasi777/mozkey](https://github.com/koyasi777/mozkey): Mozc fork with local Zenz neural context correction (`docs/build_mozc_in_windows.md`, `docs/security/offline_guarantee.md`).
- [google/mozc](https://github.com/google/mozc): upstream open-source Japanese IME (`src/protocol/commands.proto`, `src/protocol/config.proto`, `src/data/dictionary_oss/`).
- [Miwa-Keita on Hugging Face](https://huggingface.co/Miwa-Keita): Zenz kana-kanji conversion models (`zenz-v2.5-small`, `zenz-v3.1-small`, `zenz-v3.2-small-gguf`).
- [ggml-org/llama.cpp](https://github.com/ggml-org/llama.cpp): local LLM inference backend (MIT License).
- [ValveSoftware/openvr](https://github.com/ValveSoftware/openvr): OpenVR SDK (BSD-3-Clause License).
- [yksr-melt/Meltype](https://github.com/yksr-melt/Meltype): GPL-3.0 IME referenced strictly for the no-mode-switch UX concept.
- [Harukoto-Project/vime](https://github.com/Harukoto-Project/vime): Apache-2.0 SteamVR keyboard evaluated on 2026-11-29 ([D10](#d10-implementation-baseline-clean-room-trimasel-vs-adopting-or-forking-vime), [D11](#d11-code-reuse-vs-clean-room-pattern-adoption-from-vime)); no code adopted, clean-room design-pattern reference only.
- Microsoft Learn: [`SendInput` function](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendinput) and [`KEYBDINPUT` structure](https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-keybdinput).

---

# 日本語版

状態: 判断項目D1〜D16を決定済みの設計（2026-12-09更新）。マイルストーンM1〜M6（[9章](#9-マイルストーン案)）の最初の作業パッケージのコードが`crates/`と`scripts/`にあり、2026-12-09から`trimasel.exe`がこれらをつないでいます（[4.1節](#41-プロセス構成)の「現在の接続状況」）。各パッケージで作ったものと確認の方法は、[m1-conversion-core.md](m1-conversion-core.md)〜[m6-beta-packaging.md](m6-beta-packaging.md)に記録しています。
正本: 上記の英語版です。本節は英語版と同じ構成・内容の日本語版です。

## 1. 目的、対象利用者、解決する課題

TRIMASELは、Windows上のSteamVRで日本語を入力するための独立したオーバーレイキーボードです。ヘッドセットを外したり、WindowsのOS IMEの仕組みに依存したりせずに、VR空間内で快適に日本語を入力できる環境を提供します。

### 現在のVRにおける日本語入力の課題

- **標準VRキーボードの変換品質不足**: SteamVR標準の仮想キーボードは、デスクトップ向けのかな漢字変換エンジンと比べて日本語変換の精度や候補選択の操作性が不十分になります。
- **OS IME連携のもろさ**: WindowsのText Services Framework（TSF）などのデスクトップIMEは、デスクトップウィンドウのフォーカスとOSの候補ウィンドウ表示を前提としています。フルスクリーンやOpenVRのシーンアプリの中では候補ウィンドウがヘッドセット内に見えず、フォーカスも崩れやすくなります。
- **モード切替の負担**: レーザーポインターで押すVRキーボードでは、日本語と英語を切り替えるたびに狙ってトリガーを引く手間が発生し、人名、ゲーム用語、URL、コマンドなどが混ざるチャット入力の速度を大きく落とします。
- **音声入力の制約**: 静かな部屋、騒音の大きい環境、深夜、発話しづらい利用者、正確なスペルや識別子・秘匿情報の入力など、音声認識が使えない場面や適さない場面が多く存在します。

### 対象利用者

1. **主な利用者（ASTAROTモード）**: WindowsとSteamVR上でASTAROTを使う日本語話者のVR利用者（VRChatなどのソーシャルVR利用を想定）。ASTAROTの音声入力と並べてキーボード入力を使います。
2. **一般のSteamVR利用者（汎用モード）**: 専用連携を持たないWindows上のVRアプリやデスクトップアプリへ日本語を入力したい利用者。

### リポジトリの位置づけと名称

TRIMASELは独立した公開リポジトリ（[kein5/trimasel](https://github.com/kein5/trimasel)）で開発します。ASTAROTは最初の利用者であり、所有者ではありません。名称（表示名`TRIMASEL`、リポジトリ名および識別子`trimasel`）は[kein5/astarot#689](https://github.com/kein5/astarot/issues/689)の悪魔名一覧に由来し、データ変換（錬金術）の連想がかな漢字変換に一致することから採用しました。

TRIMASEL is a recursive acronym for **Trimasel's Romaji Input Method: Accurate Selection, Effortless Lines**.

## 2. 範囲と対象外（Non-goals）

### 対象範囲

- Windows上の独立したSteamVRオーバーレイアプリケーション（`trimasel.exe`）。
- VRコントローラーのレーザーポインターによる画面上QWERTYローマ字入力。
- 入力モードを手動で切り替えずに打ち続けられ、変換側が日本語と英語を判断し、1回の操作で語ごとに切り替えられるUX。
- 同梱した変換サーバーによる端末内完結のかな漢字変換（第1候補はローカルのZenz文脈補正を備えた[koyasi777/mozkey](https://github.com/koyasi777/mozkey)、代替候補は上流[google/mozc](https://github.com/google/mozc)）。
- 2つのテキスト出力モード。
  - **ASTAROTモード**: ASTAROTなどの薄い受信側とローカルプロトコルで通信し、入力欄の文脈の受け取りと確定文字の返却を行います。
  - **汎用モード**: 現在フォーカス中のWindowsウィンドウへUnicodeキー入力を送ります。
- 完全オフラインのプライバシー保護（入力文字、入力欄の文脈、学習データはお使いのPCの外へ送信しません）。

### 対象外

- **音声入力・マイク経路は持たない**: 音声認識、マイク収録、読み上げは引き続きASTAROTの役割です。
- **Windows OS IMEにはしない**: TSFのText Input Processor（TIP）として登録せず、お使いのPCのデスクトップIMEを置き換えません。
- **ASTAROTの一部にはしない**: ASTAROTのソースコード、ビルドシステム、ランタイムに依存しません。ASTAROTのVR実装で実証済みの手法（OpenVRオーバーレイ、レーザー入力、グリップ把持）はTRIMASEL内で独立して実装します。
- **クラウド変換やテレメトリは入れない**: 外部変換API、入力内容を含むクラッシュレポート、利用統計の送信は行いません。
- **この文書では実装や試作を行わない**: アプリのコードは`crates/`と`scripts/`にあり、各マイルストーンの記録で説明しています。[第7章](#7-検証計画フェーズ0作業パッケージ)の検証作業は、アプリのコードを書く前に実施しました。
- **v1ではWindows以外を対象外とする**: 初期の実装対象はWindowsとSteamVRです。ただし将来のLinux実装の余地を残すため、OS依存の仕組みはすべてプラットフォーム境界の内側へ閉じ込め、中核をOS非依存に保ちます（[4.7節](#47-プラットフォーム境界とlinux実装の余地)）。スタンドアロンヘッドセット単体版はv1の範囲外とします。

## 3. UX設計

### 3.1 呼び出しと終了

- **ASTAROTモードでの呼び出し**: VR内で利用者がASTAROTの入力欄を選ぶと、ASTAROTが`open_keyboard`要求を送ります。TRIMASELは入力欄の文脈を受け取った状態で視界の正面に表示されます。
- **単独／汎用モードでの呼び出し**: TRIMASELを起動すると、キーボードを表示します。閉じている間は、基準側のコントローラー（既定では左）に小さな`あ`ボタンが付きます。反対の手のレーザーで指してトリガーを引くと、キーボードが再び開きます。M2（2026-12-01）の時点で、再表示の手段はこの手元のボタンだけです。SteamVRの入力バインディング（コントローラーの同時押し）と、タスクトレイやデスクトップのホットキーからの呼び出しは実装していません。
- **閉じる操作**:
  - 上部バーの閉じるボタン（`閉じる ×`。英語表示では`Close ×`）。
  - 利用先アプリが入力欄を閉じたときのASTAROTモード`close_keyboard`要求。
  - キーボードの外を指してトリガーを引くと閉じる操作は、誤操作を防ぐため既定では無効です。`config.json`の`laser.dismiss_on_outside_click`で有効にできます。
- **未確定文字が残っているときの終了動作**: キーボードを閉じても未確定文字をローカルに下書きとして保持し、確定または明示的な`取消`（英語表示では`Clear`）の操作で消去します（[D6](#d6-閉じる操作時の未確定下書きの扱い)、2026-11-28決定済み）。保持している下書きがあるときは、`下書きを保持中`と表示します。

### 3.2 配置と追従方式

TRIMASELは3種類の配置モードを備え、入力時の既定はプレイスペース固定とします。

| モード | 動作 | 主な用途 |
|---|---|---|
| **プレイスペース固定（既定）** | 呼び出し時のHMD正面（水平向き）に出現し、入力中は空間に固定されます。 | 頭を少し動かしてもキーがレーザーから逃げないため、両手入力に適しています。 |
| **HMD追従（任意）** | 設定した相対位置を保ち、HMDの向きに滑らかまたは直接追従します。 | 寝転び姿勢や着座で向きを頻繁に変える利用者に適しています。 |
| **コントローラー固定** | 利き手と反対のコントローラーに小型表示または呼び出し用ランチャーとして固定します。 | 片手での短い入力や呼び出しの起点に使います。 |

- **手動での位置調整**: キーボードの移動バーを狙ってグリップを握ると、3D空間内で自由に移動・回転できます（ASTAROTのオーバーレイで実績のある把持操作と同じ方式です）。`正面に戻す`ボタン1回で現在のHMD正面へ再配置できます。
- **両手で移動バーをつかむと大きさを変えられます。** 中心と向きは固定されます。幅はコントローラー同士の距離に比例して変わります。空間固定と視線モードでは30〜150 cm、手元モードでは20〜80 cmの範囲で調整できます。片手でもグリップを離すとアプリを終了するまで幅を保ちます。追跡が途切れると拡縮を取り消します。
- **既定の配置寸法**: ヘッドセットからおよそ0.65〜0.85 m、視線から下向きに15〜25度の位置に出現させ、OpenVRの`IVROverlay::SetOverlayCurvature`による緩やかな水平湾曲を加えることで、端のキーも手首の可動域に収めます。

### 3.3 レーザー入力の振る舞い

- **両手レーザー入力**: 左右のVRコントローラーが独立してレーザーを出し、交互にキーを押せます。片手のみでの入力も同様に動作します。
- **当たり判定**: OpenVRの`IVROverlay::ComputeOverlayIntersection`でコントローラー姿勢とオーバーレイの交点を計算します。各コントローラーには短い光線（0.25 m）と、キーボード面の交点に置く手ごとの小さなポインターを表示し、狙っているキーはキャンバス上で強調表示します（[4.2節](#42-オーバーレイ描画方式)）。
- **押下判定と手ブレ対策**:
  - 既定の設定ではトリガーを0.70以上引くと指しているキーを固定し、0.40以下まで戻すと離します。
  - キーを押してから入力が反映されるまでに入力欄が変わると、その操作を取り消します。新しい欄で入力するにはキーを押し直してください。
  - **キーの固定**。手が少し動いても押したキーを保ちます。キーの幅か高さの40%を超えて外に出ると操作を取り消します。フリック面の12キーだけは3.4節の判定を使います。どちらも隣のキーは入力しません。
  - **フィードバック**: キー上に乗ったときの弱い触覚振動と、押下時の明瞭な振動を提供します。任意のクリック音は実装していません（M2、2026-12-01）。
  - **キーリピート**: `BackSpace`、`←`、`→`は長押しリピートに対応します（既定の開始遅延は400 ms、間隔は70 ms）。文字キーは、意図しないローマ字の連続入力を防ぐためリピートしません。
- **ゲーム側の操作**。TRIMASELはゲームへの入力を遮らずにトリガーを読み取ります。引いた時点で反応するゲームでは、離して文字が入る前に操作が成立することがあります。打鍵を取り消してもゲーム側の操作は元に戻りません。TRIMASELはSteamVRの割り当てを変更しません。[試験用シーンでの確認](m2-overlay.md#9-試験用シーンでのトリガー入力)を参照してください。
- **SteamVR状態への配慮**: SteamVRダッシュボード表示中はアプリ側へボタン入力が届かず、ヘッドセットのスタンバイ中は`ComputeOverlayIntersection`が交点を返しません（SERGULATHの実測で確認済み）。ダッシュボード表示を検知した際は押下状態を安全に解除し、キーが押しっぱなしにならないようにします。

### 3.4 キー配列

ローマ字入力に最適化したQWERTY配列を採用し、レーザーの揺れを吸収できる十分なキー面積とキー間余白を確保します。

- **上部バー（フレーム）**: 左から、出力モード表示（`汎用`または`ASTAROT`）、変換エンジンの状態表示、移動用のバー、メニューボタン、配置モードのボタン（`配置`）、正面に戻すボタン（`正面に戻す`）、閉じるボタン（`閉じる ×`）。
- **プレビューバー**: ASTAROTから受け取ったカーソル前の文脈（控えめな色）、変換中の未確定文字列を文節下線付きで表示します（注目文節を強調表示）。長文ではカーソルまたは注目文節に合わせて表示範囲を移動します。
- **候補バー**: 視線移動を最小化するため、プレビューバーとキー配列の間に水平配置します。エンジンの現在のページの候補を最大7個、レーザーで押しやすい大きさのボタンで表示します。`▼ 他の候補`を押すと、キーの上に3行5列のグリッドを開き、そのページの候補を最大15個表示します。長い候補は先頭と末尾を残して中央を「…」で省略します。候補が1件でも展開できます。展開時は編集中の文を隠さずに、レーザーを合わせた候補の全文を候補バーに表示します。エンジンの現在のページより先の候補へ進むページ送り矢印と、スティックによるスクロールは実装していません（M2、2026-12-01）。
- **定型文**（0.1.0より後の機能）。未確定の文字と候補がないときに、英字面の候補欄の左端に「定型文」を表示します。1ページに最大6件を並べ、挿入や削除の前に選んだ文の全文を表示します。プライベート入力中と連携先のパスワード欄やASCII限定欄では表示しません。
  - 汎用モードではWindowsで選択中のコントロールと所有スレッドが同じ場合に挿入します。同じウィンドウハンドルを共有する欄は区別できません。ローカル連携ではサーバーでも入力欄が変わっていないことと変換状態を確かめます。文はそのまま1回だけ確定し、Enterや入力欄の送信操作は伴いません。
  - ページが変わると押していた操作を取り消します。異なる選択肢を同時に離しても実行しません。ファイルが変わっていた場合は挿入や削除を取り消します。削除はもう一度確認し、他の行を保ったままファイルを一括で置き換えます。
- **五十音面**（0.1.0より後の機能）。未確定の文字と候補がないときに、候補欄の右端の「五十音」と「ABC」で英字面と切り替えます。プライベート入力中と連携先のパスワード欄やASCII限定欄では切り替えを隠します。連携先の欄を開くと汎用モードの配列と下書きを退避し、閉じると復元します。濁音などの選択は引き継ぎません。
  - QWERTYと同じ範囲に5段を置きます。かなは右の「あ」から左の「わ」まで10列です。両端に編集キーと「ー」を置き、濁音・半濁音・小文字を1文字ずつ選べるようにします。選べる文字は元のかなと同じ位置に表示します。空きマスは反応しません。配列や文字の種類が変わると、押していた文字キーの操作を取り消します。
  - かなは1文字ずつ同じ変換エンジンに渡します。「取消」は濁音などの選択を先に解除します。変換中なら読みに戻し、読みだけなら下書きを消します。「確定」は変換中の文字だけを確定します。両手で同時に離しても連携先の欄は送信しません。未確定の文字がないときは同じ位置が「Enter」になります。
- **フリック面**（0.1.0より後の機能）。未確定の文字と候補がないときに、候補欄の左端で五十音と3列4段のフリック面を切り替えます。濁音などの選択と編集キーは共通です。入力欄の制限と変換も同じです。最下段は「、」「わ」「。」で、「わ」から左で「を」、上で「ん」を選べます。
  - この12キーのどれかを押したときだけ、左右の手ごとに押した位置からの動きを判定します。そのまま離すと中央の文字が入ります。上の9キーでは、い段は左、う段は上です。え段は右、お段は下です。文字を選んで離したときだけ1文字を入力し、濁音などの選択を解除します。判定に使う値は[レーザー入力](m2-overlay.md#31-レーザー入力設計書-33節)を参照してください。

- **メインキー領域**:
  - 標準QWERTYの3段（`q`〜`p`と`[` `]`、`a`〜`l`、`z`〜`m`）に加え、`,`、`.`、`?`、`!`を配置します。キーはASCIIの文字を送り、日本語での形はエンジンが決めます（たとえばMozcでは`[`が`「`になります）。`ー`専用のキーはなく、`-`は数字列にあります。
  - 最上段に常設の数字列（`1`〜`0`、`-`、`BackSpace`）を配置します（[D5](#d5-qwerty最上段の数字列常設か123レイヤーか)、2026-11-28決定済み）。レイアウトエンジン自体は可変段数に対応させます。
  - **機能キー**:
    - `Shift`: 1文字限りの大文字／記号シフト（2回押しで固定。レーザー操作で押しっぱなしを要求しない設計にします）。モード切替なしの判定層は`Shift`の押し方を見ず、受け取った文字が大文字かどうかで判断し、大文字は日本語のローマ字として読みません（[3.6節](#36-モード切替なしローマ字入力の設計mozcの到達範囲と追加実装の境界)）。
    - `記号`: 文字の段を、ASCIIの記号32種すべてを並べたレイヤーに切り替えます。数字列はそのまま残り、同じキー（表示は`ABC`に変わります）で元に戻ります。未確定の文字と候補がないときは「和文」（英語表示では「JP」）から横5列、縦3行の専用面を開けます。14種類の記号や顔文字と、元の文字面に戻る「ABC」を配置します。選んだ文字列は変換せずに1回で確定し、入力欄の送信操作は行いません。連携先には開いている欄を指定して既存の確定処理で渡し、挿入前にサーバーでも変換状態を確認します。連携先がパスワード欄かASCII限定欄の場合は表示しません。
    - `Space / 変換`: 状態依存（日本語変換中は変換／次候補、英語判定中または未変換時は半角スペース挿入）。
    - `BackSpace`: 直前のローマ字／かな、または確定文字を1文字削除（長押しリピート対応）。
    - `←` / `→`: カーソル移動または注目文節の移動。文節の`縮小`／`拡大`ボタンは実装していません（M2、2026-12-01）。
    - `英 / あ`（語単位の切替キー）: 全体の入力モードを変えず、現在の未確定語だけを日本語変換と英数字（生のローマ字）の間で即座に切り替えます。
    - `取消`（英語表示では`Clear`）: 変換を取り消し、未確定文字列を破棄します。
    - `確定 / Enter`: 未確定文字列を確定します。未確定がない場合は送信または改行を行います（ASTAROTモードでは`field_hint`に応じて`submit_field`送信または改行）。

### 3.5 変換中表示と候補表示

- **即時フィードバック**: キー押下の反響は次フレームでプレビューバーへ反映します（目標: キー押下から表示更新まで16 ms未満）。
- **入力を止めない文脈補正**: まずMozcの基本候補を即座に表示し、Zenzの文脈補正が終わり次第、入力を止めずに候補順位を更新します。利用者が候補ボタンを狙ってレーザーを乗せている間は、押下直前の候補飛びを防ぐため、最大1.5秒間、またはレーザーが離れるまで、候補の並びを固定します（ホバーロック）。候補欄や一覧で候補を押している間に、その位置の文字が変わると操作は取り消されます。最新の表示を確認して、入力したい候補を押し直してください。
- **文節の編集**: 複数文節の文は、文節ごとに下線を引き、注目文節を強調表示します。注目文節は`←`と`→`で移します。プレビューバー上の文節をレーザーで直接選ぶ操作は実装していません（M2、2026-12-01）。

### 3.6 モード切替なしローマ字入力の設計（Mozcの到達範囲と追加実装の境界）

[Meltype](https://github.com/yksr-melt/Meltype)（GPL-3.0。コードやOS IME形式は採用せず着想のみ借用）に倣い、利用者が日本語モードと英語モードを手動で切り替えず、単一のQWERTYローマ字入力で打ち続けられる体験を目指します。

ひらがなと長音符や句読点だけの読みは、ローマ字の判定を通さずに日本語として変換します。読みと同じ候補も日本語として扱います。

英字候補を追加せず、この選択から言語の指定を学習することもありません。

入力先が直接入力を指定したときはそちらを優先します。

#### Mozc自身がすでに備えている機能

[google/mozc](https://github.com/google/mozc)（`src/protocol/commands.proto`、`src/protocol/config.proto`、コンポーザーおよび予測器）には次の仕組みがあります。

1. **生のローマ字保持と文字種変換（`t13n`）**: ひらがなモード（`HIRAGANA`）で入力中も元のASCIIキー列を保持しており、半角英数への変換（`transliteration::HALF_ASCII`）を候補や明示コマンド（デスクトップの`F10`相当）で取り出せます。
2. **予測候補への英単語提示**: Mozcの辞書予測と学習履歴は、ひらがな入力中でも一般的な英単語、略語、過去に確定した英数字を予測候補に出します。
3. **Shift連動とURL検出**: `config.proto`には、Shiftキーで一時的に英数入力へ切り替える`shift_key_mode_switch`や、URL入力時などにIMEを自動オフにする`use_auto_ime_turn_off`があります。
4. **Zenz文脈補正（Mozkey）**: [koyasi777/mozkey](https://github.com/koyasi777/mozkey)では、セッション層でZenzが文脈に沿った日本語候補の評価を行い、同音異義語や助詞の選択精度を高めます。

#### Mozcだけでは不足する点と追加が必要な処理

Mozc標準機能だけでは、Meltypeのような自然な日英自動判別は実現できません。

1. **かな優先の順位付け**: Shiftを使わずに小文字で打った英単語（`hello`、`discord`、`steamvr`、`vrchat`、`github`、`pull`、`update`など）は、ローマ字としてかな断片（`へっぉ`、`でぃｓこｒｄ`、`ｓてあｍｖｒ`など）へ変換されやすく、特に固有名詞や専門語、複数語の英語フレーズでは第1候補になりにくい問題があります。
2. **不正なローマ字子音列**: かなへ変換できない子音列（`str`、`vr`、`ctrl`、`http`、`pdf`、`tsx`など）は、明示的に`HALF_ASCII`へ変換するまで英字とかなが混ざった不自然な未確定表示になります。
3. **英単語間のスペース動作**: ひらがな入力中の`Space`は日本語変換として働くため、英語を複数語続けて打つ場面で区切りが入りにくくなります。
4. **短い多義語の曖昧性**: `in`、`no`、`me`、`to`、`do`、`go`、`ai`、`ok`、`ka`のように日本語ローマ字としても英単語としても成立する短い語は、綴りだけでは一意に決まらず文脈や利用者の好みが必要です。

#### TRIMASEL側の追加レイヤー

変換エンジンへの依存を避けつつこの差を埋めるため、`ConversionEngine`境界の上位に**日英判定・再順位付けレイヤー**を置きます。M3で`crates/trimasel-modeless`の`ModelessComposer`として実装しました。詳細は[m3-modeless-romaji.md](m3-modeless-romaji.md)にあります。

1. **打鍵ごとに生のキー列から判定**: 最後の確定または`Space`以降に打ったキー列（トークン）を、生のキー列だけから判定します。判定にMozcの未確定文字列や候補は使いません。強いシグナルから順に次のとおりです。
   - ASTAROTからの`field_hint`が`ascii_only`、`url`、`password`（[4.5節](#45-astarotプロトコルローカルipc)）: キーをそのまま入力します。
   - 同じトークンに対する利用者の過去の選択（ローカル切替学習ストア。[5.4節](#54-学習データの保存場所とプライバシー)）。
   - `field_hint`が`ascii_preferred`: 英語を優先します。
   - 構文: URL（`http://`）、メールアドレス、パス、メンション、タグ、識別子（`foo_bar`、`camelCase`）、版番号（`v1.2`）、数字の並び。
   - 文字列の分割: TRIMASEL独自のローマ字読み取りが自然なローマ字と認める部分を日本語、[5.2節](#52-辞書とデータファイル)の英単語リストの語、利用者が教えた英単語、ローマ字として読めない文字列（成立しない子音列など）を英語として分けます。大文字は、`Shift`キーの状態ではなく受け取った文字ごとに判断し、日本語の部分には含めません。
2. **言語の判定にZenzは使わない**: V3の基準計測（[Issue #4](https://github.com/kein5/trimasel/issues/4)、2026-11-30）で、Mozcのローマ字表が変換前に英字を取り込んでしまうこと、Zenzが混在入力の多くで補正を見送ることが分かりました。そのため英語は変換の前に切り分けます。Zenzは日本語の部分を補正し、切り分けた英語を前の文脈として受け取ります。
3. **非破壊な候補**: トークンのキーはすべてエンジンにも送るため、Mozcの日本語の読みと候補は失われません。英語と判定したトークンでは、候補バーに打ったままの文字列を先頭に、日本語の読みかMozcの候補をその後に並べます。日本語のトークンでは、Mozcの候補の2番目に打ったままの文字列を入れます。英単語の直後の`Space`は、その語と半角スペースを確定します。
4. **1操作での切替とローカル学習**: `英 / あ`キーを押すと、現在のトークンを日本語変換と打ったままの文字列の間で即座に反転します。選んだ結果はトークンを確定したときにTRIMASELのローカル切替学習ストアへ記録し、次回から反映します。
5. **限界の明示**: `no`、`to`、`me`、`in`のような短い曖昧語では初回に意図と逆へ倒れる場合があります。誤判定ゼロをうたうのではなく、1回の押下で即座に直せて学習する体験を優先します。

### 3.7 エラー状態と空状態

- **起動中**は`mozc_server.exe`やZenzスコアラーの初期化を待たずにキーボードを表示します。上部バーの状態表示に`日本語変換を起動中…`と示します。変換の準備が整う前は、かなも英数字もそのまま入力欄に入ります。
- **変換サーバー**（`mozc_server.exe`）が異常終了するか応答が途切れると、最大3回まで自動で再起動を試みます。250 ms待って最初の再起動を試し、次は1秒、その次は4秒待ちます。復旧までは文字を直接入力します。五十音面では「変換停止中・かなで入力」、QWERTYでは「変換停止中・英字で入力」と表示します。自動再起動を打ち切ると「変換の設定」に「変換を再起動」が出ます。手動での再起動を受け持つのは別のスレッドです。自動再起動は変換を要求したスレッドで行うため、描画が遅れることがあります。
- **Zenzスコアラーの障害・タイムアウト時**: スコアラーが起動できない、メモリ不足、または応答遅延を超えた場合は、打鍵を止めずにMozc標準の辞書変換へ切り替えます。「文脈補正オフ」の表示は実装していません（M2、2026-12-01）。
- **プレビューが空のとき**は配列に合わせた案内を出します。未確定の文字と候補がないときは、3.4節に記載した操作を候補欄に表示できます。
- **汎用モードのフォーカス案内**: 上部バーの出力モード表示が`汎用`になります。「フォーカス中のウィンドウへ入力します」という別の表示は実装していません（M2、2026-12-01）。

### 3.8 疲労と到達距離への配慮

- **腕の疲労（ゴリラアーム）軽減**: 視線より15〜25度下、距離0.65〜0.85 mを既定にし、肘を体側に下ろしたまま手首の動き中心で狙える姿勢にします。
- **視野角の抑制**: 湾曲させた幅およそ0.55〜0.70 mに収め、左右の端まで水平30〜40度程度で届くようにします。
- **視認性と目の負担軽減**: VRレンズのグレア（ゴッドレイ）を抑えるため低輝度ダーク背景に高コントラストの文字を配します。複雑な漢字の潰れやちらつきを避けるため、十分なキャンバス解像度（例: 1280×640〜1600×800 px。実機ヘッドセットで調整）と太めのゴシック系フォントを用います。
- **ホバーロックと余裕のある判定**: 十分なキー余白と押下ヒステリシスにより、空中でレーザーを静止させ続ける負担を減らします。

### 3.9 メニュー、プライベート入力、送出の通知

ここに挙げる画面は、M3〜M6のクレートを`trimasel.exe`につないだ2026-12-09に追加しました（[4.1節](#41-プロセス構成)）。説明を読まなくてもその場で意味が分かる言葉で書いています。

- **メニューボタン**: 上部バーに`メニュー`ボタンがあります。押すと上部バーより下をパネルが覆い、同じボタン（表示は`戻る`に変わります）で閉じます。大きなボタン6つの2行目に現在の状態や操作の内容を表示します。`キーボードに戻る`はその下にあります。
- **`変換の設定`**: Mozkeyでは、入力中の自動変換、入力中のZenz補正、確定した補正の記録と再利用、入力後の待ち時間（0〜5000ミリ秒、100ミリ秒刻み）、変換履歴の扱い（覚えて使う、過去の履歴だけ使う、覚えず使わない）を選べます。変換履歴の設定は、`英 / あ`の選択やZenzの補正の学習とは独立しています。Zenz補正には起動時に照合したモデルが必要です。補正がオンの間は自動変換もオンになります。「保存」を押すと共有エンジンをロックし、`ZenzExtension`を通して5項目をまとめて適用します。受理された設定は`config.json`に保存し、起動時とサーバー復旧時に再適用します。未設定ならモデル照合時にZenzを有効にし、補正の学習はオフ、待ち時間はサーバーの値、変換履歴の学習はオンにします。保存された変換履歴の設定を読めないときは、履歴を覚えず使いません（2026-12-25決定）。
- **`英 / あ`キー**: 語を入力している間、その語が英語側と日本語側のどちらにあるかをキーに表示します。今の側を明るい文字と下線で、反対側を薄い文字で示します。キーを押している間は両側の文字が暗くなり、選択側に暗い下線が残ります。キーを押すと語が反対側に切り替わり、その選択を学習します（[3.6節](#36-モード切替なしローマ字入力の設計mozcの到達範囲と追加実装の境界)）。
- **`パスワードなどを入力する`（プライベート入力）**: オンとオフを切り替えるスイッチです。オンの間は、変換もZenzも通さずに打ったキーをそのまま入力し、何も学習しません。状態表示は`変換せず・覚えずに入力中`になり、プレビュー欄にも同じ内容を文で表示します。オンにすると、変換中の下書きを破棄し、それまでに入力した文字の表示を消します。起動時は常にオフです。ASTAROTの`password`欄では、スイッチを使わなくても同じ動作になります。
- **`変換の学習を消す`**: 1回確認してから、TRIMASELの切替学習ストアとMozcの学習データ（[5.4節](#54-学習データの保存場所とプライバシー)）を消去し、結果を表示します。変換が止まっている場合など、消せなかったものがあるときは、結果の画面でそのことを伝えます。
- **`文脈から漢字を選ぶ（Zenz）`**: 2行目にはファイルの状態を表示します。照合に成功しても文脈補正の動作までは確認できません。モデルが入っていないときに押すと、[D2](#d2-zenzモデルの配布方式)の同意画面を開きます。同意画面は、Zenzの働き、モデル名、作者、バイト単位のサイズ、SHA-256、入手元のURL、ライセンス、帰属表示を複数のページで示します。`ダウンロード`は最後のページを表示するまで押せず、通信を始めるのはこのボタンだけです。`ファイルから追加…`は、利用者がモデルのフォルダーにコピーしたファイルを、通信せずに検証します。オーバーレイにはファイルを選ぶ画面がないためです。次の起動時に照合したファイルの場所を渡します。配布用ビルドでは[スコアラーを準備](m6-beta-packaging.md)し、`TRIMASEL_MOZC_ZENZ_MODEL` からこの場所を読み取れるようにします。
- **`ライセンス`**: TRIMASELのライセンス、導入済みモデルの帰属表示、`NOTICE.md`を表示します。`NOTICE.md`は見出しごとに分け、`次の項目`で次の部分へ移れます。表示言語が日本語のときは、日本語の部分を先に並べます。
- **`保存データを消して終了`**: 1回確認し、消すフォルダーを示します。変換を止め、設定や定型文、変換の学習を消します。ユーザー辞書とダウンロードしたモデルも削除して終了します。TRIMASEL本体のフォルダーを削除する前に使う操作です。削除に失敗したときは終了せず、手で削除するフォルダーを表示します。
- 学習や保存データを消す前の確認画面で両方のボタンを同時に離すと、データは消えずに確認画面が残ります。消去するには「消す」か「消して終了」を押し直してください。「やめる」を押すとメニューに戻ります。
- **送出の通知**: 汎用モードで、フォーカス中のウィンドウが確定した文字を受け取らなかったとき（`EmitError::Blocked`、[4.6節](#46-汎用モードunicodeキー入力)）は、キーボードを覆う通知を出します。通知には`文字を送れませんでした`の見出し、理由、まだ送れていない文字を表示します。32文字を超える場合は、`…`に続けて末尾の32文字を表示します。`もう一度送る`は残りをすべて送り直し、`この文字を捨てる`は残りを捨てます。どちらかを選ぶまで通知は閉じないため、後から打った文字が残りの文字を追い越すことはありません。キーボードを閉じても残りの文字は保持します。プライベート入力中は、文字そのものではなく文字数だけを表示します。汎用モードでキーの送信に失敗した場合は、`キーを送れませんでした`と表示し、選べる操作は`閉じる`だけです。ASTAROTモードでは、アプリが`commit`に`accepted: false`を返したときに、文字の再送と破棄を選べる通知を出します。どちらのモードでも、再送と破棄のボタンを同じフレームで離すと両方の操作を取り消します。未送信の文字は残るので、通知でどちらかを押し直してください。

## 4. アーキテクチャ

### 4.1 プロセス構成

```text
+-------------------------------------------------------------------+
|  trimasel.exe（SteamVRオーバーレイホスト兼キーボード本体）        |
|                                                                   |
|  - OpenVRオーバーレイ・レーザー入力  - 2Dキャンバス描画           |
|  - ローマ字／モード切替なしUX制御    - ローカル切替学習ストア     |
|  - ConversionEngine境界              - 子プロセス監視（Job Obj）  |
|  - ASTAROTローカルプロトコル受付     - 汎用文字送出          |
+---------------------+-------------------------------+-------------+
                      |                               |
     Mozc IPC         |（Windows名前付きパイプ、      | ローカルプロトコル（ASTAROTモード）
     (commands.proto) |  隔離プロファイル・専用パイプ）| または入力欄（汎用モード）
                      v                               v
+---------------------------------------+   +-----------------------+
|  mozc_server.exe（同梱）              |   | ASTAROTの薄い受信側   |
|  第1候補: koyasi777/mozkey            |   | またはフォーカス中の  |
|  代替候補: 上流 google/mozc           |   | Windowsアプリ         |
+---------------------+-----------------+   +-----------------------+
                      |
     ローカルIPC      |（Mozkey時のみ。上流Mozc代替時は不要）
                      v
+---------------------------------------+
|  Zenzスコアラー補助プロセス（同梱）   |
|  mozc_zenz_scorer.exe                 |
|    -> llama-server.exe (127.0.0.1)    |
|    -> zenz-*.gguf（端末内モデル）     |
+---------------------------------------+
```

- **子プロセスの終了**　Windowsでは`trimasel.exe`が`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`を設定したジョブ内でMozcの起動プログラムを実行します。変換サーバーとその子プロセスも同じジョブに入ります。上流版Mozcを使う場合は、補正プログラム（`trimasel_zenz.exe`）を同じジョブに加えてから入力を渡します。登録できなければ、Mozcの元の候補をそのまま選べます。TRIMASELが終了すると、異常終了時も含めてWindowsがジョブ内のプロセスを停止します。
- **スコアラー補助プロセスの詳細**: [koyasi777/mozkey](https://github.com/koyasi777/mozkey)の文書（`docs/security/offline_guarantee.md`）によると、`mozc_server.exe`のセッション層（`src/session/zenz_*`）が`mozc_zenz_scorer.exe`を呼び出し、スコアラーが`127.0.0.1`の空き高位ポートで動作するローカル`llama-server.exe`を管理します。対象コミットでの正確な起動引数とプロセス構造は検証項目V2で確認します。
- **プロファイルとIPCの隔離**: MozcのWindows IPC（`IPCPathManager`）は製品識別子（`kProductNameInEnglish`）とユーザープロファイルディレクトリから名前付きパイプとロックファイルを決めます。お使いのPCにGoogle日本語入力、Mozc、MozkeyのOS IMEが入っていても干渉しないよう、同梱`mozc_server.exe`はTRIMASEL専用の隔離プロファイルと専用パイプ名で起動します（具体的な分離手段はV2・V3で確認）。
- **現在の接続状況（2026-12-09確認）**: `trimasel.exe`（`crates/trimasel-app`）は、上の図のすべての要素をつないでいます。変換エンジンは1つで、キーボードとASTAROTローカルプロトコルのサーバーが共有します。実体は、同梱の変換サーバーを`ResilientEngine`経由で動かす`SharedEngine`です（バンドルが見つからない場合は直接ASCII入力）。その手前に、モード切替なしの判定層とローカル切替学習ストア（`crates/trimasel-modeless`）が`ModelessEngine`として入ります。汎用モードでは、確定した文字と編集キーを`Win32SendInputEmitter`（`crates/trimasel-platform`）へ送ります。Windows以外のビルドには汎用モードの送出部がないため、確定した文字はキーボード上に表示するだけです。ローカルプロトコルのサーバー（`crates/trimasel-protocol`）はアプリと同時に起動し、アプリの入力欄が開いている間は同じキーボードを使います。待ち受けを開けなかった場合は、汎用モードだけで動きます。Mozkeyのスコアラーがある場合は起動時に`ModelStore::check`（`crates/trimasel-models`）がローカルファイルを照合します。照合に成功したときだけZenzの起動設定を有効にします。同意、ライセンス、データ削除の画面はキーボードのメニューにあります（[3.9節](#39-メニュープライベート入力送出の通知)）。キーボードは保存済みの配置で開き、`open_keyboard` の `anchor_pose` は使いません。メニューではダウンロードしたモデルだけを削除することはできません。この接続は、Linux上で模擬の変換エンジン、模擬のOpenVRランタイム、実際のローカルプロトコル接続を使って確認しました。SteamVRが動くWindowsでは未検証です（ヘッドセットをつないだWindowsのPCが必要なため）。

### 4.2 オーバーレイ描画方式

ASTAROTのVR実装で実証済みのパターン（`openvr_api.dll`の動的読み込み、`IVROverlay`管理、`ComputeOverlayIntersection`によるレーザー交点計算、グリップ把持移動）を、ASTAROTのコードに依存せずTRIMASEL独自に実装します。

- **オフスクリーンブラウザーキャプチャを採らない理由**:
  - ASTAROTのVR設定画面はオフスクリーンのWebView2を撮影する方式ですが、キーボード用途ではキャプチャ遅延、メモリ消費、OSウィンドウのフォーカス奪取リスクが問題になります。
  - VRキーボードでは低い入力遅延（目標16 ms未満）、高精細な漢字候補描画、そして汎用モードで送信先アプリのフォーカスを絶対に奪わない構造が必要です。
- **描画パイプラインの方針**:
  - キーボード、プレビューバー、候補バー、ホバー中の要素の強調表示をRustのCPU 2Dキャンバスへ描画し（状態やホバーが変わったときのみ再描画。[D4](#d4-オーバーレイの2d描画方式)、2026-11-28決定済み）、プラットフォーム側のオーバーレイアダプター経由でSteamVRへ転送します（`IVROverlay::SetOverlayTexture`または`IVROverlay::SetOverlayRaw`）。
  - 日本語の漢字・かな・記号・英字を鮮明に描画できるテキストシェーピングとグリフ描画を使用します。Windows v1ではWindowsシステムフォントを実行時に読み込みますが、将来のLinuxフォント構成へ差し替えられるようフォント読み込み層を抽象化します（[D8](#d8-オーバーレイ用日本語フォントの供給方式)、2026-11-28決定済み。[4.7節](#47-プラットフォーム境界とlinux実装の余地)）。フォントを1つも読み込めない場合は、Windows上で復旧手順を表示し、キーボードを開く前に終了します。
  - SteamVRとOpenVRはLinuxにも存在するため、オーバーレイのレイアウト、レーザー交点制御、2D描画の中核はWindows専用の描画・ウィンドウAPIへ結び付けません。
  - 手ごとに小さなOpenVRオーバーレイを2つ持ちます。コントローラーに追従する光線（`trimasel.beam.left`／`trimasel.beam.right`、長さ0.25 m）と、交点に置くポインター（`trimasel.pointer.left`／`trimasel.pointer.right`、キーボード面の3 mm手前）です。ポインターはキーボード面のテクスチャには描きません。ポインターは毎フレーム動きますが、独立したオーバーレイなら姿勢の更新だけで動かせるため、1600 x 800のキャンバスを転送するのは内容が変わったときだけで済みます（[m2-overlay.md](m2-overlay.md) 4節）。

### 4.3 Mozcプロトコルクライアント境界

TRIMASELはWindowsの名前付きパイプ越しにMozcのProtocol Buffersセッションプロトコル（[google/mozc `src/protocol/commands.proto`](https://github.com/google/mozc/blob/master/src/protocol/commands.proto)）で`mozc_server.exe`と通信します。

- **セッション管理**:
  - `CREATE_SESSION`: 変換セッションを作成し、`Output.id`（`session_id`）を受け取ります。
  - `DELETE_SESSION`: Mozcが発行したセッションIDでセッションを解放します。カーソル前後の文字列は送りません。文脈をリセットするときは同じセッション内で`RESET_CONTEXT`を使います。
- **キー送信とセッション操作**:
  - `SEND_KEY`: `Input.key`（`KeyEvent`: `key_code`、`special_key`、`modifier_keys`）とともに、ASTAROTから受け取った周辺文脈を`Input.context`（`preceding_text`、`following_text`）として渡し、Zenz文脈補正やMozcの文脈変換に活かします。
  - `SEND_COMMAND`: `SessionCommand`で明示的な操作を送ります。送るのは`SELECT_CANDIDATE`、`HIGHLIGHT_CANDIDATE`、`SUBMIT`、`REVERT`、`RESET_CONTEXT`、`TURN_ON_IME`（`CREATE_SESSION`の直後に、ひらがなモードで送ります）と、Mozcが`Output.callback`で求めたコマンド（Zenz補正など。指定された待ち時間の後に送ります。[4.4節](#44-エンジン境界上流mozcへの差し替え可能性の確保)）です。文節の移動と長さ変更、変換、文字種変換は、`SEND_KEY`のキーイベント（矢印キー、MS-IMEキー配列の`Shift`＋矢印キー、`Space`、`F10`、`F7`）で送ります。
  - **予約のコマンド**: `SWITCH_INPUT_MODE`と`COMMIT_RAW_TEXT`は現在のコードでは使っていません（2026-12-02確認）。モード切替なしの判定層はMozcをひらがなモードのまま保ち、英語の文字列を自分で確定するため（[3.6節](#36-モード切替なしローマ字入力の設計mozcの到達範囲と追加実装の境界)、[m3-modeless-romaji.md](m3-modeless-romaji.md) 3節）、どちらも必要ありません。将来エンジンの使い方を変える場合の選択肢として記載を残します。
  - `GET_CONFIG` / `SET_CONFIG`: サーバーの設定を読み、TRIMASELが管理する設定を書き込んで送り返します。サーバーは隔離プロファイルで動くため、デスクトップIMEの設定には触れません。TRIMASELが管理するのは、キー配列（`session_keymap = MSIME`）、学習（`history_learning_level`）、Mozkeyの場合のライブ変換とZenzの各設定（ライブ補正、フィードバック学習、待ち時間）です。それ以外の項目はサーバーの値のままで、ローマ字入力（`preedit_method`、既定値`ROMAN`）もTRIMASELは設定しません。
- **応答の解釈（`Output`）**:
  - `Output.preedit`: 文節ごとの文字列、読み、`Annotation`（`UNDERLINE`、`HIGHLIGHT`、`NONE`）とカーソル位置をプレビューバーへ反映します。
  - `Output.candidate_window`: 安定した候補ID、表示文字列、補足情報、注目中の候補、候補の総数を候補バーへ反映します。
  - `Output.result`: 確定した文字列（種類が`STRING`のもの）を出力経路へ渡します。
  - `Output.consumed`: サーバーがキーを使ったかどうか。使わなかったキーは入力先の欄へ渡します。
  - `Output.callback`: 待ち時間の後に送るようMozcが求めるコマンド（Zenz補正など）。`ConversionState::async_pending`を立てます（[4.4節](#44-エンジン境界上流mozcへの差し替え可能性の確保)）。MozkeyのZenzライブ補正の状態も`async_pending`と`zenz_applied`に反映します。
  - `Output.all_candidate_words`と`Output.status`は、現在のコードでは読んでいません（2026-12-02確認）。

### 4.4 エンジン境界（上流Mozcへの差し替え可能性の確保）

[ADR 0002](adr/0002-mozc-zenz.md)に従い、上流Mozcの専用サーバーには新しいプロファイルを使います。Zenzが並べ替えるのは既存の候補だけです。更新時には旧プロファイルを残します。

[ADR 0003](adr/0003-mozc-space-selection.md)で、ADR 0002の比較項目にSpaceを押した後の候補の選択位置を加えました。従来の条件を満たしたうえで、同じキー操作で両サーバーの選択位置が一致することを再試験で確認します。それまではMozkeyを既定とします。

Mozkeyから上流`google/mozc`（あるいは将来の別エンジン）へ差し替えても、UI、モード切替なし制御、出力経路を書き直さずに済むよう、内部に`ConversionEngine`境界を設けます。

```text
ConversionEngine（内部インターフェース、crates/trimasel-conversion）
├── flavor() -> EngineFlavor { Mozkey, UpstreamMozc, AsciiFallback }
├── start() / stop() / health() -> EngineHealth
├── capabilities() -> EngineCapabilities { zenz_rescoring, live_conversion, kana_kanji }
├── create_session() -> SessionHandle
├── delete_session(session)
├── set_context(session, preceding_text, following_text)
├── set_field_hint(session, FieldHint)
├── key_delivered(session, KeyStroke)
├── text_discarded(session, text)
├── send_key(session, KeyStroke) -> ConversionState
├── send_action(session, EngineAction) -> ConversionState
│     (Convert, SelectCandidate(id), HighlightCandidate(id), Submit, Revert,
│      MoveSegment, ResizeSegment, TransliterateHalfAscii,
│      TransliterateKatakana, ResetContext)
├── next_async_delay(session) -> Option<AsyncDelay>
├── poll_async(session) -> Option<ConversionState>
├── zenz() -> Option<&mut dyn ZenzExtension>   （Mozkeyのみ）
├── clear_user_history()                       （セッションの外で実行）
└── 既定実装の補助関数: commit_candidate(session, id), revert(session),
      reset(session), settle_async(session, limit)
```

失敗し得る呼び出しは`EngineResult<T>`を返します。図では省いています。

- **設定は生成時に渡す**: `start()`は引数を取りません。各バックエンドは生成時に設定を受け取ります。たとえば`MozcIpcBackend::new(MozcBackendConfig, supervisor, transport)`は、サーバーのフォルダー、隔離プロファイル、パイプ名の接頭辞、時間制限、Zenz設定を受け取ります。Zenz設定は後から`ZenzExtension`で変更できます。
- **非同期の更新はポーリングで受け取る**: 購読の仕組みはありません。ある操作の後に更新が保留されている場合（`ConversionState::async_pending`。Mozcが遅延コールバックで求めるZenz補正など）、呼び出し側は`next_async_delay`で待ち時間を確かめてから`poll_async`を呼びます。`poll_async`は、UIに表示する内容が変わったときに新しい状態を返します。UIのループは自分のタイマーでポーリングし、`settle_async`は保留がなくなるまでポーリングします（画面なしの利用と試験向け）。
- **セッションのリセットと学習履歴**: `EngineAction::ResetContext`は、1つのセッションの変換履歴と周辺文脈をエンジンに忘れさせます（Mozcの`RESET_CONTEXT`）。`SharedEngine`と`ResilientEngine`は、そのセッションを作り直す際に引き継ぐために保存した前後の文章を破棄します。`reset()`はさらに、空文字列を指定して`set_context`を呼びます。どちらも学習データは消しません。学習データの消去は独立したトレイトのメソッド`clear_user_history()`が担います。Mozcは`CLEAR_USER_HISTORY`と`CLEAR_USER_PREDICTION`をセッションの外で処理するため、M3でこの形で追加しました。「学習履歴を消去」（[5.4節](#54-学習データの保存場所とプライバシー)）は、メニューの項目`変換の学習を消す`です（[3.9節](#39-メニュープライベート入力送出の通知)）。キーボードは自分のエンジンの`clear_user_history()`を呼びます。`trimasel.exe`では、このエンジンは`ModelessEngine`です。呼ばれた`ModelessEngine::clear_learning_history`は、TRIMASELの切替学習ストアを消去してから、包んでいるエンジンの同じメソッドを呼び、それぞれの結果を返します。`clear_user_history()`は最初の失敗を返し、メニューはすべて消せたかどうかを表示します。`MozcIpcBackend`は両方のコマンドを送り、`ResilientEngine`は主エンジンへ転送し（主エンジンが停止中は`Unavailable`）、`AsciiFallbackEngine`は何も保存しないため`Ok`を返します。既定の実装は`Unsupported`を返します。
- **入力欄の種類**: `set_field_hint`は、セッションの入力先がどの種類の欄かをエンジンに伝えます。`FieldHint`は`crates/trimasel-conversion`にある型付きの列挙型で、定義は1つだけです。変換バックエンドはこの呼び出しを無視します（既定の実装は`Ok`を返します）。モード切替なしの判定層はこれを使い、`ascii_preferred`の欄では英語を優先し、直接入力の欄とプライベートな欄は変換と学習に渡しません。ローカルプロトコルは自分の`field_hint`の値を網羅的な`match`でこの列挙型に変換するため、名前を読み直す層はありません（[4.5節](#45-astarotプロトコルローカルipc)）。
- **入力欄に届いたキー**: 変換中の文字がないときの`Backspace`のように、エンジンが使わなかったキーは入力先へ送ります。汎用モードではその後でキーボードが`key_delivered`を呼び、モード切替なしの判定層がカーソル前の文字の記録を更新します（[m3-modeless-romaji.md](m3-modeless-romaji.md)の3節）。入力先が受け付けなかった文字を捨てたときは`text_discarded`を呼び、判定層がその文字を記録から取り除きます。変換バックエンドはどちらの呼び出しも無視します（既定の実装は`Ok`を返します）。ローカルプロトコルのサーバーは入力欄の実際の文字を`set_context`へ渡すため、どちらも使いません。
- **2つの呼び出し元が1つのエンジンを使う**: `SharedEngine`は、キーボード（UIスレッド）とローカルプロトコルのサーバー（専用スレッド）が両方とも持つハンドルです。呼び出しのたびに、その間だけロックを取ります。`SharedEngine::start_in_background`は変換サーバーを別スレッドで起動し、準備が整うまでは`AsciiFallbackEngine`と同じ応答を返すため、オーバーレイはすぐに開きます（[3.7節](#37-エラー状態と空状態)）。ただし変換サーバーの起動中は、2つの呼び出しだけ応答が違い、`health()`は`Starting`を返し、`clear_user_history()`は、行っていない削除を行ったと伝えないように、`AsciiFallbackEngine`の`Ok`ではなく`Unavailable`を返します。起動中に呼び出し元が共有エンジンを停止したり別のエンジンに差し替えたりした場合、起動用スレッドは起動完了後にそのエンジンを組み込まずに停止します。`ModelessEngine`はこのハンドルを包み、自身も`ConversionEngine`として振る舞います。`TransliterateHalfAscii`は入力中の語を英語と日本語の間で切り替え、`clear_user_history()`は切替学習ストアを消去してからMozcの学習データを消去します。
- **共通IPCアダプター**: `MozcIpcBackend`（`crates/trimasel-mozc`）が`commands.proto`の名前付きパイプ通信を担い、Mozcの`Output`をTRIMASEL内部の`ConversionState`へ変換します。
- **Mozkeyと上流Mozcの差分隔離**: 両者がセッションの操作に使うのは共通の`commands.proto`プロトコルです。Mozkey固有の機能（Zenzスコアラー管理、Zenz設定項目、スコアラー監視）はアダプター内の任意拡張（`ZenzExtension`）に閉じ込めます。上流版`google/mozc`への切り替え試験では同梱の`mozc_server.exe`を差し替え、`ZenzExtension`をオフにします。UIやモード切替なし制御、ASTAROTプロトコルや汎用送出の仕組みは変わりません。

### 4.5 ASTAROTプロトコル（ローカルIPC）

**Windows からの送信（Protocol 2、ASTAROT ADR-044）**。汎用モードでプライベート入力を使っていないとき、変換結果を確定するたびに同じユーザーの ASTAROT 入力パイプと nonce を確認する。接続ごとに準備完了の通知を検証し、LF 終端の JSON を1件送って応答を読む。パイプの空き待ちと接続後の通信全体の上限はそれぞれ1秒。キューへの受け入れをもって送信完了とする。受信口がない場合、検証できない場合、明示的に拒否された場合は元の入力欄に送る。書き込み後に受領が不明な場合は、再送も入力欄への送信も行わない。キーの転送、プライベート入力、入力欄への再送、確認用メッセージ、v1 専用入力欄は対象外。待ち受けは ASTAROT が管理する。

**任意の文章確認機能**。起動時に `--astarot-review` を指定すると、ASTAROT 0.11.0 用に [ADR-041](https://github.com/kein5/astarot/blob/main/docs/adr/adr-041-trimasel.md) に沿った専用の受け口を開きます。Linux では双方が `$XDG_RUNTIME_DIR/trimasel/astarot.sock` で相手の UID を照合します。Windows では利用者専用のパイプ `\\.\pipe\trimasel-astarot-<SID>` で、起動ごとに `%LOCALAPPDATA%\TRIMASEL\astarot.nonce` に書いた確認値を通知します。1接続につき末尾の LF を除いて最大 256 KiB の確認依頼を1件受け付けます。成功の応答はメモリ上の確認待ちに入ったことを表します。表示中の1件のほかに8件まで待機できます。受信しても入力欄を開いたりメッセージを送信したりしません。原文に Unicode の制御文字（Cc）、行区切り（U+2028）、段落区切り（U+2029）のいずれかが含まれる場合は、文全体を確認と破棄だけに限定します。この連携は 1.0.0 の公開条件に含めません。

ASTAROT の [PR #2203](https://github.com/kein5/astarot/pull/2203) はメッセージ欄用に変換エンジンだけを利用します。配布画面と以下のオーバーレイ通信には未接続です。Windows で明示的に選んだときだけ、サーバーと専用プロファイルの絶対パスを渡し、履歴と Zenz を無効にします。ホストが `history_learning = false` を指定すると設定変更後も履歴は無効です。OS 入力に戻すときや通信失敗時にはセッションを破棄してサーバー群を停止します。

ASTAROT（および将来対応する他VRアプリ）が薄い受信側だけを持てば済むよう、小さく版管理されたローカル専用プロトコルを定義します。M5が`crates/trimasel-protocol`に版`v1`を実装しており、すべての項目、上限、エラーコードは通信仕様の正本である[m5-local-protocol.md](m5-local-protocol.md)にあります。この節はその実装に合わせています（2026-12-02更新）。当初のこの節と[Issue #10](https://github.com/kein5/trimasel/issues/10)が食い違っていた点では、M5はIssue #10に従いました（変更点は[m5-local-protocol.md](m5-local-protocol.md)の5節）。

#### 通信路とフレーミング

- **Windowsでの通信路（2026-11-28決定済み、[D3](#d3-astarotローカルプロトコルの通信路)）**: 現在のWindowsユーザーのみにアクセス権を制限したDACL付きWindows名前付きパイプ（`\\.\pipe\trimasel-ipc-v1-<user-sid>`）。ポート競合やファイアウォール警告が発生しません。この決定はWindowsでの通信路に限られ、プロトコル自体はWindows専用にしません。LinuxなどのUnix系では、M5はソケットファイル`$XDG_RUNTIME_DIR/trimasel/ipc-v1.sock`を使います。
- **フレーミング（通信路から独立）**: 1行に1つのUTF-8 JSONオブジェクトを置く改行区切りJSON（NDJSON）で、1フレームは最大1 MiBです。スクリプトから扱いやすく、壊れたフレームがあっても後続のフレームに影響しないため、M5では長さヘッダー方式ではなくNDJSONを選びました。全フレームにプロトコル版（`"v": 1`）と`"type"`を含め、相手が知らない項目は無視します。通信路から独立させておくことで、Linux実装ではメッセージ仕様やセッション動作を変えずにUnixドメインソケットへ差し替えられます（[4.7節](#47-プラットフォーム境界とlinux実装の余地)）。

#### メッセージ一覧

`?`を付けた項目は省略できます。

| メッセージ | 方向 | 主な項目 | 役割 |
|---|---|---|---|
| `hello` | クライアント → TRIMASEL | `client_name`, `client_version?`, `capabilities?` | 接続で最初に送るメッセージ。 |
| `welcome` | TRIMASEL → クライアント | `protocol_version`, `server_version`, `engine_status`（`ready` \| `starting` \| `degraded`）, `capabilities` | 接続受理と変換エンジンの準備状態を通知。 |
| `open_keyboard` | クライアント → TRIMASEL | `session_id`（クライアントが決める）, `request_id?`, `field_id`, `initial_text?`, `cursor_pos?`, `selection_end?`, `field_hint?`（`chat` \| `search` \| `multiline` \| `ascii_preferred` \| `ascii_only` \| `url` \| `password`）, `purpose?`, `max_length?`, `anchor_pose?` | 現在の文字列とカーソル文脈を添えてキーボード表示を要求。`purpose`は表示用の名前、`anchor_pose`はSteamVRの立位トラッキング空間での姿勢。 |
| `keyboard_opened` | TRIMASEL → クライアント | `session_id`, `request_id?` | キーボードを表示し、対象入力欄へ紐付けたことを応答。 |
| `composition_update` | TRIMASEL → クライアント | `session_id`, `preedit`, `segments`, `active_segment`, `cursor` | 変換中の任意プレビュー通知（確定のみ扱うクライアントは無視可）。`password`、`ascii_only`、`url`の欄では送らない。 |
| `commit` | TRIMASEL → クライアント | `session_id`, `commit_id`, `text`, `edit_mode`（`insert_at_cursor` \| `replace_selection` \| `replace_all`）, `submit_field`（`bool`）, `cursor_pos?` | 確定文字列を送信。`submit_field: true`は最終送信（Enter）を示す。`cursor_pos`は`replace_all`の後のカーソル位置。 |
| `commit_ack` | クライアント → TRIMASEL | `session_id`, `commit_id`, `accepted`, `updated_text?`, `updated_cursor_pos?` | 反映完了と更新後の文脈を返却。 |
| `close_keyboard` | クライアント → TRIMASEL | `session_id`, `reason`（`field_closed` \| `app_hidden` \| `user_action`） | 入力欄が閉じた際などにキーボード終了を指示。 |
| `keyboard_closed` | TRIMASEL → クライアント | `session_id`, `reason`（`submitted` \| `user_dismissed` \| `cancelled` \| `client_closed` \| `superseded`）, `has_draft` | セッション終了を通知。 |
| `ping` / `pong` | 双方向 | `ts_ms` | 相手プロセスの死活監視（10秒間何も送ってこないクライアントにはTRIMASELから`ping`を送る）。 |
| `error` | 双方向 | `code`, `message`, `session_id?`, `request_id?`, `recoverable` | 構造化エラー通知（`unsupported_version`、`busy`、`invalid_field`、`engine_unavailable`、`invalid_message`、`handshake_required`、`unknown_session`、`unknown_commit`、`frame_too_large`）。 |

**`field_hint`の値**: `chat`（既定）、`search`、`multiline`は通常の変換入力です。`ascii_preferred`はすべての語を英語優先にし、日本語は1回の操作で選べる状態に保ちます。`ascii_only`と`url`は変換せずにキーをそのまま入力します（`ascii_only`は印字可能なASCIIだけを受け付けます）。`password`はプライベートモードにします（[5.4節](#54-学習データの保存場所とプライバシー)）。`ascii_only`と`url`は[Issue #8](https://github.com/kein5/trimasel/issues/8)で定めた値で、M3とM5のコード（2026-12-01）はほかの5つの値とあわせて受け付けます。ローカルプロトコルはこれ以外の値を`invalid_message`（`recoverable: true`）で拒否します。接続は保たれ、クライアントは既知の値で`open_keyboard`を送り直せます。2026-12-09以降、規則はこれ1つです。モード切替なしの判定層は、以前は未知の名前を`chat`として読んでいました。この読み方を削除し、判定層はプロトコルから型付きの`FieldHint`を受け取ります（[4.4節](#44-エンジン境界上流mozcへの差し替え可能性の確保)）。未知の値を`chat`として扱わずに拒否するのは、この版が知らない種類の欄が、新しい種類の秘密の欄のように、変換や学習をしてはいけない欄かもしれないためです。検討した選択肢は[ADR 0001](adr/0001-reject-unknown-field-hint.md)に記録しています。

#### ライフサイクルとASTAROT側が用意すべき範囲

1. **接続**: ASTAROTはTRIMASELのローカル通信口へ接続し、`hello`を送って`welcome`を待ちます（未起動時に設定に応じて`trimasel.exe`を起動する運用も可）。
2. **起動要求**: 利用者がASTAROTのVR UIで入力欄を開くと、ASTAROTは`open_keyboard`を送ります。同じ接続では毎回新しい`session_id`を使います。現在の文字列、カーソル位置、`field_hint`も添えます。

   使用済みのIDを指定すると、TRIMASELは現在のセッションを保ったまま`invalid_field`を返します。`commit_ack`は確定を受け取った接続で返します。
3. **入力と確定**: レーザー入力、かな漢字変換、候補選択、Zenz文脈補正（キーをそのまま入力する`password`、`ascii_only`、`url`の欄を除き、`initial_text`のうち`cursor_pos`の前後それぞれ最大256文字を、Mozcの`preceding_text`と`following_text`へ渡す）はすべてTRIMASELが処理します。確定時にTRIMASELが`commit`を送り、ASTAROTは入力欄へ反映して`commit_ack`を返します。

   再送と破棄は通知を表示したときの入力欄と一覧にだけ適用します。操作が反映される前に欄が切り替わるか一覧が変わると、TRIMASEL は操作を取り消します。再送待ちの文字が残っていれば最新の通知を確認して押し直してください。

   アプリが確定を拒否して `updated_text` を返さなかった場合は、プレビューでカーソルより前の文字を隠します。未確定の文字と再送の通知は隠しません。再送の成否にかかわらず、新しい応答の本文を入力欄に反映できた時点で表示を戻します。

   アプリが本文を返さずに編集を承認したあとで、その編集より古い本文が届いても採用しません。プレビューの文脈を隠し、`Backspace` と `Delete` による全置換を止めます。承認済みの編集より新しい本文を反映できた時点で表示と全置換を再開します。
4. **終了と切断**: どちらからでも正常終了できます。同時に有効なセッションは1つとし、どのクライアントからでも新規`open_keyboard`が届くと現在のセッションを置き換えます（元のクライアントには`reason: "superseded"`の`keyboard_closed`を送ります）。クライアントが切断されるか30秒間何も送ってこない場合、TRIMASELはそのセッションを終了し（`client_closed`）、ほかのクライアントへの対応を止めずに続けます。
5. **ASTAROT側の責務の限界**: ASTAROTが用意するのは（a）ローカル接続管理、（b）入力欄開閉に伴う`open_keyboard`／`close_keyboard`送信、（c）`commit`の反映と`commit_ack`返却だけです。候補描画、ローマ字処理、Mozc通信はASTAROT側へ持ち込みません。

### 4.6 汎用モード（Unicodeキー入力）

汎用モードでは、フォーカスのあるWindowsの入力欄へ確定文を送ります。Unicode版のEditと対応するRich Editには、`EM_REPLACESEL`でUTF-16文字列を一度に渡します。入力は元に戻せます。失敗した場合は自動で送り直さず、失敗を通知します。ほかの入力先には`SendInput`を使います。

標準の Unicode 版 EDIT では選択範囲を置き換えた後に文が収まるかを送信前に調べます。問い合わせるのは文字数の上限と現在の長さ、選択範囲の位置だけです。

上限を超える場合や確認できない場合は選択範囲を残し、未送信の文を再送待ちにします。Rich Edit はこの確認の対象外です。

文字を直接渡す欄では、編集キーを送る前に選択範囲を調べます。次の入力を渡す前に、同じ欄にフォーカスがあり、カーソル位置や選択範囲が想定どおりであることを確かめます。Deleteではカーソルが動かないことがあるため、本文が短くなったことも確認します。確認できなければ、確定文のうち未送信の部分だけを再送待ちにします。送ったキーは繰り返しません。詳しくは[編集キーの処理順](m4-generic-delivery.md#判断セット628)を参照してください。

- **SendInputを使う場合**
  - 確定したUTF-8文字列をUTF-16コード単位列へ変換します。
  - 各コード単位に対して`wVk = 0`、`wScan = コード単位`、`KEYEVENTF_UNICODE`を設定した`INPUT_KEYBOARD`（押下と離上の組）を送出します。
  - 基本多言語面（BMP）外の文字（絵文字や一部の漢字）はUTF-16の上位／下位サロゲートペアに分割し、Win32 `SendInput`の仕様に従って連続したイベントとして送ります（[Microsoft Learn: `KEYBDINPUT`](https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-keybdinput)）。
  - 未変換時の編集キーは標準の仮想キー（`VK_BACK`、`VK_RETURN`、`VK_TAB`、`VK_LEFT`、`VK_RIGHT`、`VK_HOME`、`VK_END`、`VK_DELETE`。Issue #9）で送出します。実装の詳細は[docs/m4-generic-delivery.md](m4-generic-delivery.md)にあります。
  - `trimasel.exe`はフォーカスを奪うウィンドウを持たない構成（診断ウィンドウを出す場合も`WS_EX_NOACTIVATE`）とし、VRオーバーレイ操作で送信先アプリのキーボードフォーカスを失わせません。
- **汎用モードの既知の限界**:
  1. **送信先アプリ内での未確定表示ができない**: 送信先アプリには確定するまで文字が渡らないため、未確定文字の下線表示や候補選択はすべてTRIMASELのオーバーレイ上だけで完結します。
  2. **フォアグラウンドフォーカスへの依存**: `SendInput`はグローバルなフォーカス中ウィンドウへ送られます。別ウィンドウへフォーカスが移ったり、ゲーム内のテキスト欄がフォーカスを失ったりすると誤送信や取りこぼしが起きます（[Microsoft Learn: `SendInput`](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendinput)）。
  3. **UIPI（ユーザーインターフェイス特権の分離）の制限**: 標準ユーザー権限のプロセスから管理者権限（昇格済み）ウィンドウへの`SendInput`はWindowsによって静かに遮断されます。TRIMASELは管理者権限を要求しないため、昇格済みウィンドウへの汎用入力は非対応です。
  4. **アプリごとの入力実装の癖**: `TranslateMessage`／`WM_CHAR`を通さずDirectInputやRaw Inputで直接キーボードを読むゲームでは`KEYEVENTF_UNICODE`が無視されます。一部のUnity・Chromium系入力欄では、高速な連続送出の取りこぼし、サロゲートペア非対応、送信先ウィンドウ側でOS IMEがオンのままだと誤動作する問題が起こり得ます。
  5. **入力欄の既存文脈が読めない**: 送信先アプリに既に入っている文字列を取得できないため、Zenz文脈補正が参照できるのは現在のTRIMASELセッション内で入力した範囲に限られます。

### 4.7 プラットフォーム境界とLinux実装の余地

v1の実装対象はWindowsとSteamVRですが、2026-11-28の決定に伴う設計条件として**将来のLinux実装の余地を残す**ことを定めます。OSに依存する仕組みはすべてプラットフォーム境界の内側へ閉じ込め、変換制御、モード切替なしUX、ASTAROTプロトコル、2Dキーボード描画・レイアウトの中核はOS非依存に保ちます。

| 対象領域 | OS非依存の中核 | Windows v1のアダプター | 将来のLinuxアダプター |
|---|---|---|---|
| **プロセス管理** | 子プロセスの寿命管理状態機械（起動、停止、再起動バックオフ、孤立防止） | Windows Job Object（`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`） | `PR_SET_PDEATHSIG`／プロセスグループまたはPID-fd監視 |
| **ASTAROTローカルプロトコル** | 版管理されたUTF-8 JSONフレーミングとセッション状態機械 | 現在ユーザー限定DACL付きWindows名前付きパイプ（`\\.\pipe\trimasel-ipc-v1-<user-sid>`）（[D3](#d3-astarotローカルプロトコルの通信路)） | Unixドメインソケット（例: `$XDG_RUNTIME_DIR/trimasel/`配下） |
| **MozcセッションIPC** | Protobuf `commands.proto`クライアントと`ConversionEngine`変換層 | Windows名前付きパイプ通信路 | Unixドメインソケット通信路（Linux版Mozcの標準IPCと整合） |
| **汎用モードの文字注入** | 確定UTF-8文字列と制御キーを受け取る`TextEmitter`境界 | Win32 `EM_REPLACESEL` / `SendInput`（`KEYEVENTF_UNICODE`＋サロゲートペア）（[D7](#d7-汎用モードでのクリップボード貼り付け代替)） | Linux向けのOS入力バックエンド（例: X11／Wayland／uinput） |
| **フォント読み込み** | 2Dテキストレイアウト層へフォントデータを提供する`FontProvider`抽象層 | Windowsシステムフォントの実行時ローダー（游ゴシックUI、メイリオ、Segoe UI）（[D8](#d8-オーバーレイ用日本語フォントの供給方式)） | Linuxのシステムフォント探索（例: Fontconfig） |
| **オーバーレイとVRランタイムホスト（`VrBackend`）** | オーバーレイ状態、キー配置、レーザー交点計算、`tiny-skia`＋`cosmic-text`上の薄いRust CPU 2Dキャンバス（[D4](#d4-オーバーレイの2d描画方式)、[D15](#d15-cpu-2dキャンバスの実装構成)）。M2からOpenVR・OpenXR双方を見据えた`VrBackend`境界を設計（[D16](#d16-openvrとopenxrの境界vrbackend)） | `openvr_api.dll`動的ローダーおよびWindows向けテクスチャ／Raw転送（v1 OpenVR） | `libopenvr_api.so`動的ローダー（OpenVR）またはOpenXRオーバーレイ拡張（`XR_EXTX_overlay`／Monado／WiVRn） |
| **保存パス** | 論理ルート（`profile`、`models`、`config`） | `%LOCALAPPDATA%\trimasel\` | XDGベースディレクトリ（`$XDG_CONFIG_HOME`、`$XDG_DATA_HOME`） |

この境界で守る主な制約は次のとおりです。

1. **プロトコルの通信路独立**: D3の決定はWindowsでの通信路に限ります。メッセージ仕様、UTF-8 JSONフレーミング、セッションの意味論にWindows固有の前提を持ち込まず、LinuxではUnixドメインソケットへそのまま差し替えられるようにします。
2. **フォント読み込みの抽象化**: D8のフォント読み込みはUIやレイアウトからWin32／DirectWriteを直接呼ばず、`FontProvider`境界越しに行い、Linuxのフォント構成へ差し替えられる余地を残します。
3. **OpenVR中核のWindows非依存**: SteamVRとOpenVRはLinuxにも存在するため、オーバーレイの操作ループとCPU 2Dキャンバス描画の中核はWindows専用APIに結び付けません。

## 5. 変換の設計

### 5.1 Mozkeyの同梱構成

[koyasi777/mozkey](https://github.com/koyasi777/mozkey)の文書に基づくWindows向け変換バンドルの想定構成は次のとおりです。

- `mozc_server.exe`: Mozkeyビルドの変換サーバー。セッション層（`src/session/zenz_*`）、ローマ字コンポーザー、変換エンジン、OSSシステム辞書（実行ファイル内蔵または外部`.data`、V2で確認）を含みます。
- `mozc_zenz_scorer.exe`: `mozc_server.exe`とZenz推論バックエンドを仲介するローカル補助バイナリ。
- `llama-server.exe`: スコアラーが`127.0.0.1`で管理するローカル`llama.cpp`推論サーバー。
- ZenzのGGUFモデルファイル（例: `zenz-v3.2-small-Q5_K_M.gguf`などの検証済み版）: 明示同意後のオンデマンドダウンロードによりTRIMASELのユーザーモデルディレクトリへ保存（[D2](#d2-zenzモデルの配布方式)、2026-11-28決定済み）。

**演算デバイスの選定**: SteamVRとVRゲームはGPUのフレームタイミングに敏感なため、小型GPT-2相当のZenzモデルは既定で**CPU推論のみ**とし、VRコンポジターのVRAMやGPU負荷と競合させません。CPU推論の遅延とメモリ消費は検証項目V3で実測します。

### 5.2 辞書とデータファイル

- **システム辞書**: Mozcのオープンソース辞書（`src/data/dictionary_oss/`）から構築します。Google日本語入力の商用辞書は含まれないため使用しません。
- **ユーザー辞書**: TRIMASEL専用のプロファイルフォルダーに保存し、VR特有の用語やフレンド名などをデスクトップIMEと干渉せずに登録できます。
- **モード切替なし用英語語彙リスト**: 頻度の情報を持たない小規模な英単語の一覧（`crates/trimasel-modeless/data/english.txt`。`trimasel-modeless`クレートに組み込み）を、利用者ごとのローカル切替履歴と組み合わせて使います。ローマ字としても自然に読める語には印を付け、実際には英語として使う語を`+`、かな読みも一般的な日本語になる語を`?`で示します（[m3-modeless-romaji.md](m3-modeless-romaji.md) 2節・8節）。この一覧はTRIMASELのために話題ごとに作成したもので、TRIMASELのMITライセンスに含まれます。
  - **保守担当者の判断（[Issue #8](https://github.com/kein5/trimasel/issues/8)、2026-12-02）**: この自作の一覧を維持し、必要に応じて話題ごとに語を足します。外部の単語リストは採用しません。

### 5.3 Zenzモデルの扱い

[上流版の比較試験](../tools/local-zenz/README.md)では同じ検証済みモデルを別プロセスでCPU実行します。llama.cpp v0.7.0は無改変で使います。かなの末尾で入力が止まるか、利用者が変換を指示するとMozcから候補を取得します。選択中の文節の既存候補と完全に一致した場合だけ順位を変えます。自動変換後に入力を再開するときは読みに戻してから編集します。選択と学習には元のMozcのIDを使います。配布版の既定はMozkeyのままです。

- 対応するZenzモデルは、上流リポジトリ、コミット／リビジョン、ファイル名、サイズ、SHA-256チェックサムで厳密に固定します。
- モデルはオンデマンドダウンロードで取得します（[D2](#d2-zenzモデルの配布方式)、2026-11-28決定済み）。モデル名、ファイルサイズ、ライセンスを表示して明示的な同意を得るまで通信を行いません。
- 取得したモデルファイルは、読み込み前に固定のSHA-256と照合します。
- モデルが未配置の場合（同意前、オフライン利用、利用者が無効化した場合）でも日本語入力を止めず、Zenz補正オフの`mozc_server.exe`で動作させます。

### 5.4 学習データの保存場所とプライバシー

[上流版の検証用ビルド](../tools/upstream-mozc/README.md)には専用の`profile/mozc-upstream`を使います。Mozkeyの履歴は取り込みません。全データの削除は両方が対象です。

- **専用保存先**: 可変データと設定はすべてTRIMASEL専用ディレクトリ（例: `%LOCALAPPDATA%\trimasel\`）へ隔離します。
  - `profile\mozc\`: 隔離したMozc／Mozkeyユーザープロファイル（変換学習DB、ユーザー辞書、Mozc設定）。
  - `profile\overrides.json`: TRIMASELの日英切替学習データ（JSON形式、`"format": "trimasel-overrides"`、版1。最大2,000件で、一時ファイルを書いてから置き換える方式で保存します）。利用者が自分で選んだ言語で語を確定したときだけ書き込み、語、選んだ言語、回数、変更順を保存します。日時は保存しません（[m3-modeless-romaji.md](m3-modeless-romaji.md) 4節）。
  - `models\`: 検証済みZenzモデルファイル（オンデマンド取得時）。
  - `phrases.txt`（任意）。利用者がUTF-8の平文で1行に1文ずつ保存します。1文はUnicodeスカラー値で140文字まで、ファイルは64 KiBまでです。空行と行の両端の空白は無視します。行内の制御文字とUnicodeの行区切り文字・段落区切り文字は受け付けません。履歴から文を収集しません。学習を消去してもこのファイルは残ります。
  - `config.json`: 配置、レーザー、キーリピート、触覚フィードバック、言語、フォント、変換の設定。
- **プライバシー保証**:
  - 入力文字、変換中文字列、入力欄の文脈、学習DBはお使いのPCの外へ一切送信しません。
  - MozkeyはMozcの使用統計・クラッシュ送信機能を無効化（Null実装化）しており（`docs/security/offline_guarantee.md`）、TRIMASELも利用統計の送信を有効にせず、入力内容を含むログを外部へ出しません。`config.proto`に残る利用統計の項目（`GeneralConfig.upload_usage_stats`）はAndroid専用で既定値が`false`のため、TRIMASELは設定していません（2026-12-02確認）。
  - **パスワード／プライベートモード**: ASTAROTから`field_hint: "password"`を受け取ったとき、または利用者が手動でプライベートモードをオンにしたときは、かな漢字変換とZenz評価をバイパスして直接ASCII入力とし、学習履歴を一切書き出しません。
  - **利用者による消去**: 「学習履歴を消去」は、キーボードのメニューにある項目`変換の学習を消す`です（[3.9節](#39-メニュープライベート入力送出の通知)）。Mozcの学習データ（`CLEAR_USER_HISTORY`と`CLEAR_USER_PREDICTION`。[4.4節](#44-エンジン境界上流mozcへの差し替え可能性の確保)）とTRIMASELの切替学習ストアをまとめて消去します。メニューでの操作は2回です。項目を押すと確認の画面が開き、その画面の`消す`を押すと消去します。

## 6. ライセンス台帳

検証用サーバーは[Mozc 3.35.6354](https://github.com/google/mozc/blob/0136c35782536cb43d710575c311cd4185982738/LICENSE)（2026-10-27）を使います。以下のMozcと辞書の条件に従い、配布前にリンク対象を監査します。

開発に使う[pstackのスキル](agent-tools.md)は別途取得します。Windows配布物には含めません。

リポジトリには開発専用の[Impeccable](https://github.com/pbakaus/impeccable)を含めます。[Apache 2.0ライセンス](../skills/impeccable/LICENSE)と[platform-design-skillsおよびmodern-screenshotのMIT表記](../skills/impeccable/NOTICE.md)をスキルと一緒に保持します。Windows配布物には含めません。

この設計で挙げたすべてのサードパーティ製コンポーネントを以下に整理します。「要確認事項」が解消し`NOTICE.md`へ記録するまでは採用・同梱しません。「V1確認済み（2026-11-29）」と記した項目は[Issue #2](https://github.com/kein5/trimasel/issues/2)の一次情報監査に基づく記録です（ライセンス原文と一次情報の読み取りであり、法的助言ではありません）。

| コンポーネント | TRIMASELでの役割 | 既知のライセンス | 出典 | 要確認事項 |
|---|---|---|---|---|
| **TRIMASEL** | VRキーボード本体 | MIT（`Copyright (c) 2026 Keisuke Namba`） | [LICENSE](../LICENSE) | 同梱する全コンポーネントとMIT配布の両立性を確認。 |
| **koyasi777/mozkey** | 第1候補の変換サーバー（`mozc_server.exe`、`src/session/zenz_*`、`mozc_zenz_scorer.exe`） | **BSD-3-Clause**。上流の LICENSE に Mozkey 貢献分の条件が明記されています。 | [v1.4.0](https://github.com/koyasi777/mozkey/blob/1e1e7e4/LICENSE)（`1e1e7e4`、2026-12-13 公開）、[フォーク](https://github.com/kein5/mozkey/commit/5381ecda) | 最新安定版に直接移行するため 2026-12-18 に保守担当者が14日ルールの例外を承認。英語入力の例外、プリセット自動更新、外部辞書は無効。daily、Qt ツール、モデル、ビルド済みサーバーは同梱しません。 |
| **ローマ字テーブル** | サーバーに組み込み | 簡略化AZIK、新月、せおと、せおと Plus は MIT。せおとの2配列は Google の BSD 表記も必要。 | [v1.4.0](https://github.com/koyasi777/mozkey/tree/1e1e7e4/src/gui/config_dialog/roman_table_presets) | [表記](../NOTICE.md)3.3節に4件を収録。 |
| **google/mozc**（および`dictionary_oss`） | Mozkeyの上流基盤および代替変換エンジン | BSD-3-Clause（`Copyright 2010-2018, Google Inc.`）。`src/data/dictionary_oss/`は**IPAdic（NAIST）**と**ICOT（「NO WARRANTY」）**の表記が必要、沖縄辞書はパブリックドメイン（V1確認済み 2026-11-29）。 | [github.com/google/mozc](https://github.com/google/mozc)（`src/data/dictionary_oss/README.txt`） | バイナリへNAIST・ICOT表記を添える（`mozc_server.exe`に組み込まれた辞書データも対象）。代替構成を使う場合は14日以上前のコミットに固定する。 |
| **mozc-ffi** | 評価のみ。依存やバイナリの追加なし | BSD-3-Clauseと内蔵Mozc・辞書の条件 | [v0.3.0](https://github.com/Malorn44/mozc-ffi/blob/v0.3.0/LICENSE), [notices](https://github.com/Malorn44/mozc-ffi/blob/v0.3.0/THIRD_PARTY_NOTICES.md) | 2026-11-13公開。採用前にリンクする全ライブラリとRustの依存を確認し、必要な表記を転載する。 |
| **Zenzモデル**（`Miwa-Keita/zenz-v3.2-small-gguf`） | かな漢字文脈補正用のローカルGPT-2相当ニューラルモデル（利用者が任意でダウンロード、非同梱） | **`CC-BY-SA-4.0`**（V1確認済み 2026-11-29、リビジョン`ef3e66e`。基盤モデル`ku-nlp/gpt2-small-japanese-char`も`CC-BY-SA-4.0`）。Mozkeyの`Apache-2.0`表記は古い。 | [huggingface.co/Miwa-Keita/zenz-v3.2-small-gguf](https://huggingface.co/Miwa-Keita/zenz-v3.2-small-gguf)（固定リビジョン`ef3e66e3665fe6a19598e6578e9b88a994b647fd`、2026-11-07。14日ルール適合） | Hugging Faceのリビジョン`ef3e66e`から[6.2節](#62-zenzモデルの帰属表示文面と表示場所)の帰属表示と4か所の表示場所を満たして[D2](#d2-zenzモデルの配布方式)を実装する。MozkeyのリポジトリやMSIからは取得しない。モデルを更新するたびに再確認する。 |
| **Mozkey のライブラリ** | サーバーと起動補助は Abseil と WIL、サーバーは protobuf と utf8_range も使用。スコアラーは Windows API を使用 | Abseil 20260107.1 は Apache-2.0、WIL 1.0.230629.1 と libc++ 由来の部分は MIT、protobuf 34.1 は BSD-3-Clause、utf8_range は MIT | [フォークの固定版](https://github.com/kein5/mozkey/blob/5381ecda/src/MODULE.bazel)、各アーカイブの LICENSE、WIL の ThirdPartyNotices.txt、protobuf の third_party/utf8_range/LICENSE。[表記](../NOTICE.md)3.2節 | 2026-12-18 に Windows x64 で Bazel のリンク入力とインポートを確認。zlib はビルドツール専用。 |
| **生成データ** | サーバーの辞書と読み上げ用データ | Japanese Usage Dictionary 2025-01-25 は BSD-2-Clause、Tamachi の MIT 表記を維持。日本郵便の2種は自由に再配布可能 | [用例辞書](https://github.com/hiroyuki-komatsu/japanese-usage-dictionary/blob/2025-01-25/LICENSE)、[クレジット](https://github.com/kein5/mozkey/blob/5381ecda/src/data/installer/credits_en.html)、[郵便番号](https://www.post.japanpost.jp/service/search/zipcode/download/readme.html)、[大口事業所](https://www.post.japanpost.jp/service/search/zipcode/download/office/readme.html) | OSS 辞書の更新時に `//dictionary:zip_code_data` を再確認する。 |
| **llama.cpp** | CPU 推論。UI 資産と TLS ライブラリは含まない | 本体、cpp-httplib、nlohmann/json、rotate-bits、sgemm、YaRN、ggllm.cpp は MIT。xxHash は BSD-2-Clause。SHA-1、SHA-256、Base64、stb_image、miniaudio、subprocess.h はパブリックドメイン | [github.com/ggml-org/llama.cpp](https://github.com/ggml-org/llama.cpp)（`v0.7.0` `620d222`、2026-10-15公開。14日ルール適合）、[表記と原文の場所](../NOTICE.md)4節 | 2026-12-18 に Mozkey の2パッチを適用した Windows x64 MSVC ビルドで Ninja のリンク入力とインポートを確認。UI 資産0件、TLS ライブラリなし。 |
| **OpenVR SDK / API**（`ValveSoftware/openvr`） | SteamVRオーバーレイおよびコントローラー姿勢・交点API | BSD-3-Clause | [github.com/ValveSoftware/openvr](https://github.com/ValveSoftware/openvr) | **M2で決定（2026-12-01）**: `openvr_api.dll`は実行時にSteamVRのインストール先から読み込み、再配布しない。`crates/trimasel-openvr/src/ffi.rs`のFFI宣言はSDK v2.15.6（2026-03-27）のヘッダーに従い、SDKのファイルは含めない。念のためBSD-3-Clauseの表示を`NOTICE.md` 7節に載せている（[m2-overlay.md](m2-overlay.md) 6節）。 |
| **Meltype**（`yksr-melt/Meltype`） | UX着想元のみ（モード切替なしローマ字入力のアイデア） | GPL-3.0 | [github.com/yksr-melt/Meltype](https://github.com/yksr-melt/Meltype) | **不採用**。コード・モデル・辞書を一切流用しないクリーンルーム設計を徹底。 |
| **オーバーレイ用日本語フォント** | オーバーレイ上の漢字・かな描画 | Windowsシステムフォントを実行時に利用（v1は非同梱） | [D8](#d8-オーバーレイ用日本語フォントの供給方式)（2026-11-28決定済み） | v1では同梱せず、Linux移植性のため抽象化した`FontProvider`越しに読み込む。M2は`%WINDIR%\Fonts`と利用者別の`%LOCALAPPDATA%\Microsoft\Windows\Fonts`を読む。将来OFL-1.1フォントを同梱する場合は名称・版・全文を`NOTICE.md`へ記録。 |
| **M1 変換中核の Rust クレート**（`prost` 0.14.6、`windows-sys` 0.61.2 とその依存） | `trimasel.exe` 内の Protobuf の符号化と Win32 呼び出し | Apache-2.0（`prost`、`prost-derive`）、MIT（`bytes`）、MIT OR Apache-2.0（その他）。`unicode-ident` は Unicode-3.0 も加わる（2026-12-01 に crates.io の情報で確認） | 版、公開日、ライセンス: [m1-conversion-core.md](m1-conversion-core.md) 5節 | Apache-2.0 と Unicode-3.0 の本文は `NOTICE.md` に掲載済み（M6、2026-12-01）。M2〜M5 で追加したクレートは同ファイルの Rust クレートの表（2節）に掲載済み（2026-12-01）。単体試験がこの表を `Cargo.lock` と照合する。 |
| **M2 オーバーレイの Rust クレート**（`tiny-skia` 0.12.0、`cosmic-text` 0.19.0、`libloading` 0.9.1、`serde` 1.0.229、`serde_json` 1.0.154 とその依存） | `trimasel.exe` 内の CPU 2D キャンバス、文字の整形、`openvr_api` の実行時読み込み、設定 | BSD-3-Clause（`tiny-skia`、`tiny-skia-path`）、BSD-2-Clause（`arrayref`）、ISC（`libloading`）、Zlib（`slotmap`）、Apache-2.0（`unicode-linebreak`）、`self_cell` は Apache-2.0 を選択（GPL-2.0-only は選ばない）、その他は MIT または MIT OR Apache-2.0（2026-12-01 に crates.io の情報で確認） | 版、公開日、ライセンス: [m2-overlay.md](m2-overlay.md) 6節 | `NOTICE.md` 2節に表記とともに掲載済み（2026-12-01）。 |
| **Microsoft Visual C++ ランタイム** | x64 の実行ファイル5本に静的リンク | Microsoft のツールチェーンの条件 | [ビルド設定](m1-conversion-core.md)と[Microsoft /MT](https://learn.microsoft.com/en-us/cpp/build/reference/md-mt-ld-use-run-time-library) | Windows で MSVC ビルドを検証する。ZIP 作成時に VC ランタイム DLL とそのインポートを拒否する。 |
| **M5 ローカルプロトコルの Rust クレート**（`serde` 1.0.229、`serde_json` 1.0.154 と、その依存の `serde_core`、`serde_derive`、`itoa`、`memchr`、`zmij`、`syn` 3.0.10） | `trimasel.exe` 内の ASTAROT ローカルプロトコルの JSON 符号化 | MIT OR Apache-2.0。`memchr` は Unlicense OR MIT、`zmij` は MIT（2026-12-01 に crates.io の情報と同梱のライセンスファイルで確認） | 版、公開日、ライセンス: [m5-local-protocol.md](m5-local-protocol.md) 7節 | 表記とともに `NOTICE.md` 2節へ掲載済み（2026-12-01）。`serde_derive` と `syn` はビルド時だけ使う部品として載せている。 |
| **英単語リスト**（`crates/trimasel-modeless/data/english.txt`） | モード切替なしの日英判定補助 | TRIMASELの一部として**MIT**（M3、2026-12-01）。TRIMASELのために話題ごとに作成し、サードパーティの単語リストを複製・改変していない | [m3-modeless-romaji.md](m3-modeless-romaji.md) 8節 | 対応不要（サードパーティのデータを含まず、個別の表記が不要であることを`NOTICE.md`の7節に記載）。保守担当者の判断（[Issue #8](https://github.com/kein5/trimasel/issues/8)、2026-12-02）により、この自作の一覧を維持して話題ごとに語を足し、外部の単語リストは採用しない（[5.2節](#52-辞書とデータファイル)）。 |
| **actions/checkout 7.0.1, Cocogitto 7.0.0, cargo-deny 0.22.2, mise 2026.11.14, mise-action 5.4.0** | 開発と CI 用。ZIP には同梱しない。 | MIT (checkout, Cocogitto, mise, mise-action), Apache-2.0 (cargo-deny) | [checkout](https://github.com/actions/checkout/blob/v7.0.1/LICENSE), [Cocogitto](https://github.com/cocogitto/cocogitto/blob/7.0.0/LICENSE), [cargo-deny](https://github.com/EmbarkStudios/cargo-deny/blob/0.22.2/LICENSE-APACHE), [mise](https://github.com/jdx/mise/blob/v2026.11.14/LICENSE), [mise-action](https://github.com/jdx/mise-action/blob/v5.4.0/LICENSE) | 再配布時は MIT の表記を保持し、Apache のライセンス原文、該当する告知と変更の明示を含める。 |
| **Gitleaks 8.30.1, hk 2.14.0, actionlint 1.7.12, OSV-Scanner 2.7.1, ShellCheck 0.11.0** | 開発とCIで独立して実行し、ZIPには同梱しない。 | MIT (Gitleaks, hk, actionlint), Apache-2.0 (OSV-Scanner), GPL-3.0 (ShellCheck) | [Gitleaks](https://github.com/gitleaks/gitleaks/blob/v8.30.1/LICENSE), [hk](https://github.com/jdx/hk/blob/v2.14.0/LICENSE), [actionlint](https://github.com/rhysd/actionlint/blob/v1.7.12/LICENSE.txt), [OSV-Scanner](https://github.com/google/osv-scanner/blob/v2.7.1/LICENSE), [ShellCheck](https://github.com/koalaman/shellcheck/blob/v0.11.0/LICENSE) | 再配布時はMITの表記を保持し、Apacheの原文、該当する告知と変更の明示を含める。ShellCheckのバイナリにはGPLの原文と対応するソースを提供する。 |

### 6.1 V1ライセンス監査の結論と運用条件（2026-11-29）

検証項目V1（[Issue #2](https://github.com/kein5/trimasel/issues/2)）は2026-11-29に完了し、次の事実と運用条件を確定しました。

1. **Zenzのライセンスは`CC-BY-SA-4.0`で確定**:
   - モデル作者（`Miwa-Keita`）は2026-11-07のコミット`ef3e66e`で、`Miwa-Keita/zenz-v3.2-small-gguf`の`README.md`を`apache-2.0`から`cc-by-sa-4.0`へ更新しました。Mozkeyの`Apache-2.0`表記は2026-05-06時点の古いモデルカード（`c67e03e`）の値を写したものです。
   - `ggml-model-Q5_K_M.gguf`内部のGGUFメタデータは基盤モデルが`ku-nlp/gpt2-small-japanese-char`（`CC-BY-SA-4.0`）であることを示しており、`zenz-v3.1-small`やMozkeyのトークナイザーパッチとも一致します。CC BY-SA 4.0第3条(b)(1)により`Apache-2.0`はBY-SA互換ライセンスに含まれないため、CC BY-SA 4.0の土台モデルを追加学習したモデルを`Apache-2.0`では提供できません。
   - *未検証事項*: v3.xの学習データは非公開、v3.2の基盤モデルはGGUFメタデータからの推定、モデルの重みに著作権が及ぶかは法的に未確定（本設計ではライセンスが適用されるものとして扱います）。
2. **D2は適法でありD12の前提が成立、D9・D14の代替移行条件には非該当**:
   - [D2](#d2-zenzモデルの配布方式)の「明示同意と帰属表示を伴う利用者自身によるダウンロード」はCC BY-SA 4.0のもとで適法であり、TRIMASEL本体のMITライセンスへ影響しません。
   - 改変していないモデルを編集物として同梱すること自体もCC BY-SA 4.0上は可能ですが、約74 MBのインストーラー増大を避けMIT配布物とBY-SA素材を明確に分離するため、D2（非同梱）を維持します（D2で定めた同梱再検討条件である許容型ライセンス確認には該当しませんでした）。
3. **ダウンロード元の固定**:
   - ダウンロードURLはHugging Faceのリビジョン`ef3e66e3665fe6a19598e6578e9b88a994b647fd`に固定します:
     `https://huggingface.co/Miwa-Keita/zenz-v3.2-small-gguf/resolve/ef3e66e3665fe6a19598e6578e9b88a994b647fd/ggml-model-Q5_K_M.gguf`
   - ファイル同一性: `ggml-model-Q5_K_M.gguf`、`73,871,936`バイト、SHA-256 `29c223d4c23327b80fd13ebb5ab2555057a46317997d5da391584ffbef0db673`。
   - MozkeyのリポジトリやMSI（古い`Apache-2.0`表記を同梱）からは一切取得せず、TRIMASELのリポジトリにもモデルファイルをコミットしません。固定するモデルやリビジョンを変えるたびにライセンス確認をやり直します。
4. **継承（ShareAlike）の範囲**:
   - CC BY-SA 4.0の継承条件（第3条(b)）がかかるのはモデルファイルとその改変物（再量子化・変換・追加学習・マージした重みの配布、学習済みLoRA等のアダプター配布、バイナリへの重み埋め込み等）だけです。
   - 改変していないモデルファイルを`llama-server.exe`へ読み込ませループバックHTTPで通信するだけのTRIMASEL本体（MITコード）には及びません。モデルファイルへ追加の利用制限・暗号化・ロックをかけず（SHA-256照合は技術的保護手段に当たりません）、モデル作者による推奨を示唆しません。
5. **Mozkeyをフォークして同梱するときの条件**:
   - **BSD-3-Clause**: フォークのソースに`LICENSE`を残し、バイナリ付属文書（`NOTICE.md`とライセンス画面）にGoogleの著作権表示・3条件・免責文を記載し、Google名を推奨に使わないこと。フォーク追加分にはMozkey由来の帰属文（例: `Includes code from Mozkey (https://github.com/koyasi777/mozkey), distributed under the same BSD-3-Clause terms as Mozc.`）を添えます。
   - **辞書表記**: `dictionary_oss`の組み込みデータを含むすべてのバイナリに、IPAdic（NAIST）の著作権表示・条項とICOTの「NO WARRANTY」文面を添付します。沖縄辞書はパブリックドメイン（表記推奨）。
   - **除外対象**: `daily`辞書プロファイル（Mozkeyの`DICTIONARY_NOTICES.md`上、第三者権利が未確定）とQtのGUIツール（LGPL-3.0）は使用・同梱しません。OSS辞書のみでソースからビルドし、`mozc_server.exe`と`mozc_zenz_scorer.exe`がQtをリンクしていないことをV2で確認します。
   - **表記の流用禁止**: Mozkeyの`src/win32/installer/zenz_runtime/licenses/`は古いZenz表記と不完全な`llama.cpp`同梱物一覧を含むため流用しません。コミット済みのGGUFモデルとビルド済み`llama-server.exe`は同梱しません。これらはTRIMASELのフォークに残し（Issue #5の判断、2026-12-01）、`scripts/assemble-mozc-bundle.ps1`がフォークのソースツリー内にあるファイルをすべて拒否します。`llama-server.exe`はソースからビルドします（[m1-conversion-core.md](m1-conversion-core.md)）。
   - **14日ルール確認済み候補（2026-11-29時点）**: Mozkey `v1.1.0`（`7f8af6b`、2026-11-11、18日 — 適合。`main`は固定しない）、Zenz `ef3e66e`（2026-11-07、22日 — 適合）、`llama.cpp` `v0.7.0`（`620d222`、2026-10-15、45日 — 適合）、Bazel `9.0.2`（2026-04-09、234日 — 適合）。Visual Studio / MSVC、Windows SDK、Python、WiX等の版はV2で確認します。

### 6.2 Zenzモデルの帰属表示文面と表示場所

必要な帰属表示は次の**4か所**すべてに表示します。

1. **ダウンロード同意画面**: サイズとSHA-256とあわせて表示します（[D2](#d2-zenzモデルの配布方式)、[5.3節](#53-zenzモデルの扱い)）。
2. **ライセンス画面**: モデル導入中、TRIMASEL内の「このアプリについて」またはライセンス画面に表示します。
3. **モデルの隣の表記ファイル**: ダウンロードしたモデルの隣にテキストファイル（例: `models/zenz-v3.2-small-gguf.ATTRIBUTION.txt`）を配置し、フォルダーごと複製されても表記が残るようにします。
4. **`NOTICE.md`（M6）**: 配布物に含まれない任意ダウンロード部品の見出しの下に記載します。

日本語UI向けの帰属表示文面（英語文面は英語版の[Section 6.2](#62-zenz-attribution-text-and-placement)を参照）:

```text
Zenz v3.2 small（GGUF、Q5_K_M）— 任意でダウンロードするモデル（TRIMASELには含まれません）
作者: Miwa-Keita（Hugging Face）
入手元: https://huggingface.co/Miwa-Keita/zenz-v3.2-small-gguf
        リビジョン ef3e66e3665fe6a19598e6578e9b88a994b647fd、ファイル ggml-model-Q5_K_M.gguf
        73,871,936バイト、SHA-256 29c223d4c23327b80fd13ebb5ab2555057a46317997d5da391584ffbef0db673
ライセンス: クリエイティブ・コモンズ 表示-継承 4.0 国際（CC BY-SA 4.0）
            https://creativecommons.org/licenses/by-sa/4.0/legalcode.ja
基盤モデル: ku-nlp/gpt2-small-japanese-char（CC BY-SA 4.0）
            https://huggingface.co/ku-nlp/gpt2-small-japanese-char
改変: なし。公開されているファイルをそのままダウンロードし、SHA-256を照合するだけです。
このモデルは無保証で提供されます（ライセンス第5条）。
このモデルにはTRIMASELのMITライセンスは適用されません。
```

### 6.3 V1監査結果に対する保守担当者の判断（2026-11-29）

2026-11-29に[Issue #2](https://github.com/kein5/trimasel/issues/2)へ記録した判断は次の2点です。

1. **Mozkey 貢献分**（2026-12-18 更新）。v1.4.0 で BSD-3-Clause の許諾が明記されたため、Google と Mozkey 貢献者の著作権表示、条件、免責文をともに転載します。上流への問い合わせは不要です。
2. **Mozkey側の古いZenz表記（`Apache-2.0`）**: 上流へは報告しません。TRIMASEL自身で確認済みの表記を用意し、モデルはHugging Faceのリビジョン`ef3e66e`から直接取得します。

## 7. 検証計画（フェーズ0作業パッケージ）

TRIMASELのアプリ実装に着手する前に、次の4項目を順番に検証します。法的制約の確認を最初に置くことで、再配布できないモデルのためにビルド工数を費やす手戻りを防ぎます。すべての計測結果にはWindowsの版、CPU・メモリ構成、コミットSHA、ツール版を併記します。

**状況（2026-12-02）**: 4項目はすべてこの順で、アプリのコードを書く前に実施しました。V1は2026-11-29に完了しました（[Issue #2](https://github.com/kein5/trimasel/issues/2)、[6.1節](#61-v1ライセンス監査の結論と運用条件2026-11-29)）。V2、V3、V4は2026-11-29と2026-11-30に結果を報告しました（[Issue #3](https://github.com/kein5/trimasel/issues/3)、[Issue #4](https://github.com/kein5/trimasel/issues/4)、[Issue #5](https://github.com/kein5/trimasel/issues/5)）。2026-12-01に保守担当者がV4の項目を判断し、M0はGo、M1はリリースタグに固定したMozkeyで進めると決めました（Issue #5）。最初のアプリのコード（M1）は、同じ日のこの判断の後にコミットしました。結果はそれぞれのIssueに残し、以下の計画は当初の記述のまま残します。

### V1. ZenzモデルとMozkeyのライセンス精査（法的ゲート）

- **確認事項**: Mozkeyが採用するZenzモデル版と、Mozkey独自追加部・Mozc OSS辞書の正確な再配布条件、帰属表示、ShareAlike義務は何か。
- **手順**:
  1. Mozkeyが固定している対象Zenzモデル（例: `Miwa-Keita/zenz-v3.2-small-gguf`および`zenz-v3.1-small`）の公式Hugging Faceモデルカード、`LICENSE`ファイル、ベースモデルとデータセットの権利表記を直接読む。
  2. 候補コミット／タグにおける`koyasi777/mozkey`の`LICENSE`と全サードパーティ表記を確認する。
  3. インストーラーへの同梱と、同意付きオンデマンドダウンロードのそれぞれについて義務を満たせるかを確認する（`CC-BY-SA-4.0`が適用される場合は集合著作物としての扱いと帰属表示箇所を精査）。
  4. 採用候補のビルドツールと依存ライブラリの版が14日ルールを満たすか確認する。
- **成功条件**:
  - 一次出典URL、コミット／リビジョンID、必要な帰属表示文面をまとめたライセンス確認記録が完成していること。
  - 対象Zenzモデルについて「同梱可」「オンデマンド取得のみ可」「採用不可」の判定が下せること。
- **代替移行の判断基準**: 配布・取得条件を明確に満たすZenzモデル版がない場合は、Zenzを既定から外し、上流`google/mozc`へ切り替える（または利用者自身によるモデル配置のみに限定する）。

### V2. WindowsでのMozkey単体Bazelビルドとバンドル構成確認

- **確認事項**: `koyasi777/mozkey`の変換サーバーとZenzスコアラーを、OS IMEを入れずにWindows上でBazelから再現性よく単体ビルドできるか。最小バンドルに必要なファイルは何か。
- **手順**:
  1. 14日以上経過した固定版のBazel／BazeliskおよびMSVCツールチェーンを使い、Windows環境でMozkeyのビルド手順（`docs/build_mozc_in_windows.md`）を実行する。
  2. TSF／IME DLL、WiXインストーラー、GUI設定ツールを除き、ヘッドレス変換に必要なサーバーとスコアラーのターゲットのみをビルドする。
  3. 依存DLL（`dumpbin /dependents`）、必要な辞書・データファイル、展開後・圧縮後の合計サイズを一覧化する。
  4. `C:\Program Files (x86)\Mozc`以外の任意のポータブルフォルダーへ配置した状態で、`mozc_server.exe`が隔離プロファイル、専用名前付きパイプ、`mozc_zenz_scorer.exe`、`llama-server.exe`、`.gguf`モデルを正しく参照できるか確かめる。
  5. すでにGoogle日本語入力またはシステム版Mozcが入ったWindows PC上で同時起動し、名前付きパイプ、プロファイル、レジストリの衝突が起きないことを確かめる。
- **成功条件**:
  - 再現可能なWindowsビルド手順で`mozc_server.exe`、スコアラー／推論バイナリ、必要データファイルが生成できること。
  - 全必要ファイルのサイズとDLL依存の一覧が揃うこと。
  - ポータブル配置＋隔離プロファイル＋専用名前付きパイプで既存OS IMEと衝突せず動作する手段が確立すること。
- **代替移行の判断基準**: 未公開依存によるビルド失敗、システム領域やレジストリへの強固な固定により隔離が現実的でない、またはビルド維持が不安定な場合は、上流`google/mozc`へ切り替えて同様の単体ビルド検証を行う。

### V3. 最小MozcセッションプロトコルクライアントとZenz補正の動作確認

- **確認事項**: Windows名前付きパイプ越しに`commands.proto`を話す最小クライアントが、単体バンドルしたMozkeyから変換結果を取得でき、Zenz文脈補正が視覚的に効き、VR入力として現実的な遅延に収まるか。
- **手順**:
  1. 使い捨ての検証ハーネス（本番コード外）から、Windows Job Object内で隔離版`mozc_server.exe`を起動し、専用名前付きパイプへ接続する。
  2. `CREATE_SESSION`、`SEND_KEY`（`Input.context.preceding_text`に依存する同音異義語を含むローマ字文）、`SEND_COMMAND`（`SELECT_CANDIDATE`、`SUBMIT`）、`DELETE_SESSION`を一連で実行する。
  3. 文脈依存の日本語テスト文15〜20件について、Zenz有効時とZenz無効時（基本Mozc）の変換結果を比較する。
  4. 日英混在入力（例: `vrchatでworldにはいる`、`githubのprをみる`、`okわかった`）の変換結果を記録し、モード切替なし再順位付け層の設計材料とする。
  5. CPU推論のみで、コールドスタート時間、ウォーム時のP50／P95打鍵・変換遅延、最大メモリ使用量、CPU使用率を計測する。
  6. クライアント終了時にJob Object経由で`mozc_server.exe`、`mozc_zenz_scorer.exe`、`llama-server.exe`が1つも残留しないこと、および外部ネットワーク通信が発生しないことを確かめる。
- **成功条件**:
  - 隔離名前付きパイプ経由で有効な`Preedit`、`CandidateWindow`、`Result`を受信できること。
  - テスト文集合において、Zenz有効時に文脈依存の同音異義語選択がZenz無効時より明確に改善すること。
  - ウォーム時の変換遅延が対話的な水準に収まり（目安: 基本打鍵P95 100 ms以下、Zenz補正は非ブロッキングまたは150 ms以下）、終了後の残留プロセスと外部通信がいずれもゼロであること。
- **代替移行の判断基準**: TSF固有の仕組みなしでは標準`commands.proto`からZenz補正が動かない、またはCPU遅延・メモリ消費がVR動作を阻害する水準であれば、計測結果を記録したうえで上流`google/mozc`へ切り替える。

### V4. フォーク追従コストの評価（Mozkey対上流Mozc）

- **確認事項**: 動きの速いフォーク（`koyasi777/mozkey`）を追従し続ける保守コストは、上流`google/mozc`を直接使う場合と比べてどの程度か。
- **手順**:
  1. `koyasi777/mozkey`のコミット頻度、リリース間隔、上流`google/mozc`との差分規模、Issue対応状況・保守体制を調査する。
  2. TRIMASEL側で独自パッチ（名前付きパイプ分離やポータブルパス対応など）を持つ必要があるかを整理し、Mozkey更新時のリベース手間を見積もる。
  3. Mozkeyの安定タグを四半期〜半年単位で固定運用する場合と、上流`google/mozc`を直接採用する場合（Zenzによる文脈補正は失うがフォークリスクは低い）を比較する。
- **成功条件**:
  - ビルド安定性、独自パッチ維持コスト、`llama.cpp`を含むセキュリティ更新負担、変換品質の比較表がまとまっていること。
  - M1で採用する変換エンジン（Mozkey固定タグか上流Mozcか）の判断材料と推奨案を保守担当者へ提示できること。

## 8. リスクと未決の論点

| リスク・論点 | 影響 | 対策・次の手 |
|---|---|---|
| **既存IMEとのIPC・プロファイル衝突** | 同梱`mozc_server.exe`が利用者のデスクトップ版Mozc／Mozkey／Google日本語入力と接続・競合するおそれがあります。 | V2・V3でプロファイルと名前付きパイプの完全分離を検証し、`%LOCALAPPDATA%\Mozc`や既定パイプ名を共有しません。 |
| **Zenzモデルのライセンス（`CC-BY-SA-4.0`）と表記変更** | 未固定の取得元や古い第三者表記を使うと帰属・ライセンス表示の違反につながります。 | **V1完了（2026-11-29）**: Hugging Faceリビジョン`ef3e66e`で`CC-BY-SA-4.0`と確定し、[D2](#d2-zenzモデルの配布方式)の同意付きダウンロードが適法かつMIT本体へ及ばないことを確認済み（[6.1〜6.3節](#61-v1ライセンス監査の結論と運用条件2026-11-29)）。リビジョンとSHA-256を固定し、モデル更新ごとに再確認します。 |
| **Zenz推論によるVRフレーム時間への影響** | GPU競合やCPUスパイクでSteamVRの描画がカクつくおそれがあります。 | ZenzはCPU推論かつスレッド数制限で動かし、V3で負荷を計測したうえM2でVRシーン同時実行を検証します。 |
| **短い多義語での日英自動判定の誤り** | `in`、`no`、`to`、`me`、`go`、`ai`などが意図と逆の言語へ倒れることがあります。 | 非破壊な候補昇格（両候補を1操作で選べる配置）、ローカル学習付きの`英/あ`キー、V3実測結果に基づく調整で対処します。 |
| **Mozkeyフォークの仕様変更や停滞** | 単体ビルドの破損や、`llama.cpp`・上流Mozc追従の停止リスクがあります。 | `ConversionEngine`境界で分離し、安定タグ固定と上流`google/mozc`代替経路を維持します。 |
| **汎用モードのアプリ非互換** | DirectInputゲーム、管理者権限アプリ（UIPI）、連続入力を落とす入力欄で文字が入りません。 | 限界を文書で明示し、M4で主要VRアプリの動作確認表を作成します。[D7](#d7-汎用モードでのクリップボード貼り付け代替)でv1は`SendInput`のみと決定済みであり、主要対象が通らない場合のみ代替を再検討します。 |
| **SteamVRダッシュボード・スタンバイ・OpenVRの位置づけ** | ダッシュボード中はボタン無効、スタンバイ中はレーザー交点なし。またOpenVRはOpenXRに対する従来APIです（SteamVRオーバーレイは現行OpenVR依存）。 | ダッシュボード・スタンバイ状態を安全に処理します。OpenVR呼び出しを内部アダプターへ隔離し、将来のOpenXRオーバーレイ拡張も評価できる形にします。 |
| **VRでの日本語グリフ視認性** | 細い漢字や低解像度キャンバスではレンズ越しに文字が潰れたりちらついたりします。 | 高コントラスト配色、太めのゴシック体、十分な候補セルサイズを採り、M2で実機ヘッドセットの可読性を確認します。 |

## 9. マイルストーン案

| マイルストーン | 目標 | 主な成果物と確認内容 |
|---|---|---|
| **M0: フェーズ0検証** | アプリ実装前に法務・ビルド・プロトコル・保守コストの不確実性を解消する。 | 設計判断D1〜D9決定済み（2026-11-28）。V1〜V4検証記録、確定したライセンス台帳、Mozkey対上流Mozcの採否判断（[D9](#d9-mozkeyと上流mozcの着手順序)）。 |
| **M1: ヘッドレス変換コア** | VR依存なしで`ConversionEngine`境界と`MozcIpcBackend`を動かす。 | Job Objectによる子プロセス監視、`commands.proto`名前付きパイプクライアント、文脈変換と代替切替の自動テスト、外部通信ゼロ・残留プロセスゼロ確認。 |
| **M2: 最小VRキーボードオーバーレイ** | SteamVR上にQWERTY・プレビュー・候補バーを描画しレーザー入力を通す。 | OpenVR動的ローダー、2Dオーバーレイ描画、両手レーザー交点・押下ロック・触覚振動、配置モードとグリップ移動。SERGULATH仮想HMD／コントローラーでの無人試験と実機視認性確認。 |
| **M3: モード切替なしローマ字入力** | 連続した日英混在入力と1操作での切替学習を実装する。 | 日英判定・再順位付け層、`英/あ`切替とローカル保存、パスワード／プライベートモード、日英混在評価セットでの検証。 |
| **M4: 汎用モード出力** | 任意のフォーカス中Windows／VRアプリへ文字を送れるようにする。 | `EM_REPLACESEL` / `SendInput`（`KEYEVENTF_UNICODE`、サロゲートペア、制御キー）、フォーカス非奪取確認、実アプリ互換表（VRChat、ブラウザー、Discord、メモ帳など）。 |
| **M5: ASTAROTプロトコル連携** | 入力欄文脈付きでASTAROTの薄い受信側と連携する。 | 版管理ローカルIPCサーバー（`hello`〜`commit_ack`）、独立テストクライアント、ASTAROTのVR入力欄および`preceding_text`によるZenz文脈補正の結合確認。 |
| **M6: パッケージングと初回ベータ** | ライセンス遵守を満たしたWindows配布物を用意する。 | 完成版`NOTICE.md`、モデル同意・取得フロー（[D2](#d2-zenzモデルの配布方式)）、学習データを保持する更新・アンインストール確認、ポータブルZIPに同梱する[日英の利用者ガイド](user-guide.md#日本語)。 |

## 10. 設計判断の記録（D1〜D16）

D1〜D9は2026-11-28に保守担当者の判断により選択肢1（推奨案）を採用して決定しました。D10〜D11は[Harukoto-Project/vime](https://github.com/Harukoto-Project/vime)の一次ソース比較評価を受けて2026-11-29に決定しました。D12〜D16は類似OSS調査で抽出した5つの未決論点について、2026-11-29に決定しました。

**横断条件（2026-11-28）**: 実装はWindowsとSteamVRを前提に進めますが、**将来のLinux実装の余地を残す**ことを条件とします。プロセス管理、IPC通信路、汎用モードの文字注入、フォント読み込み、オーバーレイホストなどのOS依存部分はプラットフォーム境界の内側へ閉じ込め、変換制御・プロトコル・UIの中核はOS非依存に保ちます（[4.7節](#47-プラットフォーム境界とlinux実装の余地)）。

### D1. `trimasel.exe`の実装言語

- **状態**: **決定済み（2026-11-28）: 選択肢1（Rust）を採用。**
- **選択肢**:
  1. **Rust（採用）**: 単一ネイティブバイナリでランタイム導入が不要。メモリ安全性とプロセス管理に優れ、ASTAROTの`vr-overlay`／`openvr-client`やSERGULATHのドライバーと技術基盤が揃います。Mozc IPCは`prost`（Protobuf）＋`windows`クレートの名前付きパイプで完結し、MozcへのC++リンク依存を持ちません。
  2. **C++**: Mozcが生成するC++用Protobufヘッダーをそのまま使えますが、ビルド構成が重くなり、ASTAROT／SERGULATHのRust基盤と分かれます。
  3. **C# / .NET**: UI試作は速い反面、.NETランタイムの配布負担とVR描画ループ内でのGC停止リスクが増えます。
- **推奨案**: 選択肢1（Rust）。

### D2. Zenzモデルの配布方式

- **状態**: **決定済み（2026-11-28）: 選択肢1（初回に同意を取ってオンデマンドダウンロード）を採用。**
- **選択肢**:
  1. **明示的な同意を伴うオンデマンドダウンロード（採用）**: 初回起動直後からMozc基本変換はオフラインで動作し、Zenzモデルはサイズ・SHA-256・ライセンスを表示して同意を得た後に取得します（ASTAROTのモデル取得規約と一致）。インストーラーを小さく保ち、`CC-BY-SA-4.0`になり得るモデルファイルをMITアプリ配布物から明確に分離できます。
  2. **インストーラーへの同梱**: 初回からオフラインでZenz補正が効きますが、インストーラー容量が約50〜100 MB以上増え、モデルライセンスの同梱義務をすべて満たす必要があります。
  3. **両対応**: 既定は軽量なオンデマンド版とし、別途オフライン同梱版も用意します。
- **推奨案**: 選択肢1（同意付きオンデマンドダウンロード）を既定とします。V1で許容型ライセンス（Apache-2.0等）と許容できる容量が確認できた場合のみ選択肢2を再評価します。

### D3. ASTAROTローカルプロトコルの通信路

- **状態**: **決定済み（2026-11-28）: 選択肢1（WindowsではWindows名前付きパイプ）を採用。UTF-8 JSONフレーミングを通信路から独立させ、LinuxではUnixドメインソケットへ差し替えられる構造を保ちます（[4.7節](#47-プラットフォーム境界とlinux実装の余地)）。**
- **選択肢**:
  1. **Windows名前付きパイプ（`\\.\pipe\trimasel-ipc-v1-<user-sid>`）（Windows向けとして採用）**（現在ユーザー限定DACL付き）: ポート競合がなく、OSレベルで同一ユーザー隔離でき、Windowsファイアウォール警告も出ません。プロトコル自体はWindows専用にしません。
  2. **localhost WebSocket（`ws://127.0.0.1:<空きポート>`）**（ポート検出ファイル＋セッション認証トークン付き）: Web／Node系クライアントから扱いやすい一方、ポート検出とトークンファイル管理が増えます。
- **推奨案**: 選択肢1（Windows名前付きパイプ）。UTF-8 JSONフレーミングを通信路から独立させ、将来UnixドメインソケットやWebSocketを追加してもメッセージ仕様を変えずに済むようにします。

### D4. オーバーレイの2D描画方式

- **状態**: **決定済み（2026-11-28）: 選択肢1（RustのCPU 2Dキャンバス）を採用。オーバーレイ層の中核はWindows専用APIに結び付けません（[4.7節](#47-プラットフォーム境界とlinux実装の余地)）。**
- **選択肢**:
  1. **RustのCPU 2Dキャンバス描画（採用）**（例: `tiny-skia`＋`cosmic-text`または`ab_glyph`）を`SetOverlayRaw`またはプラットフォーム側テクスチャアダプター経由で転送: 決定的で簡潔、CIでのヘッドレス画像比較テストが容易、ASTAROTの字幕オーバーレイで実績があり、LinuxのSteamVRでも中核をそのまま流用できます。
  2. **Windows Direct2D＋DirectWrite**でD3D11テクスチャ（`SetOverlayTexture`）へ直接描画: Windows標準の日本語シェーピングとフォントフォールバックを使えて追加依存が少ない一方、Windows専有が強まりヘッドレス試験が難しくなります。
  3. **クロスプラットフォームGPU UI（`wgpu`）**: 柔軟性は高いものの依存が重く、SteamVR上のGPUドライバー相性リスクが増えます。
- **推奨案**: 選択肢1（CPU 2Dキャンバス描画＋プラットフォーム側テクスチャ／`SetOverlayRaw`）。SteamVRとのGPU競合を避けつつ自動ビジュアル試験を安定させられます。
- [Windowsでの連続更新試験](m2-overlay.md#71-windowsで画像を連続更新する試験2026-12-30)では、CPUで描いた画像をそのまま送る方法とDirect3D 11のテクスチャを再利用する方法を比べました。描画方式は変えていません。

### D5. QWERTY最上段の数字列常設か`123`レイヤーか

- **状態**: **決定済み（2026-11-28）: 選択肢1（最上段に数字列を常設）を採用。**
- **選択肢**:
  1. **最上段に数字列（`1`〜`0`）を常設（採用）**: ルームコード、数字、パスワード入力時にレイヤー切替が不要になる一方、オーバーレイの高さが約15%増えます。
  2. **英字3段＋`123`レイヤー**: 英字キーを大きく保ち縦方向の移動量を減らせますが、数字のたびにレイヤー切替が必要です。
- **推奨案**: 選択肢1（最上段に数字列を常設）。VRチャットやインスタンスコード入力で数字の出現頻度が高いためです。

### D6. 閉じる操作時の未確定下書きの扱い

- **状態**: **決定済み（2026-11-28）: 選択肢1（閉じても下書きとしてローカル保持）を採用。**
- **選択肢**:
  1. **ローカルに下書きを保持（採用）**: キーボードを閉じても未確定文字をメモリ上に保ち、同じ入力欄や汎用セッションで開き直したときに続きから入力できます（明示的な`クリア／キャンセル`で破棄）。
  2. **閉じるときに自動確定**: 閉じる操作と同時に未確定文字を確定・送信します。
  3. **閉じるときに破棄**: 未確定文字を消去します（空でない場合は確認を表示）。
- **推奨案**: 選択肢1（ローカルに下書き保持）。誤って閉じた際の入力消失や意図しない送信を防ぎます。

### D7. 汎用モードでのクリップボード貼り付け代替

- **状態** — クリップボードは使いません（2026-11-28）。判断セット621で編集欄への直接送出を加えました（2026-12-28）。
- **選択肢**:
  1. **編集欄への直接送出と`SendInput`（採用）**: クリップボードを汚さず、非対応アプリは仕様として明記します。文字注入はプラットフォーム側の`TextEmitter`境界へ閉じ込めます。
  2. **任意設定でクリップボード貼り付け代替（`Ctrl+V`）を用意**: `KEYEVENTF_UNICODE`を受け付けないアプリを救える反面、クリップボード履歴の汚染やパスワード管理ツールとの干渉リスクがあります。
- **推奨案**: 選択肢1。M4の実アプリ検証で主要対象（VRChatなど）が`KEYEVENTF_UNICODE`を拒否する場合に限り選択肢2を検討します。

### D8. オーバーレイ用日本語フォントの供給方式

- **状態**: **決定済み（2026-11-28）: 選択肢1（Windowsシステムフォントを実行時に利用）を採用。フォント読み込み層を`FontProvider`として抽象化し、Linuxのフォント構成へ差し替えられる余地を残します（[4.7節](#47-プラットフォーム境界とlinux実装の余地)）。**
- **選択肢**:
  1. **Windowsシステムフォントを実行時に読み込み（Windows向けとして採用）**（游ゴシックUI、メイリオ、Segoe UIなどのフォールバック順）: 同梱サイズ増加ゼロ、フォントライセンス管理不要。`FontProvider`抽象層越しに読み込むことで、LinuxではFontconfig等へ差し替えられます。
  2. **OFL-1.1の日本語フォントを同梱**（BIZ UDPゴシック、Noto Sans JPなど）: 環境差のない同一グリフ配置とCI画像比較の安定性を得られる一方、配布サイズが約5〜15 MB増えます。
- **推奨案**: 選択肢1（Windowsシステムフォントの実行時利用）をv1の既定とし、マシン間でのピクセル一致試験が必要になった段階で選択肢2を検討します。

### D9. Mozkeyと上流Mozcの着手順序

- **状態**: **決定済み（2026-11-28）: 選択肢1（先にMozkeyで検証V1〜V4を実施し、実測で判断）を採用。**
- **選択肢**:
  1. **先にMozkeyでV1〜V4を実施し、実測結果で決める（採用）**: V1〜V4をすべて通過すればMozkeyでM1へ進み、いずれかで不合格となれば上流`google/mozc`へ切り替えます。
  2. **無条件で上流`google/mozc`からM1を開始し**、Mozkey／Zenz対応は後続マイルストーンへ回します。
- **推奨案**: 選択肢1（V1〜V4を先行し根拠に基づき判断）。`ConversionEngine`境界により、どちらへ倒れても実装のやり直しを最小限に抑えられます。

### D10. 実装の土台方針（ゼロからのクリーンルーム実装かViMEの利用・フォークか）

- **状態**: **決定済み（2026-11-29）: 選択肢1（本設計書どおりゼロからクリーンルーム実装する）を採用。**
- **選択肢**:
  1. **本設計書どおりゼロからクリーンルーム実装する（採用）**: [Harukoto-Project/vime](https://github.com/Harukoto-Project/vime)はそのまま使わず、フォークして土台にもしません。D1〜D9、RustのCPU 2Dキャンバス（[D4](#d4-オーバーレイの2d描画方式)）、Linux実装の余地（[4.7節](#47-プラットフォーム境界とlinux実装の余地)）、OS IME非依存のMozc＋Zenz変換、モード切替なしUX、テレメトリ皆無、MIT単独ライセンスを一貫して維持します。
  2. **ViMEをそのまま使う、またはフォークして土台にする**: 既存のRust製SteamVRオーバーレイ（`eframe`／`egui_glow`）、アクションバインド、JISキーボードUIを得られますが、D4（デスクトップ窓と結合したOpenGL FBO）、4.7節（47ファイル中20ファイルでのWin32直接依存）、OS IME非依存前提（`IFELanguage` COM）、テレメトリ禁止と衝突し、変換層の置換とApache-2.0ライセンス実務が発生します。

### D11. ViMEからのコード流用か設計パターンのクリーンルーム採用か

- **状態**: **決定済み（2026-11-29）: 選択肢1（ViMEのコードは一切取り込まず、設計パターンのみをクリーンルーム採用する）を採用。**
- **選択肢**:
  1. **ViMEのコードは一切取り込まず、設計パターンのみをクリーンルーム採用する（採用）**: Apache-2.0由来のコードを一切持ち込まず、TRIMASELを純粋なMIT単独ライセンスに保ちます。比較評価で確認した有用な設計パターン（移動スティックを未バインドに残す2段SteamVRアクションセット、One Euro Filterとポインター専用オーバーレイ分離、子推論プロセスへの`BELOW_NORMAL_PRIORITY_CLASS`付与および`LLAMA_*`環境変数除去、原子的設定保存、Windowsユーザーフォントフォルダー探索など）のみを、必要に応じてクリーンルームで実装します。
  2. **独立性の高いViMEの一部モジュール（`src/steamvr/`等）のみApache-2.0帰属付きで部分流用する**: OpenVR立ち上げコードを短縮できますが、MIT＋Apache-2.0の混在ライセンス管理、改変全ファイルへの変更注記（Apache-2.0第4条(b)）、Apache-2.0全文同梱、`NOTICE.md`の継続管理が必要になります。

### D12. Zenzモデルのライセンス表記不一致（`Apache-2.0`対`CC-BY-SA-4.0`）

- **状態**: **決定済み（2026-11-29）: 選択肢(a)を採用 — V1で適法な扱い方（同意付きダウンロード＋帰属表示）を確認することを前提に、Zenzを候補として維持する。2026-11-29のV1完了により、リビジョン`ef3e66e`で`CC-BY-SA-4.0`と確定し、D2の適法性とD12の前提成立を確認（D9・D14への代替移行条件には非該当、[6.1〜6.3節](#61-v1ライセンス監査の結論と運用条件2026-11-29)）。**
- **選択肢**:
  - **(a) V1で適法な扱い方を確認することを前提にZenzを候補として維持する（採用）**: 検証項目V1で上流の一次ファイルからすべての義務を満たせること（TRIMASELのMIT配布に影響しないこと）を確認したうえで、同意付きオンデマンドダウンロード（[D2](#d2-zenzモデルの配布方式)）と明確な帰属・ライセンス表示によりZenz（`Miwa-Keita/zenz-v3.2-small-gguf`等）を候補として残します。
  - **(b) 非許容型ライセンスのモデルを無条件で既定カタログから外す**: 一次ソースでMIT／Apache-2.0等の許容型ライセンスが確認できないモデルは配布カタログに載せず、上流`google/mozc`のみ（または利用者自身によるモデル配置のみ）とします。

### D13. 汎用モードの前面アプリガードとVRChat OSCの範囲

- **状態**: **決定済み（2026-11-29）: 選択肢(a)を採用 — 現行の汎用モード設計を維持し、VRChat OSCは引き続きASTAROT側の担当とする。**
- **選択肢**:
  - **(a) 現行設計を維持し、OSCはASTAROT側の担当とする（採用）**: 汎用モードは現在フォーカス中のWindows前面ウィンドウへ確定文を送る設計を維持し、SteamVRシーンアプリのPID限定ガードやTRIMASEL側からの直接VRChat OSC送信は入れません。VRChat ChatboxへのOSC送信は引き続きASTAROTの責務とします。
  - **(b) SteamVRシーンアプリのPID前面ガードを既定有効とし、直接VRChat OSC送信も検討する**: 誤送信防止のためSteamVRシーンアプリPIDへ既定制限（オプトアウト可）をかけ、単独利用者向けにTRIMASELからの直接OSC送信を追加検討します。

### D14. Mozkeyが利用できない場合の代替変換構成

- **状態**: **決定済み（2026-11-29）: 選択肢(a)を採用 — 上流`mozc_server.exe`を同じ名前付きパイプ境界の別プロセスとして動作させる。**
- **選択肢**:
  - **(a) 同じ`commands.proto`名前付きパイプ境界で別プロセス`mozc_server.exe`を動かす（採用）**: V1〜V4の結果としてMozkeyを採用できない場合でも、上流`google/mozc`の`mozc_server.exe`を隔離子プロセスとして起動し、`ConversionEngine`配下の同一`commands.proto`名前付きパイプ境界で接続します。将来Mozkeyと上流Mozcを切り替えやすい構成を保ちます。
  - **(b) 上流MozcをインプロセスC FFIで組み込む**: 上流MozcとOSS辞書をC FFIで同一プロセスへ組み込み、子プロセス監視と名前付きパイプ衝突を解消する一方、独自のC++ FFIビルドと同一プロセス内クラッシュ結合のコストを負います。

### D15. CPU 2Dキャンバスの実装構成

- **状態**: **決定済み（2026-11-29）: 選択肢(a)を採用 — `tiny-skia`と`cosmic-text`の上に薄い独自層を実装する。**
- **選択肢**:
  - **(a) `tiny-skia`＋`cosmic-text`の上に薄い独自層を実装する（採用）**: [D4](#d4-オーバーレイの2d描画方式)のCPU 2Dキャンバスについて、キーボード配置・当たり判定・ホバーロック・RGBA描画を`tiny-skia`と`cosmic-text`上の薄い独自Rust層として実装し、依存の小ささ・決定的な描画・VR操作の完全制御を維持します。
  - **(b) 軽量なCPUソフトウェア描画対応UIツールキット（Slint等）を採用する**: ウィジェット配置と描画をUIフレームワークへ委譲する一方、フレームワーク結合やライセンス・日本語シェーピング確認の負担が増えます。

### D16. OpenVRとOpenXRの境界（`VrBackend`）

- **状態**: **決定済み（2026-11-29）: 選択肢(b)を採用 — M2の段階からOpenVRとOpenXRの双方を見据えた`VrBackend`境界を設計する。**
- **選択肢**:
  - **(a) v1はOpenVR専用ローダーにとどめ、OpenXR境界の設計を後送りする**: v1では最小の`libloading` OpenVR C ABIローダーのみを隔離し、OpenXR向け抽象設計はLinux実装開始時まで先送りします。
  - **(b) M2からOpenVRとOpenXRの双方を見据えた`VrBackend`境界を設計する（採用）**: M2の段階で内部の`VrBackend`トレイト境界を定義し、Windows v1のOpenVR（`openvr_api.dll`動的読み込み）と、将来Linux向けなどのOpenXRオーバーレイランタイム（`XR_EXTX_overlay`／Monado／WiVRn。[4.7節](#47-プラットフォーム境界とlinux実装の余地)）の双方が同じオーバーレイ・姿勢・レーザー交点・入力・触覚の契約へ収まる構造にします。

## 参考文献・出典

- [kein5/astarot#689](https://github.com/kein5/astarot/issues/689): ASTAROT関連プロジェクトの悪魔名一覧。
- [koyasi777/mozkey](https://github.com/koyasi777/mozkey): ローカルZenz文脈補正を統合したMozcフォーク（`docs/build_mozc_in_windows.md`、`docs/security/offline_guarantee.md`）。
- [google/mozc](https://github.com/google/mozc): 上流オープンソース日本語IME（`src/protocol/commands.proto`、`src/protocol/config.proto`、`src/data/dictionary_oss/`）。
- [Miwa-Keita (Hugging Face)](https://huggingface.co/Miwa-Keita): かな漢字変換用Zenzモデル群（`zenz-v2.5-small`、`zenz-v3.1-small`、`zenz-v3.2-small-gguf`）。
- [ggml-org/llama.cpp](https://github.com/ggml-org/llama.cpp): ローカルLLM推論バックエンド（MITライセンス）。
- [ValveSoftware/openvr](https://github.com/ValveSoftware/openvr): OpenVR SDK（BSD-3-Clauseライセンス）。
- [yksr-melt/Meltype](https://github.com/yksr-melt/Meltype): モード切替なしUXの着想元として参照（GPL-3.0。コード・形式は不採用）。
- [Harukoto-Project/vime](https://github.com/Harukoto-Project/vime): 2026-11-29に比較評価したApache-2.0のSteamVRキーボード（[D10](#d10-実装の土台方針ゼロからのクリーンルーム実装かvimeの利用フォークか)、[D11](#d11-vimeからのコード流用か設計パターンのクリーンルーム採用か)）。コードは一切不採用とし、設計パターンのみクリーンルーム参照。
- Microsoft Learn: [`SendInput` 関数](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendinput) および [`KEYBDINPUT` 構造体](https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-keybdinput)。
