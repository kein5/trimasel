# M4 Generic mode delivery with `EM_REPLACESEL` and `SendInput`

Status: first M4 work package (Issue #9), 2026-12-01. Authoritative language: English; the Japanese edition follows ([日本語](#日本語)).

## 1. What this package contains

| Path | Role |
|---|---|
| `crates/trimasel-platform/src/text.rs` | OS-independent `TextEmitter` boundary (design Section 4.7) with `ControlKey` and `EmitError`. |
| `crates/trimasel-platform/src/key_events.rs` | Builds Win32 `KEYBDINPUT` records as plain data and handles a short `SendInput` count. It has no Win32 types, so it compiles and its tests run on every host. |
| `crates/trimasel-platform/src/windows/send_input.rs` | `Win32SendInputEmitter`, the Windows v1 adapter and the only code that calls `SendInput`. |
| `crates/trimasel-platform/tests/send_input_live.rs` | Opt-in live test on Windows: types into a Win32 edit window owned by the test and reads the text back. |

This package does not contain:

- The connection from the keyboard to the `TextEmitter`. It was added on 2026-12-09 outside this package: `EmitterSink` in `crates/trimasel-overlay` is the `OutputSink` that types into a `TextEmitter`, and `trimasel.exe` gives it a `Win32SendInputEmitter` (design Section 4.1).
- The overlay notice for failed delivery. It was added on 2026-12-09 as well (Section 3).
- The "Typing to focused window" badge (design Section 3.7). The top bar shows the mode badge (`汎用`) only.
- The non-focus-stealing check with the SteamVR overlay and the real-app compatibility matrix (Section 6). They need a Windows PC with SteamVR.

## 2. How text reaches the focused window

`TextEmitter::emit_text(text)`:

1. Refuses the text if it contains a control character (`char::is_control`: U+0000–U+001F, U+007F–U+009F). Nothing is sent.
2. For a focused Unicode Edit, RichEdit20W, RichEdit50W, RichEditD2D or RichEditD2DPT control, recheck focus and refuse read-only edits. Send one NUL-terminated UTF-16 string with `EM_REPLACESEL` and enable undo. This replaces the selection or inserts at the caret. A failed call leaves the text pending. After a timeout (2 seconds), check the field before retrying because the edit may still arrive. TRIMASEL never automatically repeats it with `SendInput`. A completed message alone cannot confirm the resulting text.
3. For other controls, encode the text as UTF-16. For every code unit it builds a key-down (`wVk = 0`, `wScan = code unit`, `KEYEVENTF_UNICODE`) followed by a key-up (the same plus `KEYEVENTF_KEYUP`). A character outside the Basic Multilingual Plane, such as 😀 (U+1F600), becomes high surrogate down, high surrogate up, low surrogate down, low surrogate up. The text is not normalized: combining marks and emoji sequences go out code unit by code unit.
4. On the keyboard path, send all records in one `SendInput` call. `time` and `dwExtraInfo` are 0.

`TextEmitter::emit_control(key)` sends a key-down and a key-up of a standard virtual key in one `SendInput` call:

| `ControlKey` | Virtual key | Scan code | `KEYEVENTF_EXTENDEDKEY` |
|---|---|---|---|
| `Backspace` | `VK_BACK` (0x08) | 0x0E | no |
| `Enter` | `VK_RETURN` (0x0D) | 0x1C | no |
| `Tab` | `VK_TAB` (0x09) | 0x0F | no |
| `Left` | `VK_LEFT` (0x25) | 0x4B | yes |
| `Right` | `VK_RIGHT` (0x27) | 0x4D | yes |
| `Home` | `VK_HOME` (0x24) | 0x47 | yes |
| `End` | `VK_END` (0x23) | 0x4F | yes |
| `Delete` | `VK_DELETE` (0x2E) | 0x53 | yes |

- The scan code and the extended-key flag let applications that read scan codes tell the navigation keys from the numeric-keypad keys that share the same scan codes. Microsoft Learn ("About Keyboard Input", extended-key flag) lists the arrow, Home, End, and Delete keys of the navigation cluster as extended keys.
- On the keyboard path, one `SendInput` call per `emit_*` call keeps one commit together: Microsoft Learn states that `SendInput` inserts the events serially and does not mix in other keyboard or mouse input.
- Control characters are refused because a line break inside text would reach the application as a Unicode character, not as an Enter key press, so an application that acts on the Enter key (for example to send a chat message) would not react. The keyboard sends `ControlKey::Enter` or `ControlKey::Tab` instead.

## 3. When delivery fails

- If events remain unsent after any key-up retry, `emit_*` returns `EmitError::Blocked { inserted, total, delivered_bytes, os_code }`. `inserted == 0` (`EmitError::nothing_delivered`) means the emitter recorded no accepted input. If `EM_REPLACESEL` timed out, check the field before retrying because the edit may still arrive.
- `delivered_bytes` is the length of the start of the text whose events were all inserted (0 for a control key), so the keyboard can keep the rest instead of losing it.
- If insertion stops after a key-down, the emitter retries just its key-up once. An accepted release counts toward `inserted`. If it completes the input, delivery succeeds. Otherwise only complete characters count toward `delivered_bytes`, including both UTF-16 units of a supplementary character.
- For a short `SendInput` count, `os_code` comes from `GetLastError`. A failed `SendMessageTimeoutW` can also supply this code, including when checking the selection before sending a key. Microsoft Learn states that `SendInput` fails when UIPI blocks it, but that neither the return value nor `GetLastError` identifies UIPI as the cause. Section 6 compares desktop delivery at two integrity levels.
- The overlay shows a notice for a `Blocked` result since 2026-12-09 (design Section 3.9). `EmitterSink` keeps the text after `delivered_bytes`, and the notice offers to send it again or to drop it. A blocked control key is not kept: the notice says the key was not sent, and the user presses it again. Not verified on Windows: the notice has run only against a scripted `TextEmitter`, because a Windows PC with SteamVR was not available.
- If one hand resends part of the text while the other holds a notice button, the keyboard cancels the held action. Review the remaining text and press again.

## 4. What the emitter never does

- **No clipboard (D7)**: the emitter calls no clipboard API. The `send_input_live` test compares sequence numbers before opening its window and after closing it. A zero reading at either point fails the test. If the first reading is zero, the test never opens its window, takes focus or sends input. The test reads no clipboard content.
- **No target restriction and no OSC (D13)**: input goes to whichever window has keyboard focus, without a SteamVR scene-process check, and TRIMASEL has no VRChat OSC output.
- **No focus change**: the emitter creates no window and never sets focus. The live test checks that the foreground window is the same before and after typing. Whether the SteamVR overlay itself keeps focus away from TRIMASEL (`WS_EX_NOACTIVATE`, Section 4.6) is checked with the M2 overlay.

## 5. Build and test

On any host:

```sh
cargo test -p trimasel-platform
```

These tests cover UTF-16 encoding (ASCII, kana, kanji, full-width characters), surrogate pairs (😀, 𠮷, a flag), combining sequences, key-down/key-up pairing, the virtual-key table, refused control characters, and short counts from a fake `SendInput` (zero, partial, partial inside a surrogate pair, a key left pressed, a failed release).

On Windows, `cargo test --workspace` also runs unit tests that compare the flag and virtual-key values with `windows-sys`, compare the scan codes with `MapVirtualKeyW` for your keyboard layout, and check the `INPUT` records. On Linux, `cargo clippy --workspace --all-targets --target x86_64-pc-windows-msvc -- -D warnings` type-checks the Windows code and tests without linking or running them.

The live test injects real keyboard input. Cargo reports it as ignored by default. It requires both the flag and the environment variable below. Run it in a desktop session and leave the keyboard and mouse alone for a few seconds:

```bat
set TRIMASEL_TEST_SENDINPUT=1
cargo test -p trimasel-platform --test send_input_live -- --ignored --nocapture
cargo test -p trimasel-platform --test fallback_live -- --ignored --nocapture
cargo test -p trimasel-platform --test edit_order -- --ignored --nocapture
cargo test -p trimasel-platform --test edit_limit -- --ignored --nocapture
cargo test -p trimasel-overlay --test edit_limit_live -- --ignored --nocapture
cargo test -p trimasel-overlay --test phrases_live -- --ignored --nocapture
cargo test -p trimasel-platform --test recovery_edit -- --ignored --nocapture
cargo test -p trimasel-overlay --test tab_retry_live -- --ignored --nocapture
```

`send_input_live` creates a multi-line edit window without a Windows IME context, types ASCII, kana, kanji, 😀, and 𠮷, presses every `ControlKey`, and checks the text and caret position after each step. The selection must be empty at the expected UTF-16 offset, even when an arrow key leaves the text unchanged. The test checks that the edit window is in the foreground and has keyboard focus before each action and while waiting for its result. If it detects a loss of either, it stops before the next action. Before each action it also stops if Windows returns an IME context for the edit window. Leave the keyboard and mouse alone because focus can change between a check and delivery.

`fallback_live` focuses a STATIC child instead of an edit control. It sends `a😀𠮷日本語` repeated 64 times in one call and compares all 512 UTF-16 units received through `WM_CHAR` in order. The parent EDIT must remain empty with its caret at zero. This checks Windows message delivery only. Run `send_input_live` for the clipboard check (D7) and test each target app separately.

The same test then types `ab` in the parent EDIT and presses Left. Once the caret reaches offset 1, the test moves focus to a STATIC child before sending `X😀`. The emitter must report that nothing was delivered. The test checks for stray `WM_CHAR` messages for 100 ms and verifies that the original text and caret stayed in place. After restoring focus to the EDIT, it retries only `X😀` and expects `aX😀b` with the caret at UTF-16 offset 4.

`edit_order` runs just the order checks from `send_input_live`. It sends an initial string (`ab`, `a😀` or `a𠮷`), an editing key and `X` without pauses. For each string it checks the full text and collapsed caret position 20 times each for Enter, Left and Backspace. For the two supplementary characters, Left must move across both UTF-16 units and Backspace must delete both. After Enter and `X`, the caret must be at offset 6 for these two strings. This test does not verify D7, even when all order checks pass.

The focus check moves focus to a second EDIT in the same foreground window after Left moves the caret between `a` and `b`. The second field has the same caret offset in `cd`. The test repeats the switch separately for `X`, Backspace and Delete. Each operation must report no delivery. Both fields must retain their text and caret positions while the test processes queued messages for at least 100 ms. Pressing Backspace or Delete again must leave only `d` or `c`, respectively, in the second field and leave the first field unchanged.

A separate check uses two single-line EDIT controls in the same window. After Tab moves focus from the first field to the second, sending `X` must report no delivery. Both texts (`ab` and `cd`) and the selection in the second field must remain unchanged. The test then places the caret between `c` and `d` and retries only `X` with the same emitter. It expects `ab` and `cXd`, with the caret after `X`.

The `phrases_live` test moves focus to a different standard EDIT while the user holds Insert, then in separate trials while the sender queries the selection after release. Neither field receives the phrase and the retry queue stays empty.

For the selection queries the test selects the emoji in `a😀b`. It checks an exact fit and a replacement one UTF-16 code unit over the limit. The original text and selection stay intact.

Selecting the phrase again inserts it once in the new field only. The test uses simulated controllers and a simulated conversion engine.

The `tab_retry_live` test connects virtual controllers and a simulated conversion engine to the Windows emitter. It commits `ab\t日😀` in one action. After Tab moves focus, the first field must contain `ab`, the second must still contain `cd` and only `日😀` may be pending. The test places the caret between `c` and `d` and presses Retry. It expects `c日😀d` with the caret at UTF-16 offset 4, an empty retry queue and no notice.

A second run presses Discard at the same position. It expects `cd` with the caret at 1 and the notice and queue cleared. Both runs then commit `z`. The first field must still contain `ab`. The second must contain `c日😀zd` after Retry or `czd` after Discard, with the caret just after `z`. This test runs without SteamVR.

Repeat both runs with each hand taking a turn on Retry and the other on Discard. Release both buttons in the same frame. Both fields and the second caret must stay unchanged, with the notice and both pending characters still present. Only a fresh press may retry or discard the text.

Finally, commit `ab\t日\t😀𠮷` across three fields. After the first Tab, hold Discard with the left hand and press Retry with the right. Releasing the left trigger after the second Tab must leave `😀𠮷` pending. Place the caret between `c` and `d` in the last field and press Retry again. Expect `ab`, `日` and `c😀𠮷d` in order. Committing `z` must change only the last field to `c😀𠮷zd`.

At offset 0 with no selection, Left and Backspace cannot move the caret. The test checks each key once in an empty field and once before `ab`. The emitter must report zero bytes delivered for the following `X`, leaving the text and caret unchanged. At the same starting position before `ab`, Enter followed by `X` must produce `\r\nXab` with the caret at offset 3 in all 20 trials.

The test also runs each of the six cases in [Decision 657](#decision-657) 20 times. Home at the start of `ab` and End, Right or Delete at the end must withhold `X` and preserve the original caret and text.

After each of the eight blocked attempts, the test explicitly retries only `X` with the same emitter. In the empty field it expects `X` with the caret at 1. For `ab`, it moves the caret between the letters before retrying and expects `aXb` with the caret at 2. Repeating Left or Backspace there would change the result.

For the selection cases, the test selects the middle character in `a😀b` or `a𠮷b` (UTF-16 offsets 1 to 3). It verifies the selection before sending each editing key immediately followed by `X`. Each case runs 20 times. Enter must produce `a\r\nXb` with the caret at 4, Left must produce `aX😀b` or `aX𠮷b` at 2, and Backspace must produce `aXb` at 2. No text may remain selected.

For Right, place the caret at UTF-16 offset 1 in `a😀b` or `a𠮷b` with no selection. Send Right immediately followed by `X` 20 times per string, resetting the field each time. Right must cross both UTF-16 units of the middle character. Expect `a😀Xb` or `a𠮷Xb` with the caret at offset 4 and no selection.

The Delete check starts with the caret immediately before the middle character in `a😀b` or `a𠮷b`, then repeats with that character selected. A fifth case selects both middle characters in `a😀𠮷b` (UTF-16 offsets 1 to 5). Each case sends Delete immediately followed by `X` 20 times, resetting the field before each trial. The result must be `aXb` with no selection and the caret at offset 2.

A separate test, `appends_each_recovery_commit_once`, replays one sequence from the [Zenz recovery test](m1-conversion-core.md). It appends `暑い` five times and then `熱い` once to `文😀𠮷`. After each separate call it checks the full text and the collapsed selection at the UTF-16 end offset before pumping messages. Run the test binaries separately so each can acquire foreground focus. Only `send_input_live` checks the clipboard sequence number. This fixed sequence tests delivery only. It does not start Zenz or assume a fixed number of attempts before recovery.

## 6. Compatibility matrix

Fill in on a Windows PC with SteamVR. Record the Windows build, SteamVR version, keyboard layout, Windows IME state of the target window, and the exact version of each application.

For the two browser rows, open the same [local input check](fixtures/generic-input.html) from disk in each browser. Use Generic mode and follow steps 1–3 without pasting. Record both field values after each focus change and any unexpected focus movement. Mark unavailable characters as untested. Record a missing glyph separately from a changed character. The page has no scripts or submit action. The automated Win32 edit test alone cannot establish browser compatibility.

Use these steps with the overlay. Release the trigger after each arrow press. On returning to A, record any unexpected caret movement or selection before placing the caret for step 3. For a desktop emitter check, you can substitute Home for the two Left presses after `b` and End for the three Right presses. Record which keys you used.

Run this test without a headset to check that the overlay sends six phrases and seven editing keys in order. Check focus, caret positions and the delivered text in the browser separately.

```sh
cargo test -p trimasel-overlay --test integration -- --exact phrases::browser_check_sends_literal_phrases_and_editing_keys_in_order
```

| Target | Version | ASCII, kana, kanji | 😀, 𠮷 | Editing keys | Limits found | Status |
|---|---|---|---|---|---|---|
| Notepad | 11.2609.11.0 | Matched | Matched | Left, Right, Enter, Backspace | 500 ms wait after each release | Partial |
| Chromium-based browser (Chrome or Edge) | Edge 160.0.4443.35 | Matched | Matched | Left, Right, Backspace | Both fields share one Windows control | Partial |
| Firefox | | | | | | Not verified |
| Discord (desktop app) | | | | | | Not verified |
| VRChat (chatbox and in-world text fields, in VR) | | | | | | Not verified |
| A window running as administrator (UIPI) | Windows 11 build 26320.9877, standard EDIT | Blocked | Blocked | Left, Backspace and Enter blocked | Retry left the field unchanged | Partial |

The full SteamVR matrix remains unverified. If a major target, such as VRChat, drops `KEYEVENTF_UNICODE` input, record it here so D7 (no clipboard fallback) can be revisited.

### Text limits in a standard EDIT (2026-12-31)

Before each text run, TRIMASEL queries the [limit](https://learn.microsoft.com/en-us/windows/win32/controls/em-getlimittext), current length and selection offsets of a standard Unicode EDIT. These queries share a 200 ms budget. TRIMASEL subtracts the selected length and adds the incoming UTF-16 units, excluding the terminating NUL. It does not read the field contents.

An exact fit is allowed. If the result exceeds the limit or the measurements are unavailable or inconsistent, TRIMASEL skips the replacement and leaves the selection intact. A single run waits in full. After a line break or Tab, only the unsent remainder waits. Make room and retry. Another edit between the check and replacement can still change the available space.

The `edit_limit` test uses a multiline Unicode EDIT with its IME detached. It sets the limit in UTF-16 code units with [EM_SETLIMITTEXT](https://learn.microsoft.com/en-us/windows/win32/controls/em-limittext) and checks the entire text and caret after each commit.

All six exact fits matched on both runs on Windows 11 build 26320.9877.

Replacing a selection frees the space it occupied. An emoji such as `U+1F600` takes two units.

The test also checks eight overflows with and without a target token. It compares the original text and selection, then clears the field and retries when the entry fits in an empty field. The `edit_limit_live` test checks the retry notice for one line, a line following Enter and text following Tab. Only the conversion engine and VR controllers are simulated.

The same test checks a retry that delivers only part of the remaining text. It selects the emoji in `x😀y` and commits `ab\t文𠮷\r\n😀`. Here `\t` represents a tab and `\r\n` a line break.

One hand holds Retry or Discard while the other retries at limit 11. The notice now covers only the last emoji. The test raises the limit to 12 so the emoji would fit, then releases the held button. Neither action should take effect until a fresh press. The test repeats both choices with the hands swapped.

Limits and caret offsets count UTF-16 code units. The test leaves the text and selection in place between attempts. The last two rows show alternative outcomes.

| Action | Limit | Field text | Waiting for retry | Caret |
|---|---|---|---|---|
| Commit | 7 | `xab\ty` | `文𠮷\r\n😀` | 4 |
| Retry at the same limit | 7 | `xab\ty` | `文𠮷\r\n😀` | 4 |
| Retry with the other hand | 11 | `xab\t文𠮷\r\ny` | `😀` | 9 |
| Release the held button | 12 | `xab\t文𠮷\r\ny` | `😀` | 9 |
| Press Retry again | 12 | `xab\t文𠮷\r\n😀y` | None | 11 |
| Press Discard again | 12 | `xab\t文𠮷\r\ny` | None | 9 |

The notice must disappear after either fresh press.

The `edit_limit` test starts a separate sender process for three selections. One starts at offset 65,537 and another spans 65,538 UTF-16 units. At one unit short, both the text and selection must stay intact. The test raises the limit by one without restoring the selection, retries `文𠮷` and checks the full text and caret.

Even with room to spare, the sender must stop if it cannot verify the limit, text length or selection. The `edit_limit` test selects the emoji in `a😀b` and changes one reply at a time.

The test checks a zero limit, a length of -1 and a selection reply that arrives after the sender times out.

Two more cases check the [EM_GETSEL](https://learn.microsoft.com/en-us/windows/win32/controls/em-getsel) reply. For positions up to 65,535, the packed return value must agree with both offsets. The test field returns -1 without writing the offsets in one case and reports a different end position in the other. For larger positions, TRIMASEL continues to use the full offsets.

In all five cases the EDIT must receive no replacement request. Its text and selection must stay intact. Once the EDIT replies normally, retrying `文𠮷` in the same field must yield `a文𠮷b` with the caret just before `b`.

A reply with all three values set to zero can also mean the caret is at the start. TRIMASEL accepts that reply. The test checks that inserting text before the first character still works.

#### Before the limit check

A separate diagnostic read the raw UTF-16 units from a focused multiline EDIT after [EM_REPLACESEL](https://learn.microsoft.com/en-us/windows/win32/controls/em-replacesel).

Both the ordinary and target-checked calls reported success in all of the cases below. The offsets start at zero and exclude the end of the selection.

| Initial text | Selection | Text sent | Limit | Text read back |
|---|---|---|---|---|
| `abc` | 3–3 | `XY` | 4 | `abcX` |
| `abc` | 3–3 | `XY` | 3 | `abc` |
| `abc` | 1–2 | `U+1F600` | 3 | `abc` |
| `abc` | 1–2 | `文𠮷` | 4 | `a文c` |
| `abc` | 1–2 | `文𠮷` | 2 | `ac` |

In the last row, the test seeded the field with `WM_SETTEXT` so that it already exceeded the limit. Only the selected character was deleted.

A separate Python test sent the message directly. The replacements at limits 3 and 4 left an unpaired `D83D` and `D842`, respectively. A direct call in the Rust test matched the table. The reason for this difference is unknown.

These results cover only the test control. The diagnostic did not run through SteamVR or test Rich Edit or browser fields.

### Administrator window desktop check (2026-12-28)

On Windows 11 build 26320.9877, the Generic mode emitter at `3241028` ran at medium integrity. A separate process created a writable Win32 EDIT containing `seed` with the caret at offset 4. The probe checked the foreground window, process and focused control before sending `abc日本語😀𠮷` and again before pressing Home. The receiver read its own text and selection after processing messages. Each condition ran once.

| Receiver integrity | Text result | Home result | Final text | Caret |
|---|---|---|---|---|
| Medium | Accepted | Accepted | `seedabc日本語😀𠮷` | 0 |
| High | Blocked, OS error 5, zero bytes delivered | Accepted by SendInput | `seed` | 4 |

The foreground window and clipboard sequence number stayed unchanged. An accepted key did not guarantee a caret move. An error code alone cannot establish why delivery failed. The keyboard layout was Japanese (0411). The desktop probe did not record IME state or run through SteamVR.

### Home followed by text across integrity levels (2026-12-30)

On Windows 11 build 26320.9877, a medium-integrity process used the Generic mode emitter at `6e5fdd9`. A separate process created a writable multiline EDIT with its IME context detached, initial text `seed` and caret at offset 4. The sender tried `abc日本語😀𠮷`, waited 350 ms, then tried Home and `X😀` without a deliberate pause between them. It checked the foreground window, process and focused control before each call. These were independent calls to the emitter, so the probe attempted all three even if an earlier call failed.

| Receiver integrity | First text | Home | `X😀` | Final text | UTF-16 caret |
|---|---|---|---|---|---|
| Medium | Accepted | Accepted | Accepted | `X😀seedabc日本語😀𠮷` | 3 |
| High | Blocked | Blocked | Blocked | `seed` | 4 |

All three blocked calls reported OS error 5 and zero bytes delivered. Unlike the 2026-12-28 check, Home itself returned an error. The probe did not identify the failing Windows call or establish the cause. Each condition ran once with the Japanese keyboard layout (0411). The clipboard sequence number stayed unchanged in both runs. The probe did not exercise the retry queue or SteamVR.

A diagnostic build of `e60950f` repeated each condition once on the same desktop. It cleared the thread's last error before each selection query and replacement, then recorded which calls failed. For the high-integrity EDIT, `SendMessageTimeoutW` returned zero with error 5 for both `EM_REPLACESEL` calls and the `EM_GETSEL` query before Home. The emitter stopped before calling `SendInput`. For the medium-integrity EDIT, the query succeeded, the emitter called `SendInput`, and the final text and caret matched the table. This locates the failure in the diagnostic run without establishing its cause.

### SteamVR input across integrity levels (2026-12-30)

TRIMASEL at `8c4d1ea` ran at medium integrity in Generic mode on Windows 11 build 26320.9877 with SteamVR build 27305959. A separate test process created a writable multiline Windows `EDIT` at medium or high integrity. The field started with `seed` and the caret at the end. The layout was Japanese (0411) with no IME attached to the field.

The test used a virtual headset and two virtual controllers. For the two saved phrases `abcかな漢字😀𠮷` and `z`, the test alternated hands with each press and ran twice at each integrity level, reversing the starting hand. The receiver checked its text and selection at the start, before each press and 500 ms after each release.

At medium integrity both phrases arrived once. The caret moved from UTF-16 offset 4 to 15, then to 16. All 13 checks matched in each six-press run.

At high integrity both attempts to insert the first phrase left the field at `seed` with the caret at 4. The keyboard still showed the unsent phrase after the retry. Discarding it returned to the keyboard. Trying the second phrase produced a new notice containing only `z`. Discarding that phrase cleared the notice. All 19 checks matched in each nine-press run.

In a separate run at high integrity, Left, Backspace and Enter each produced a key delivery error. The notice offered only Close. Closing it restored the keyboard. All 13 checks across six presses found `seed` and the caret at 4.

The clipboard sequence number stayed unchanged throughout. This test covered the keyboard's response and the field's contents. It did not isolate the Windows call responsible or test other elevated apps.

### Browser desktop check (2026-12-28)

On Windows 11 build 26320.9877, the Generic mode emitter from `a928ea9` ran against the local page above in a fresh Microsoft Edge 160.0.4443.35 profile. Windows UI Automation focused each field and read both values. Before and after each input the probe checked focus. It allowed 350 ms after each call and used the Japanese keyboard layout (0411). The clipboard sequence number did not change.

| Step | A | B |
|---|---|---|
| Start | Empty | Empty |
| Type and edit in A | `かな漢字abc` | Empty |
| Switch to B and edit | `かな漢字abc` | `xz` |
| Return to A and append | `かな漢字abc😀𠮷` | `xz` |

Edge matched both values at every step. Neither field lost focus unexpectedly. The target IME state was unavailable. The check compared text, not glyph rendering or rapid input. In Firefox 161.0.1 the first-run screen required consent before the page was accessible. The probe stopped without accepting or sending text. Repeat with an approved test profile. The 2026-12-28 browser check did not use SteamVR.

### Edge through SteamVR (2026-12-30)

The tests used TRIMASEL in Generic mode at `820b8c3` and `78bb3b9` on Windows 11 build 26320.9877 with SteamVR build 27305959 and Microsoft Edge 160.0.4443.35. Each run used the local page in a new test profile. The keyboard layout was Japanese (0411). The probe could not read the IME state directly from the focused control.

#### Typing in the intended field

In three completed desktop runs at `820b8c3`, the emitter followed the local page instructions with Home and End. The probe waited 350 ms after each call. Both fields matched the table above. A screenshot of field A in the second run showed glyphs for both `😀` and `𠮷`.

A separate desktop run at `78bb3b9` grouped the same ten calls by field (A, B, A), with no deliberate pause between calls in each group. After each group the probe waited 350 ms and checked both fields, the focused field and the caret. All three results matched. This run did not check the text between calls in a group.

The SteamVR runs used a virtual headset and two virtual controllers. [Save each text fragment as a separate phrase](user-guide.md#add-a-phrase). The overlay has no Home or End key, so use the arrows to reach the same positions.

1. In A, insert `ac`, press Left and insert `b`. Press Left twice, then insert `かな漢字`.

2. In B, insert `xy`, press Backspace and insert `z`.

3. Return to A, press Right three times and insert `😀𠮷`.

Each of the six phrases took three presses to open the list, choose a phrase and insert it. Six arrow presses and one Backspace brought the total to 25 presses.

The probe used Windows UI Automation to check both field values, the focused field and the caret position. It checked once at the start, 500 ms after each of 25 trigger releases and after each of two field switches.

All 28 checks matched in each of three runs, two at `820b8c3` and one at `78bb3b9`. A contained `かな漢字abc😀𠮷` and B contained `xz`. The clipboard sequence number stayed unchanged. Rapid input through SteamVR and physical controller tracking remain unverified.

The probe recorded the Windows IME indicator during the third desktop run and the last two SteamVR runs of this sequence. It showed `A` at the start, on switching to B, on returning to A and after the last insertion each time.

#### Switching fields before inserting a phrase

Both text areas shared the same focused Windows control and thread. Generic mode uses that pair to identify the destination of a saved phrase. The SteamVR results matched before and after the addition of flick input. Each phrase was chosen while A had focus. A stayed empty in all three cases.

| Action after choosing a phrase in A | B before the action | B after the action |
|---|---|---|
| Move focus to B and choose **Close** | Empty | Empty |
| Move focus to B and choose **Insert** for `ac` | Empty | `ac` |
| Hold **Insert** for `b`, move focus to B and release | `ac` | `acb` |

In the last case, B still contained only `ac` while the trigger was held. The field change did not cancel insertion.

Both builds also passed a cancellation check. The probe moved focus from A to B while holding **Insert** with the left trigger, then from B to A in a separate press with the right trigger.

In each case, the probe aimed that controller off the keyboard and waited for the button highlight to disappear before releasing. Both fields stayed empty. Closing the preview, choosing `ac` again and pressing **Insert** put it in A once.

### Notepad through SteamVR (2026-12-30)

In Generic mode, TRIMASEL at `ed63e27` delivered both lines to Notepad 11.2609.11.0 on Windows 11 build 26320.9877 with SteamVR build 27305959. The test used a virtual headset and two virtual controllers. The keyboard layout was Japanese (0411). The taskbar IME indicator showed `A` at four checkpoints in each run. The probe could not read the IME state directly from the editor.

[Save each of the six strings as a phrase](user-guide.md#add-a-phrase). Start in an empty document. Alternate hands on every press and repeat the run with the other hand first.

1. Insert `ac`, press Left and insert `b`. Press Left twice and insert `かな漢字`.

2. Press Right three times and insert `😀𠮷`. Press Left to move between these characters, then Right to return to the end.

3. Press Enter, insert `xy`, press Backspace and insert `z`.

Each run took 18 presses for the six phrases and ten for the editing keys. The probe checked the focused editor, the full text and both selection endpoints at the start and 500 ms after each trigger release. All 29 checks matched in each run. The clipboard sequence number stayed unchanged.

The first line read `かな漢字abc😀𠮷` and the second read `xz`. In both runs the caret ended at UTF-16 offset 14 with each line break counted as one LF. Images of the first line in Notepad showed both glyphs. Rapid input through SteamVR and tracking with physical controllers remain unverified.

### Notepad delivery probe (2026-12-28)

A separate desktop probe used Windows 11 build 26320.9877 and classic Notepad 10.0.26100.6 (the Win32 EDIT control). It ran outside SteamVR. The probe checked the foreground window and focused control, sent each sample to an empty test document, then compared the UTF-16 units read through `WM_GETTEXT`. The keyboard layout and IME state were not recorded.

`SendInput` delivered `abcかな漢字` and `😀𠮷` intact. Backspace removed the final kanji. For the long sample, repeat `a😀𠮷日本語` 64 times and send it in one call. An early read returned a matching prefix. A later run matched all 512 UTF-16 units. Wait for the complete text before clearing the document or starting another sample. A successful send alone does not establish delivery.

A follow-up read timed out after the full match. The next probe confirmed that the complete sample was still present. In a separate `EM_REPLACESEL` experiment all three samples matched and the clipboard sequence number stayed unchanged. This experiment does not change the shipping input method or resolve the known limitation on other Notepad versions.

### Packaged Notepad (2026-12-28)

On the same Windows build, the desktop probe also reached the packaged Notepad 11.2609.11.0. It used a separate empty document and checked the focused editor before each sample. For each of the three samples above, it tried `EM_REPLACESEL` first, cleared the document, then used TRIMASEL's `SendInput` emitter.

Both methods returned the expected UTF-16 text for all three samples. Backspace removed the final kanji after each short mixed-script sample. The long text matched on the first poll after replacement and the 33rd poll after keyboard input. The clipboard sequence number stayed unchanged. These are observations from one run outside SteamVR. Keep the known limitation until the VR delivery path has been checked.

### Decision 621 verification on 2026-12-28

On Windows 11 build 26320.9877, the production emitter sent `a😀𠮷日本語` repeated 64 times (512 UTF-16 units) to an empty field. The standard Win32 EDIT and packaged Notepad 11.2609.11.0 (RichEditD2DPT) each matched the entire string 20 consecutive times. Clear the field and confirm it is empty before every round. The EDIT test checks the caret before pumping keyboard events. The Notepad probe checks the foreground process, test document and focused control, then compares the raw UTF-16 readback. The clipboard sequence number stayed unchanged in both tests. Other applications and Notepad versions remain unverified.

### Editing keys between commits in packaged Notepad (2026-12-28)

On Windows 11 build 26320.9877, text following an editing key could appear in the wrong place or disappear in Notepad 11.2609.11.0 (RichEditD2DPT). The desktop probe used the release build of the platform emitter at `b8ca783` outside SteamVR. It did not measure the frequency during interactive typing.

In an empty test document, send `ab` with `emit_text`, one key with `emit_control`, then `X` with `emit_text`. Check the foreground process, document and focused control before each call. Read the field after 500 ms and clear it between trials. Compare ten trials with no deliberate pause against two with a 500 ms pause after the key. Here `LF` represents a line break after normalizing CRLF and CR.

| Key | Expected | No pause (10 of 10 per key) | With pause (2 of 2 per key) |
|---|---|---|---|
| Enter | `ab LF X` | `abX LF` | `ab LF X` |
| Left | `aXb` | `abX` | `aXb` |
| Backspace | `aX` | `ab` | `aX` |

The text calls use synchronous `EM_REPLACESEL`. The intervening `SendInput` call queues a key and can return before the application processes it. The results are consistent with this ordering risk. The pause is a comparison condition, not a guaranteed remedy. The text-only test above cannot detect this failure.

### Decision 628

For direct text targets, the emitter records the focused window, its thread and the selection offsets before injecting Enter, Left or Backspace. It uses `EM_GETSEL` without reading the text. Before sending the next key or nonempty text, it allows up to 200 ms for a collapsed selection in the same focused field. Enter must advance past the old selection start. Left and Backspace must move back or collapse a selection to its start. The first matching observation ends the wait.

If the field changes, a query fails or the caret stays put, the next input is withheld. This includes Left at the start of a document. Unrelated caret movement can resemble an edit. Check the field before retrying. In a commit such as `ab\nX`, a failure before sending Enter keeps `\nX`. Once the key has been injected, only `X` waits. Standalone key presses are never queued for retry.

On Windows 11 build 26320.9877, the release build produced the expected text in 20 consecutive trials per key in both packaged Notepad 11.2609.11.0 and a standard multiline EDIT. Each trial sent `ab`, the key and `X` without pauses between calls. The EDIT test runs the sender on a worker thread while the window processes input. Left in an empty EDIT withheld `X` as expected.

A separate SteamVR test with two virtual controllers stopped before sending any keys because the test EDIT did not have foreground focus.

### Other keys followed by text in a standard EDIT (2026-12-29)

On Windows 11 build 26320.9877, a desktop probe used the debug build of the emitter at `dce7a0f` (Rust 1.100.1). Each trial reset a multiline EDIT to `ab` and set the selection as shown below. A worker sent the key and then `X` while the window thread processed messages. The probe waited at least 50 ms after sending `X` before checking the full text and caret.

Each cell shows the text and final caret offset. All 20 trials per cell gave the same result. The interval is the requested pause between the key and `X`. `\t` denotes a tab.

| Key | Initial offsets | No pause | 50 ms pause (expected order) |
|---|---|---|---|
| Home | 2–2 | `abX`, 0 | `Xab`, 1 |
| End | 0–0 | `Xab`, 3 | `abX`, 3 |
| Right | 0–0 | `Xab`, 2 | `aXb`, 2 |
| Tab | 0–0 | `X\tab`, 2 | `\tXab`, 2 |
| Delete | 0–0 | `Xb`, 1 | `Xb`, 1 |
| Left | 2–2 | `aXb`, 2 | `aXb`, 2 |

With no selection, Delete and insertion in either order can produce the same result. A separate trial selected `a` (offsets 0–1) before Delete. With no pause, 18 of 20 attempts left only `X` and two left the expected `Xb`. Inserting `X` over the selection first would leave Delete pointing at `b`. With the 50 ms pause, all 20 attempts left `Xb`. The caret ended at 1 in every attempt.

The pause was a comparison condition and cannot guarantee delivery order. These tests did not cover Notepad or SteamVR.

### Decision 657

The same 200 ms confirmation window applies to Home, End, Right, Tab and Delete. Home must move before the original selection or collapse it to its start. End and Right must move past the original selection or collapse it to its end. Tab must advance past the original start. Delete must leave the caret at the original start and shorten the text. Of these editing keys, only Delete queries the length with `WM_GETTEXTLENGTH`. No text is retrieved.

The test sends each key immediately followed by `X` in `ab`. It expects `Xab` after Home from the end, `abX` after End from the start, `aXb` after Right from the start and `\tXab` after Tab from the start. Delete must produce `Xb` both from the start and with `a` selected.

A focus change, including Tab moving to another field, blocks the next input. If confirmation fails after a key was sent, retry starts at the unsent text. For example, after the Tab in `ab\tX` only `X` remains. Unrelated changes in the same field can still resemble a completed edit.

On Windows 11 build 26320.9877, all six cases matched the expected text and caret 20 times each in both a standard multiline EDIT (debug) and Notepad 11.2609.11.0 (release). Home at the start and End, Right and Delete at the end withheld `X`. Moving between the letters and retrying only `X` produced `aXb` with the caret at 2. Each of these four cases ran once in EDIT and 20 times in Notepad. Both tests called the emitter directly, outside SteamVR.

### Editing at the start of a Notepad document (2026-12-29)

On Windows 11 build 26320.9877, a desktop probe used the release build of the emitter at `7ebecb1` and packaged Notepad 11.2609.11.0 (`RichEditD2DPT`). Start with an empty document or `ab`. Verify that both selection offsets are zero, send the editing key immediately followed by `X`, then check the delivery result, text and caret. Each combination ran 20 times.

- Left and Backspace left the text unchanged and the caret at zero in all 80 trials. The emitter reported zero bytes delivered for `X`.
- Enter inserted a line break followed by `X` in all 40 trials. With line endings normalized to LF, the final text was `\nX` or `\nXab`. Notepad reported caret offset 2 in both cases.

A second probe used the release build at `4a4d558` with the same Windows and Notepad versions. After Left or Backspace at offset 0, it verified that the first attempt to send `X` delivered zero bytes and left the text and caret unchanged. It then retried only `X` with the same emitter. Each row matched 20 times per key. The final selection was empty in all 120 trials.

| Initial text | Caret before retry | Final text | Final caret |
|---|---|---|---|
| Empty | 0 | `X` | 1 |
| `ab` | 0 | `Xab` | 1 |
| `ab` | 1 | `aXb` | 2 |

Moving the caret between the letters before retrying makes a repeated Left or Backspace visible in the result. Neither probe pressed the retry button or used SteamVR.

### Left inside a two-letter selection (decision 642)

Select `bc` in `abcd` from offset 1 to 3. If Left collapses the selection between `b` and `c` (offset 2), that position does not confirm the edit. If the caret stays there, the following `X` waits for retry. Check the caret before retrying. The retry does not repeat Left.

On Windows 11 build 26320.9877, a desktop probe using the debug emitter at `b592c68` sent Left immediately followed by `X` to a standard multiline EDIT. In all 20 trials the caret ended at offset 2, the text remained `abcd`, and the emitter reported zero bytes delivered for `X`. Three calls reported Windows error 1460 (timeout). The probe did not exercise the retry UI.

### Two selected letters in Notepad (2026-12-29)

On Windows 11 build 26320.9877, packaged Notepad 11.2609.11.0 (`RichEditD2DPT`) accepted `X` before `b` after Left in all 20 trials. The standard EDIT above withheld `X`. Both reported a final caret offset of 2, so check the text as well as the caret.

Use the release build of the platform emitter at `34135d0`. In an empty test document, send `abcd`, select `bc` with `EM_SETSEL` and verify offsets 1 and 3 with `EM_GETSEL`. Send the editing key immediately followed by `X`. Read the text and selection after the last call, then clear the document. Each row matched 20 consecutive times with no selection remaining. The table represents a line break as `\n` and counts caret offsets from zero.

| Key before X | Final text | Final caret |
|---|---|---|
| Left | `aXbcd` | 2 |
| Enter | `a\nXd` | 3 |
| Backspace | `aXd` | 2 |

### Supplementary characters in Notepad (2026-12-29)

On Windows 11 build 26320.9877, a desktop probe used the release build of the platform emitter at `a1d5c8f` with packaged Notepad 11.2609.11.0 (`RichEditD2DPT`). In an empty test document, send the initial string, one editing key and `X` without pauses. Read the text with `WM_GETTEXT` and the selection with `EM_GETSEL` after the last call. Clear the document between trials. All nine combinations matched in 20 consecutive trials each. The selection was always empty.

| Initial text | Enter then X | Left then X | Backspace then X |
|---|---|---|---|
| `ab` | `ab\r\nX` (4) | `aXb` (2) | `aX` (2) |
| `a😀` | `a😀\r\nX` (5) | `aX😀` (2) | `aX` (2) |
| `a𠮷` | `a𠮷\r\nX` (5) | `aX𠮷` (2) | `aX` (2) |

Numbers in parentheses are zero-based caret offsets. The probe normalized line endings for text comparison. After Enter, the text read back contained one more UTF-16 unit than the caret offset. Do not use the standard EDIT offset of 6 for the last two Enter cases in this Notepad version. This probe did not check D7 or use SteamVR.

### Editing keys through SteamVR (2026-12-28)

On Windows 11 build 26320.9877, all 15 trials in packaged Notepad 11.2609.11.0 (RichEditD2DPT) matched the expected text. The test used a release build of `0793361` with direct ASCII input, a virtual headset and two virtual controllers. Two setup attempts stopped before input because the foreground process or document did not match. Neither counts as a trial.

For each trial, the harness set the document to `ab` with the caret at the end. It checked the controller rays against the overlay, pressed the editing key with the left trigger, then pressed `x` with the right trigger. It held each trigger for 100 ms and read the document 450 ms after the second release. The test normalized line endings to LF.

| Left trigger | Expected text | Matches |
|---|---|---|
| Enter | `ab`, line break, `x` | 5/5 |
| Left arrow | `axb` | 5/5 |
| Backspace | `ax` | 5/5 |

These results cover the scripted trigger sequence. They do not measure the error rate during manual typing or the back-to-back emitter calls tested above.

### Two selected letters through SteamVR (2026-12-29)

All 15 trials placed lowercase `x` where the direct Notepad check inserted uppercase `X`. Two setup attempts stopped before input and are excluded. The test used Windows 11 build 26320.9877, packaged Notepad 11.2609.11.0 (`RichEditD2DPT`) and a release build of `94b5600` with direct ASCII input. A virtual headset and two virtual controllers drove the overlay.

Set the document to `abcd` and verify that `bc` is selected at offsets 1 to 3 before each trial. Check both laser hits, then press the editing key with the left trigger and `x` with the right. Hold each for 100 ms. Read the text and selection 450 ms after releasing the right trigger. The table uses `\n` for a line break and zero-based caret offsets. No selection remained.

| Editing key | Final text | Final caret | Matches |
|---|---|---|---|
| Enter | `a\nxd` | 3 | 5/5 |
| Left | `axbcd` | 2 | 5/5 |
| Backspace | `axd` | 2 | 5/5 |

These trials cover selected ASCII letters in Notepad. They do not measure physical controller tracking or manual typing errors.

## 7. Dependencies

No new crate. The existing `windows-sys` 0.61.2 (released 2025-10-06, MIT OR Apache-2.0) now enables `Win32_UI_Controls` in production as well as tests. The Windows-only overlay test uses the same version. `Cargo.lock` lists it under `trimasel-overlay` without changing any versions.

---

# 日本語

状態: M4（Issue #9）の最初の作業単位、2026-12-01。英語版を正本とします。

## 1. この作業単位に含まれるもの

| パス | 役割 |
|---|---|
| `crates/trimasel-platform/src/text.rs` | OS に依存しない `TextEmitter` の境界（設計書 4.7節）と、`ControlKey`、`EmitError`。 |
| `crates/trimasel-platform/src/key_events.rs` | Win32 の `KEYBDINPUT` に入れる値をただのデータとして組み立て、`SendInput` が受け付けた件数が足りない場合を処理します。Win32 の型を使わないため、どの OS でもコンパイルでき、試験も動きます。 |
| `crates/trimasel-platform/src/windows/send_input.rs` | Windows v1 向けの実装 `Win32SendInputEmitter`。`SendInput` を呼ぶのはここだけです。 |
| `crates/trimasel-platform/tests/send_input_live.rs` | Windows で明示的に有効にしたときだけ動く実機試験。試験が作った Win32 のエディットウィンドウへ入力し、その文字列を読み戻します。 |

この作業単位に含まれないもの:

- キーボードから `TextEmitter` への接続。この作業単位の外で 2026-12-09 に追加しました。`crates/trimasel-overlay` の `EmitterSink` が `TextEmitter` へ入力する `OutputSink` で、`trimasel.exe` はこれに `Win32SendInputEmitter` を渡します（設計書 4.1節）。
- 送出に失敗したときのオーバーレイ上の通知。これも 2026-12-09 に追加しました（3節）。
- 「フォーカス中のウィンドウに入力」の表示（設計書 3.7節）。上部バーに出るのはモードの表示（`汎用`）だけです。
- SteamVR オーバーレイを使ったフォーカス非奪取の確認と、実アプリでの互換性検証表（6節）。SteamVR が動く Windows の PC が必要です。

## 2. 確定文字がフォーカス中のウィンドウへ届くまで

`TextEmitter::emit_text(text)`:

1. 制御文字（`char::is_control`。U+0000〜U+001F、U+007F〜U+009F）を含む文字列は受け付けず、何も送りません。
2. フォーカス先がUnicode版のEdit、RichEdit20W、RichEdit50W、RichEditD2D、RichEditD2DPTの場合は、送る直前にフォーカスを再確認します。読み取り専用なら送りません。`EM_REPLACESEL`で末尾にNULを付けたUTF-16文字列を一度に渡し、元に戻せるようにします。選択部分を置き換え、選択がなければカーソル位置に挿入します。失敗した文は再送待ちになります。2秒で時間切れになっても後から届く場合があります。再送前に入力欄を確認してください。`SendInput`で自動的に送り直すことはありません。処理の完了だけでは全文の到達を確認できません。
3. ほかの入力欄では、文字列を UTF-16 に変換し、コード単位ごとに押下（`wVk = 0`、`wScan = コード単位`、`KEYEVENTF_UNICODE`）と、それに続く解放（同じ値に `KEYEVENTF_KEYUP` を加えたもの）を作ります。😀（U+1F600）のような基本多言語面の外の文字は、上位サロゲートの押下、上位サロゲートの解放、下位サロゲートの押下、下位サロゲートの解放の順になります。正規化はしません。結合文字や絵文字の連なりも、コード単位ごとにそのまま送ります。
4. キーイベントを使う場合は、すべてのレコードを1回の `SendInput` で送ります。`time` と `dwExtraInfo` は 0 です。

`TextEmitter::emit_control(key)` は、標準の仮想キーの押下と解放を1回の `SendInput` で送ります。

| `ControlKey` | 仮想キー | スキャンコード | `KEYEVENTF_EXTENDEDKEY` |
|---|---|---|---|
| `Backspace` | `VK_BACK`（0x08） | 0x0E | なし |
| `Enter` | `VK_RETURN`（0x0D） | 0x1C | なし |
| `Tab` | `VK_TAB`（0x09） | 0x0F | なし |
| `Left` | `VK_LEFT`（0x25） | 0x4B | あり |
| `Right` | `VK_RIGHT`（0x27） | 0x4D | あり |
| `Home` | `VK_HOME`（0x24） | 0x47 | あり |
| `End` | `VK_END`（0x23） | 0x4F | あり |
| `Delete` | `VK_DELETE`（0x2E） | 0x53 | あり |

- スキャンコードを読むアプリは、スキャンコードと拡張キーのフラグを見て、同じスキャンコードを持つテンキーのキーとナビゲーションキーを区別します。Microsoft Learn の「About Keyboard Input」（拡張キーのフラグ）は、ナビゲーションキー群の矢印、Home、End、Delete を拡張キーとしています。
- キーイベントを使う場合は、`emit_*` の1回の呼び出しを1回の `SendInput` にまとめるため、1回の確定は途中で分かれません。Microsoft Learn によると、`SendInput` はイベントを順に挿入し、ほかのキーボードやマウスの入力を間に挟みません。
- 文字列の中の改行はアプリに Enter キーの押下ではなく Unicode の文字として届くため、Enter キーで動くアプリ（チャットの送信など）は反応しません。そのため制御文字は受け付けず、キーボード側が `ControlKey::Enter` や `ControlKey::Tab` を送ります。

## 3. 送出に失敗したとき

- 必要な再試行の後も未送出のイベントが残る場合、`emit_*` は `EmitError::Blocked { inserted, total, delivered_bytes, os_code }` を返します。`inserted == 0`（`EmitError::nothing_delivered`）は、送出側で受理を確認できた入力がないことを表します。`EM_REPLACESEL`がタイムアウトした場合は、遅れて文字が入ることがあるため再送前に入力欄を確認してください。
- `delivered_bytes` は、イベントがすべて挿入された先頭部分の長さ（バイト数。制御キーでは 0）です。キーボードは残りを捨てずに保持できます。
- 押下直後に送出が止まると、対応する解放だけを一度再送します。受理された解放は `inserted` に加えます。これで全件がそろえば送出成功です。未送出分がある場合は、全イベントがそろった文字だけを `delivered_bytes` に含めます。補助平面の文字は UTF-16 の2単位がそろう必要があります。
- `SendInput`が受理した件数が足りないときは、直後の`GetLastError`を`os_code`に記録します。キーを送る前の選択範囲の確認などで`SendMessageTimeoutW`が失敗した場合も、エラーコードをここに記録します。Microsoft Learn には、UIPI に遮断されると `SendInput` は失敗するが、戻り値でも `GetLastError` でも原因が UIPI だとは分からない、とあります。6節では受信側の権限を変えて結果を比較しています。
- 2026-12-09 以降、オーバーレイは `Blocked` のときに通知を表示します（設計書 3.9節）。`EmitterSink` が `delivered_bytes` より後ろの文字を保持し、通知で送り直すか捨てるかを選べます。遮断された制御キーは保持しません。通知はキーを送れなかったことを伝え、利用者がもう一度押します。Windows では未検証です。SteamVR が動く Windows の PC がなかったため、通知は台本どおりに動く `TextEmitter` でしか動かしていません。
- 片手で通知のボタンを押している間に、もう一方の手で再送して一部の文字が届くと、押していた操作は取り消されます。残りの文字を確認してから押し直してください。

## 4. 送出部が行わないこと

- **クリップボードを使わない（D7）**: 文字の送出処理はクリップボードのAPIを呼びません。実機試験の`send_input_live`では、試験用ウィンドウを開く前と閉じた後にクリップボードの変更番号を比較します。どちらかが0なら試験は失敗です。最初の値が0ならウィンドウを開かず、フォーカスを移さずに送出前に停止します。試験ではクリップボードの内容を読みません。
- **送り先を制限せず、OSC も持たない（D13）**: 入力は、SteamVR のシーンのプロセスかどうかを確かめずに、キーボードフォーカスを持つウィンドウへ送ります。TRIMASEL に VRChat の OSC 送信はありません。
- **フォーカスを動かさない**: 送出部はウィンドウを作らず、フォーカスを設定しません。実機試験では、入力の前後でフォアグラウンドのウィンドウが同じであることを確かめます。SteamVR オーバーレイそのものが TRIMASEL にフォーカスを移さないこと（`WS_EX_NOACTIVATE`、4.6節）は、M2 のオーバーレイで確認します。

## 5. ビルドと試験

どの OS でも:

```sh
cargo test -p trimasel-platform
```

この試験は、UTF-16 への変換（ASCII、かな、漢字、全角文字）、サロゲートペア（😀、𠮷、国旗）、結合文字の連なり、押下と解放の組、仮想キーの表、制御文字の拒否、偽の `SendInput` を使った件数不足（0件、一部、サロゲートペアの途中、押されたままのキー、解放の再送の失敗）を確かめます。

Windows では `cargo test --workspace` で次の単体試験も動きます。フラグと仮想キーの値を `windows-sys` と比べる試験、スキャンコードをお使いのキーボード配列での `MapVirtualKeyW` の結果と比べる試験、`INPUT` レコードの中身を確かめる試験です。Linux では、`cargo clippy --workspace --all-targets --target x86_64-pc-windows-msvc -- -D warnings` で Windows 向けのコードと試験の型検査ができます（リンクと実行はしません）。

実機試験は本物のキーボード入力を送ります。既定では Cargo が `ignored` と表示します。実行には次の環境変数とフラグの両方が必要です。デスクトップのセッションで実行し、数秒の間キーボードとマウスに触れないでください。

```bat
set TRIMASEL_TEST_SENDINPUT=1
cargo test -p trimasel-platform --test send_input_live -- --ignored --nocapture
cargo test -p trimasel-platform --test fallback_live -- --ignored --nocapture
cargo test -p trimasel-platform --test edit_order -- --ignored --nocapture
cargo test -p trimasel-platform --test edit_limit -- --ignored --nocapture
cargo test -p trimasel-overlay --test edit_limit_live -- --ignored --nocapture
cargo test -p trimasel-overlay --test phrases_live -- --ignored --nocapture
cargo test -p trimasel-platform --test recovery_edit -- --ignored --nocapture
cargo test -p trimasel-overlay --test tab_retry_live -- --ignored --nocapture
```

`send_input_live` は Windows の IME を切り離した複数行のエディットウィンドウを作り、ASCII、かな、漢字、😀、𠮷 を入力し、すべての `ControlKey` を押して、手順ごとに文字列とカーソル位置を確かめます。矢印キーで文字列が変わらないときも、UTF-16 で数えた位置が期待どおりで選択範囲が空かを確認します。各操作の直前と結果を待つ間に、試験用の入力欄が前面にあり、キーボードフォーカスを持つことを確認します。どちらかが外れたことを検出すると、次の操作に進まず試験を中止します。また、各操作の直前に試験用の入力欄から IME コンテキストを取得できた場合も中止します。確認から入力が届くまでの間にもフォーカスは変わり得るため、試験中はキーボードやマウスを操作しないでください。

`fallback_live`は編集欄の子ウィンドウ（STATIC）にフォーカスを移し、`a😀𠮷日本語`を64回繰り返した文を一度に送ります。`WM_CHAR`で届いたUTF-16の全512単位を順番どおりに照合します。親の編集欄（EDIT）は空のままで、カーソルが先頭にあることも確かめます。検証範囲はWindowsのメッセージが届くところまでです。クリップボードの検査（D7）には`send_input_live`を使います。各アプリでの入力は別に確認してください。

続いて同じ試験で親の編集欄に`ab`を入力し、左矢印を押します。カーソルが先頭から1単位の位置に移ったら、子ウィンドウ（STATIC）にフォーカスを移して`X😀`を送ります。送信処理が1文字も送らなかったと報告し、100ミリ秒間に`WM_CHAR`が届かないことを確認します。元の欄の文字とカーソル位置も変わっていないことを確かめます。元の欄にフォーカスを戻して`X😀`だけを再送すると、全文は`aX😀b`になり、カーソルは先頭からUTF-16で4単位の位置に移ります。

`edit_order`は`send_input_live`の入力順の検査だけを実行します。最初の文字列（`ab`、`a😀`、`a𠮷`）に続けて、編集キーと`X`を間隔を空けずに送ります。各文字列でEnter、左矢印、Backspaceをそれぞれ20回試し、全文とカーソル位置が一致して選択範囲が空であることを確認します。末尾が😀または𠮷の場合は、左矢印でUTF-16の2単位分を移動し、Backspaceで2単位とも削除します。この2例でEnterと`X`を送った後のカーソル位置は先頭から6単位進んだ位置です。この試験に合格してもD7は未検証です。

左矢印でカーソルが`a`と`b`の間に移った後、同じウィンドウ内の別の編集欄にフォーカスを移します。移動先でもカーソルを`c`と`d`の間に置きます。`X`、Backspace、Deleteをそれぞれ試すたびに、この切り替えを繰り返します。どの操作も未送出と判定され、少なくとも100ミリ秒間メッセージを処理しても両方の欄で本文とカーソル位置が変わらないことを確認します。移動先でBackspaceを押し直すと`d`だけが、Deleteを押し直すと`c`だけが残り、元の欄は変わりません。

別の試験では同じウィンドウ内に1行の編集欄を2つ用意します。Tabで最初の欄から次の欄へ移った後に`X`を送ると、未送出となることを確認します。両方の本文（`ab`と`cd`）と移動先の選択範囲は変わりません。次に`c`と`d`の間にカーソルを置き、同じ送出処理で`X`だけを再送します。本文が`ab`と`cXd`になり、カーソルが`X`の直後にあることを確認します。

`phrases_live` では定型文の「入力する」を押している間に、入力先を別の標準 EDIT へ切り替えます。ボタンを離した後に選択範囲を調べている間も同じ操作を試します。どちらの欄にも定型文は入らず、再送待ちにも残りません。

選択範囲の試験では `a😀b` の絵文字を選びます。置き換えた後の文字数は上限ちょうどか、UTF-16 で1単位多いかのどちらかです。元の欄には本文と選択範囲が残ります。

新しい欄で定型文を選び直すと、その欄にだけ1回入ります。コントローラーと変換エンジンは試験用です。

`tab_retry_live`では仮想コントローラーと試験用の変換エンジンからWindowsの送出処理を呼び、`ab\t日😀`を一度に確定します。Tabで欄が移った後、最初の欄が`ab`、次の欄が`cd`のままで、`日😀`だけが再送待ちになることを確認します。`c`と`d`の間にカーソルを置いて再送を押すと、本文は`c日😀d`になり、カーソル位置はUTF-16で4になります。再送待ちが空になり、通知が閉じることも確認します。

2回目は同じ位置で破棄を押します。本文は`cd`、カーソル位置は1のまま、再送待ちが空になって通知が閉じることを確認します。どちらの試験でも最後に`z`を確定します。最初の欄は`ab`のままです。次の欄は再送後なら`c日😀zd`、破棄後なら`czd`となり、カーソルは`z`の直後にあります。SteamVRは使いません。

さらに、左手で再送、右手で破棄を押す場合と、その逆の場合で両方の試験を繰り返します。再送と破棄を同じフレームで離した時点では、両方の欄の本文と移動先のカーソル位置は変わらず、通知と再送待ちの2文字が残ります。押し直したボタンの操作だけが実行されます。

最後に、3つの欄で`ab\t日\t😀𠮷`を一度に確定します。最初のTabで移動したら、左手で破棄を押したまま右手で再送します。2回目のTabで移動した後に左手を離しても、再送待ちの`😀𠮷`は残ります。最後の欄の`c`と`d`の間で再送を押し直すと、各欄の本文は順に`ab`、`日`、`c😀𠮷d`になります。続けて`z`を確定すると最後の欄だけが`c😀𠮷zd`に変わります。

何も選択せずにカーソルを先頭に置くと、左矢印やBackspaceを押しても位置は変わりません。空欄と`ab`の先頭で各キーを1回ずつ試し、後続の`X`の送出量が0バイトで本文とカーソル位置が変わらないことを確認します。`ab`の先頭でEnterと`X`を続けて送った場合は、20回とも本文が`\r\nXab`、カーソル位置が3になることを確認します。

[判断セット657](#判断セット657)の6例も各20回試します。`ab`の先頭でHomeを押した場合と、末尾でEnd、右矢印、Deleteのいずれかを押した場合は、`X`を送らずに本文とカーソル位置を保つことを確認します。

送出が止まる8例では、同じ送出処理で`X`だけを再送します。空欄では本文が`X`、カーソル位置が1になることを確認します。

`ab`では再送前にカーソルを2文字の間に移します。左矢印やBackspaceを繰り返すと結果が変わるため、本文が`aXb`、カーソル位置が2になることを確認します。

範囲選択の試験では、`a😀b`または`a𠮷b`の中央の1文字を選択します。UTF-16で選択範囲の始点が1、終点が3であることを確認してから、編集キーと`X`を間隔を空けずに送ります。各キーで20回ずつ試します。

Enterの場合は`a\r\nXb`でカーソル位置は4です。左矢印では`aX😀b`または`aX𠮷b`、Backspaceでは`aXb`となり、どちらもカーソル位置は2です。いずれも選択範囲が空であることを確認します。

右矢印の試験では、`a😀b`と`a𠮷b`の中央の文字の直前（UTF-16の位置1）にカーソルを置きます。文字は選択しません。毎回欄を初期状態に戻し、右矢印と`X`を間隔なしで各20回送ります。右矢印で中央の文字の2単位分を移動し、本文が`a😀Xb`または`a𠮷Xb`になることを確認します。カーソル位置は4で、選択範囲は空です。

Deleteの試験では、`a😀b`と`a𠮷b`の中央の文字の直前にカーソルを置く場合と、その文字を選択する場合を試します。5例目では`a😀𠮷b`の中央の2文字を選択します（UTF-16の位置1から5まで）。各例で毎回本文と選択範囲を設定し直し、Deleteと`X`を間隔なしで20回ずつ送ります。本文が`aXb`で選択範囲が空になり、カーソル位置が2であることを確認します。

別の試験`appends_each_recovery_commit_once`で[Zenzの復帰試験](m1-conversion-core.md)の一例を再現します。入力欄の「文😀𠮷」に「暑い」を5回、続けて「熱い」を1回、1語ずつ書き足します。送るたびにメッセージを処理する前に全文を読み戻し、選択範囲がなくカーソルがUTF-16で数えた末尾にあることを確認します。各試験が前面でフォーカスを取得できるように、実行ファイルは別々に起動してください。クリップボードの変更番号は`send_input_live`だけで確認します。送出だけを調べるため、Zenzは起動しません。実際に補正が復帰するまでの回数は一定ではありません。

## 6. 互換性検証表

SteamVR が動く Windows の PC で記入します。Windows のビルド、SteamVR の版、キーボード配列、送り先ウィンドウでの Windows IME の状態、各アプリの正確な版を記録します。

ブラウザーの2行は、同じ[入力確認用ページ](fixtures/generic-input.html)を各ブラウザーでローカルから開きます。汎用モードで貼り付けを使わず、手順1〜3を進めます。フォーカスを切り替えるたびに両方の欄の内容と意図しないフォーカス移動を記録します。

入力できない文字は未検証とします。字形が表示されない場合と別の文字に変わった場合は分けて記録します。このページにはスクリプトも送信操作もありません。Win32 の入力欄での自動試験だけではブラウザーでの動作は確認できません。

オーバーレイで矢印キーを続けて押すときは、1回ごとにトリガーを離します。Aに戻ったときに意図しないカーソルの移動や文字の選択があれば、手順3の位置に合わせる前に記録します。

デスクトップで送出処理を直接試す場合は、`b` の後の左矢印2回をHomeに、右矢印3回をEndに置き換えることもできます。使ったキーを記録してください。

次の試験ではヘッドセットを使わずに、定型文6件と編集キー7回の送出順を調べます。ブラウザーのフォーカスやカーソルの位置、実際に届いた文字は別に確認します。

```sh
cargo test -p trimasel-overlay --test integration -- --exact phrases::browser_check_sends_literal_phrases_and_editing_keys_in_order
```

| 送り先 | 版 | ASCII、かな、漢字 | 😀、𠮷 | 編集キー | 見つかった制約 | 状態 |
|---|---|---|---|---|---|---|
| メモ帳 | 11.2609.11.0 | 一致 | 一致 | 左右の矢印とEnter、Backspace | トリガーを離してから500ミリ秒待機 | 一部確認 |
| Chromium 系ブラウザー（Chrome または Edge） | Edge 160.0.4443.35 | 一致 | 一致 | 左右の矢印とBackspace | 2つの欄がWindowsの同じコントロールを使う | 一部確認 |
| Firefox | | | | | | 未検証 |
| Discord（デスクトップアプリ） | | | | | | 未検証 |
| VRChat（VR でのチャットボックスとワールド内の入力欄） | | | | | | 未検証 |
| 管理者として動くウィンドウ（UIPI） | Windows 11 ビルド26320.9877の標準編集欄 | 届かず | 届かず | 左矢印、Backspace、Enterも届かず | 再送後も欄は変わらず | 一部確認 |

SteamVR を通した表の検証は全行とも未完了です。VRChat などの主要な送り先が `KEYEVENTF_UNICODE` の入力を受け付けない場合は、D7（クリップボードを使う代替手段を持たない）を見直す材料として、この表に記録します。

### 標準EDITの文字数制限（2026-12-31）

標準の Unicode 版 EDIT では送信前に[文字数の上限](https://learn.microsoft.com/en-us/windows/win32/controls/em-getlimittext)を調べます。

現在の長さと選択範囲の位置も調べます。3つの問い合わせに使う時間は合わせて200ミリ秒です。

現在の長さから選択部分の長さを引き、送る文の長さを足します。末尾の NUL は数えません。入力欄の本文は読み取りません。

上限ぴったりなら送信します。上限を超える場合や値が取得できない場合、値が矛盾する場合は選択部分を置き換えません。

1行の文は全文が再送待ちになります。改行やタブを送った後は未送信の部分だけが残ります。空きを作ってから再送してください。

確認後に別の編集が入ると、送信時の空きが変わることがあります。

`edit_limit` 試験ではIMEを切り離した複数行のUnicode版EDITを使います。文字数の基準はUTF-16のコード単位です。[EM_SETLIMITTEXT](https://learn.microsoft.com/en-us/windows/win32/controls/em-limittext)で上限を指定します。

確定ごとに全文とカーソル位置を照合します。Windows 11のビルド26320.9877で2回試し、上限ぴったりの6例は毎回一致しました。

選択範囲を置き換えると、その分の空きができます。絵文字の `U+1F600` は2単位を使います。

上限を超える8例は送信先の照合ありとなしで試します。合格の条件は本文と選択範囲が変わらないことです。文自体が上限を超えなければ、欄を空にして再送します。

`edit_limit_live` では1行の文と改行後の文、タブに続く文で再送の通知を確認します。変換エンジンと VR コントローラーだけを模擬します。

同じ試験で、再送した文が途中まで入った場合も確認します。`x😀y` の絵文字を選び、`ab\t文𠮷\r\n😀` を確定します。`\t` はタブ、`\r\n` は改行です。

上限を11に増やします。片手で「再送」か「破棄」を押したまま、もう一方の手で再送します。通知に残るのは最後の絵文字だけです。

絵文字が入るように上限を12に増やしてから、押していたボタンを離します。どちらも押し直すまで操作は無効です。左右を入れ替えて同じ手順を試します。

上限とカーソルの位置は UTF-16 の単位数で表します。再送の間は本文と選択範囲を設定し直しません。表の末尾では「再送」と「破棄」を押し直した場合を別々に示します。

| 操作 | 上限 | 入力欄の本文 | 再送待ち | カーソルの位置 |
|---|---|---|---|---|
| 確定 | 7 | `xab\ty` | `文𠮷\r\n😀` | 4 |
| 上限を変えずに再送 | 7 | `xab\ty` | `文𠮷\r\n😀` | 4 |
| もう一方の手で再送 | 11 | `xab\t文𠮷\r\ny` | `😀` | 9 |
| 押していたボタンを離す | 12 | `xab\t文𠮷\r\ny` | `😀` | 9 |
| 「再送」を押し直す | 12 | `xab\t文𠮷\r\n😀y` | なし | 11 |
| 「破棄」を押し直す | 12 | `xab\t文𠮷\r\ny` | なし | 9 |

どちらのボタンも押し直すと通知が消えることを確認します。

`edit_limit` では送信側を別のプロセスで起動し、3通りの選択範囲を試します。開始位置が65,537の例と選択範囲が65,538単位に及ぶ例も対象です。

空きが1単位足りないときの合格条件は、本文と選択範囲が変わらないことです。選択し直さずに上限だけを1単位増やします。続いて「文𠮷」を再送し、全文とカーソル位置を照合します。

空きが十分でも、上限や本文の長さ、選択範囲が分からないときは置き換えを止めます。`edit_limit` では `a😀b` の絵文字を選び、入力欄の応答を1つずつ変えます。

文字数の上限を尋ねると0を返す場合と、本文の長さを尋ねると -1 を返す場合を試します。選択範囲は待ち時間を過ぎてから返すようにします。

選択範囲を調べる [EM_GETSEL](https://learn.microsoft.com/en-us/windows/win32/controls/em-getsel) は開始位置と終了位置を返します。どちらも65,535以下なら、両方の位置をまとめて表した戻り値とも照合します。

照合の試験では位置を返さずに -1 を返す場合と、終了位置が食い違う場合を試します。位置が65,535を超えるときは、従来どおり個別に受け取った位置を使います。

5通りとも合格の条件は、入力欄に置き換えの要求が届かず、本文と選択範囲が保たれることです。応答を元に戻して「文𠮷」を再送すると、同じ欄に `a文𠮷b` が入ります。カーソルは `b` の直前に移ります。

開始位置と終了位置、戻り値が全て0なら、カーソルが先頭にあるときと区別できません。この応答は受け付けます。先頭に文字を挿入できることも確かめます。

#### 上限の確認を導入する前の結果

上限を超える試験では複数行のEDITにフォーカスを合わせます。[EM_REPLACESEL](https://learn.microsoft.com/en-us/windows/win32/controls/em-replacesel)で送信し、UTF-16の値を直接読み取りました。

表の5例は通常の送信と送信先を照合した場合の両方で成功を返しました。選択範囲は先頭を0とし、終点を含みません。

| 元の文 | 選択範囲 | 送った文字 | 上限 | 読み取った内容 |
|---|---|---|---|---|
| `abc` | 3–3 | `XY` | 4 | `abcX` |
| `abc` | 3–3 | `XY` | 3 | `abc` |
| `abc` | 1–2 | `U+1F600` | 3 | `abc` |
| `abc` | 1–2 | `文𠮷` | 4 | `a文c` |
| `abc` | 1–2 | `文𠮷` | 2 | `ac` |

最後の例では`WM_SETTEXT` で上限を超える文をあらかじめ入れました。選択した文字だけが消えています。

別のPython試験で同じメッセージを直接送ったときは、上限3の置換で `D83D`、上限4の置換で `D842` が対の後半を欠いたまま残りました。Rustの試験で直接送ったときの結果は表と一致しました。差が生じた理由は不明です。

この結果は試験用の欄に限ります。SteamVRを経由した送信と、Rich Editやブラウザーの入力欄での挙動はこの試験では未検証です。

### 管理者権限のウィンドウを使ったデスクトップ試験（2026-12-28）

Windows 11 ビルド26320.9877で、`3241028`の汎用モードの送出処理を通常権限で実行しました。別のプロセスで書き込み可能な標準編集欄を作り、本文を`seed`、カーソル位置を末尾の4に設定しました。`abc日本語😀𠮷`を送る前とHomeを押す前に、前面のウィンドウとプロセス、フォーカス先を照合しました。受信側でメッセージを処理した後に本文と選択範囲を読み戻しました。各条件で1回ずつ試しました。

| 受信側の権限 | 文字の送信結果 | Homeの送信結果 | 最終的な本文 | カーソル位置 |
|---|---|---|---|---|
| 通常 | 受理 | 受理 | `seedabc日本語😀𠮷` | 0 |
| 管理者 | 拒否、OSエラー5、送信済み0バイト | SendInputが受理 | `seed` | 4 |

前面のウィンドウとクリップボードのシーケンス番号は変わりませんでした。キーを受理してもカーソルが動くとは限りません。エラーコードだけで失敗の原因は特定できません。キーボードは日本語配列（0411）です。この試験ではIMEの状態を記録せず、SteamVRも使いませんでした。

### 権限の違う入力欄でHome直後に文字を送る試験（2026-12-30）

Windows 11 ビルド26320.9877で、通常権限のプロセスから`6e5fdd9`の汎用モードの送信処理を呼び出しました。別プロセスに書き込み可能な複数行の標準編集欄（EDIT）を用意し、IMEを切り離しました。初期の本文は`seed`で、カーソル位置は末尾の4です。`abc日本語😀𠮷`の送信を試みて350ミリ秒待ち、Homeと`X😀`を間隔を空けずに送りました。毎回、送信前に前面のウィンドウとプロセス、フォーカス先を照合しました。送信処理を個別に呼び出す試験のため、途中で失敗しても3回とも実行しました。

| 受信側の権限 | 最初の文字列 | Home | `X😀` | 最終的な本文 | カーソル位置（UTF-16） |
|---|---|---|---|---|---|
| 通常 | 成功 | 成功 | 成功 | `X😀seedabc日本語😀𠮷` | 3 |
| 管理者 | 拒否 | 拒否 | 拒否 | `seed` | 4 |

拒否された3回ともOSエラー5で、送信済みは0バイトでした。2026-12-28の試験と異なり、Homeの送信処理自体がエラーを返しました。どのWindows APIで失敗したかと、その原因は特定していません。日本語キーボード配列（0411）で各条件を1回ずつ試し、どちらもクリップボードの変更番号は変わりませんでした。この試験では再送待ちの処理やSteamVR経由の操作を確認していません。

同じデスクトップで`e60950f`の試験用コピーに記録処理を加え、各条件を1回ずつ再現しました。選択範囲の取得と文字の挿入の直前にスレッドのエラー番号を毎回0に戻し、どの呼び出しが失敗したかを記録しました。管理者権限の欄では、2回の文字挿入（`EM_REPLACESEL`）とHomeを送る前の選択範囲の取得（`EM_GETSEL`）で`SendMessageTimeoutW`が0を返し、エラー番号は5でした。Homeの処理は`SendInput`を呼ぶ前に止まりました。通常権限の欄では選択範囲を取得でき、`SendInput`が呼ばれました。最終的な本文とカーソル位置は表のとおりです。この追試で失敗箇所を確認しましたが、拒否の原因は特定していません。

### 権限の異なる入力欄へのSteamVR経由の送信（2026-12-30）

TRIMASELの`8c4d1ea`を通常の権限で起動し、汎用モードを使いました。Windows 11のビルドは26320.9877、SteamVRのビルドは27305959です。

送信先には通常の権限と管理者権限で動く試験用のアプリを使いました。Windows標準の複数行の編集欄（`EDIT`）に`seed`を入れ、末尾にカーソルを置きました。

書き込みを許可した状態で日本語配列（0411）を使い、入力欄からIMEを切り離しました。ヘッドセットと左右のコントローラーは仮想機器です。

`abcかな漢字😀𠮷`と`z`を定型文に登録しました。1操作ずつ左右の手を交替し、最初に使う手を入れ替えて各条件を2回試しました。

試験開始時とボタンを押す直前、離してから500ミリ秒後に、送信先のアプリで全文と選択範囲を照合しました。

通常権限の欄には両方の定型文が1回ずつ入りました。UTF-16で数えたカーソル位置は最初が4、入力後は順に15と16です。各回6操作で13回の照合がすべて一致しました。

管理者権限の欄に最初の定型文を送り、再送も試しました。本文は`seed`のままです。カーソル位置は4から動きませんでした。

再送後も通知には最初の定型文が残り、破棄するとキーボードに戻りました。2つ目の定型文を選んだときに通知に出たのは`z`だけです。破棄すると通知が消えました。

各回9操作で19回の照合がすべて一致しました。

管理者権限の欄で編集キーを別に試しました。左矢印、Backspace、Enterのどれを押しても「キーを送れませんでした」と表示されました。

通知内のボタンは「閉じる」だけで、押すとキーボードに戻りました。6操作で13回照合し、毎回本文は`seed`、カーソル位置は4でした。

どちらの権限でもクリップボードの更新番号は変わりませんでした。

確認したのはキーボードの反応と入力欄の本文です。このSteamVR試験ではWindows側で失敗した処理を特定していません。ほかの管理者権限のアプリは未検証です。

### デスクトップでのブラウザー試験（2026-12-28）

Windows 11 ビルド26320.9877で、Microsoft Edge 160.0.4443.35の新しいプロファイルを使って上のローカルページを開きました。文字と編集キーは`a928ea9`の汎用モードの送出処理から渡しました。Windows UI Automationでフォーカスを移し、両方の欄を読み戻しました。各操作の前後でフォーカスを確認し、送信ごとに350ミリ秒待ちました。キーボードは日本語配列（0411）で、クリップボードのシーケンス番号は変わりませんでした。

| 操作 | A | B |
|---|---|---|
| 開始時 | 空 | 空 |
| Aで入力と編集 | `かな漢字abc` | 空 |
| Bに移動して編集 | `かな漢字abc` | `xz` |
| Aに戻って追記 | `かな漢字abc😀𠮷` | `xz` |

Edgeでは毎回両方の欄が一致し、意図しないフォーカス移動もありませんでした。送信先のIMEの状態は取得できませんでした。字形の表示と間隔を空けない連続入力は未検証です。Firefox 161.0.1は初回画面で同意を求められたため、同意も文字送信もせずに終了しました。同意済みの試験用プロファイルで再確認が必要です。2026-12-28のブラウザー試験ではSteamVRを使っていません。

### SteamVR経由のEdge入力試験（2026-12-30）

Windows 11 ビルド26320.9877でTRIMASELの`820b8c3`と`78bb3b9`を汎用モードで使いました。SteamVRはビルド27305959、Microsoft Edgeは160.0.4443.35です。

各試験で新しいプロファイルを用意し、上の試験ページをローカルで開きました。キーボードは日本語配列（0411）です。送信先の入力欄からIMEの状態を直接取得することはできませんでした。

#### 選んだ欄に入力する場合

デスクトップでは`820b8c3`で送出処理を直接呼び、HomeとEndも含めて試験ページの手順に従いました。呼び出すたびに350ミリ秒待ちました。

最後まで実行した3回とも両欄の値は上の表と一致しました。2回目のA欄の画像には`😀`と`𠮷`の字形がどちらも写っています。

`78bb3b9`では同じ10回の呼び出しを入力先ごとにA、B、Aの3回に分けて試しました。同じ欄へ送る間に待ち時間は設けていません。

各回の最後に350ミリ秒待って両欄の値と入力先、カーソル位置を照合し、3回とも一致しました。続けて送っている途中の値は照合していません。

SteamVRの試験には仮想のヘッドセットと左右のコントローラーを使いました。[定型文の一覧](user-guide.md#追加する)に下の文字列を1件ずつ登録します。オーバーレイにHomeとEndはないため、左右の矢印で同じ位置に移ります。

1. Aに`ac`を入力し、左矢印を押して`b`を挿入します。次に左矢印を2回押し、先頭に`かな漢字`を入れます。

2. Bに`xy`を入力し、Backspaceで`y`を消してから`z`を追加します。

3. Aに戻り、右矢印を3回押して`😀𠮷`を入れます。

定型文は一覧を開き、文を選び、「入力する」を押すまでに1件あたり3回操作しました。定型文6件の18回に矢印の6回とBackspaceの1回を加えると計25回です。

トリガーを離すたびに500ミリ秒待ちました。Windows UI Automationで両方の欄の全文と入力先、カーソル位置を照合しました。

開始時に1回、トリガーを離した後に25回、欄を切り替えた後に2回照合しました。`820b8c3`で2回、`78bb3b9`で1回試し、いずれも28回すべてが一致しました。

最後の値はAが`かな漢字abc😀𠮷`でBが`xz`です。クリップボードのシーケンス番号は変わりませんでした。SteamVRで間隔を空けない入力と実物のコントローラーの追跡は未検証です。

デスクトップの3回目とSteamVRで上の手順を試した2回目と3回目に、WindowsのIME表示を確認しました。開始時とBに移ったとき、Aに戻ったとき、最後の入力後のいずれも表示は「A」でした。

#### 定型文を入力する前に欄を切り替えた場合

AとBはWindowsの同じコントロールとスレッドを使っていました。汎用モードではこの組み合わせで定型文の入力先を見分けます。

SteamVRの別の試験でAにカーソルを置いて定型文を選ぶと、次の3例ともAは空のままでした。フリック入力を加える前後で結果は同じです。

| Aで定型文を選んだ後の操作 | 操作前のB | 操作後のB |
|---|---|---|
| Bに移って「閉じる」を押す | 空 | 空 |
| Bに移って`ac`の「入力する」を押す | 空 | `ac` |
| `b`の「入力する」を押したままBに移って離す | `ac` | `acb` |

最後の例でトリガーを離す直前のBは`ac`でした。欄を切り替えても入力は取り消されませんでした。

フリック入力を加える前後で取り消しも試しました。左のトリガーで「入力する」を押したままAからBへ移り、別の操作で右のトリガーを使ってBからAへ移りました。

どちらも押している手でキーボードの外を指し、ボタンの強調表示が消えてからトリガーを離すと両欄は空のままでした。

確認画面を閉じて`ac`を選び直し、「入力する」を押すとAに1回だけ入りました。

### SteamVR経由のメモ帳入力試験（2026-12-30）

TRIMASELの汎用モードでメモ帳に2行入力できました。TRIMASELは`ed63e27`、メモ帳は11.2609.11.0です。Windows 11のビルド26320.9877とSteamVRのビルド27305959を使いました。

ヘッドセットと左右のコントローラーは仮想機器です。キーボードは日本語配列（0411）です。

タスクバーのIME表示を各試験で4回確認し、すべて`A`でした。編集欄からはIMEの状態を直接取得できませんでした。

[定型文の一覧](user-guide.md#追加する)に下の文字列を6件登録します。空の文書で左右の手を交互に使い、最初に使う手を入れ替えてもう一度試します。

1. `ac`を入力し、左矢印を押して`b`を挿入します。左矢印を2回押して`かな漢字`を入れます。

2. 右矢印を3回押して`😀𠮷`を入れます。左矢印で2文字の間に移り、右矢印で末尾に戻ります。

3. Enterで改行して`xy`を入れます。Backspaceで`y`を消してから`z`を入れます。

1回の試験で定型文の操作が18回、編集キーの操作が10回です。入力先と全文、選択範囲の両端を開始時に照合しました。その後はトリガーを離すたびに500ミリ秒待って照合しました。

2回とも29回の照合がすべて一致し、クリップボードの変更番号も変わりませんでした。1行目は`かな漢字abc😀𠮷`、2行目は`xz`です。

改行をLFの1文字に揃えると、入力後のカーソルは2回とも先頭からUTF-16で14単位の位置にありました。メモ帳の1行目の画像で`😀`と`𠮷`の字形も確認しました。

SteamVR経由で間隔を空けずに入力した場合と実物のコントローラーの追跡は未検証です。

### メモ帳への送出試験（2026-12-28）

Windows 11 ビルド 26320.9877 の従来版メモ帳 10.0.26100.6 で、Win32 の EDIT 入力欄を使いました。SteamVR は起動していません。前面のウィンドウとフォーカス先を確認し、試験用の空の文書に各例を送りました。`WM_GETTEXT` で読み戻した値を UTF-16 単位で照合しました。キーボード配列と IME の状態は記録していません。

`SendInput` で送った `abcかな漢字` と `😀𠮷` は一致しました。Backspace で末尾の漢字を削除できました。長文の試験では `a😀𠮷日本語` を64回繰り返し、一度に送ります。早い段階で読み戻すと先頭の一部だけが届いていました。再試験では全512単位の一致を確認しました。送出成功だけでは到達を判定できません。全文が届いてから文書を空にし、次の例を試します。

全文が一致した後の再読み取りは時間切れになりました。次の試験の開始時に全文が残っていることを確認しました。別途 `EM_REPLACESEL` を試すと3例とも一致し、クリップボードのシーケンス番号も変わりませんでした。製品の送出方式は変更していません。別の版のメモ帳での既知の制約は残ります。

### パッケージ版のメモ帳（2026-12-28）

同じ Windows ビルドで、パッケージ版のメモ帳 11.2609.11.0 もデスクトップから試しました。別の空の文書を開き、各例を送る前に入力欄のフォーカスを確認しました。上の3例について、先に `EM_REPLACESEL` を試しました。文書を空にしてから TRIMASEL の `SendInput` で送りました。

両方式とも3例すべてで UTF-16 の値が一致しました。英字とかなと漢字を含む短文では、どちらも Backspace で末尾の漢字を削除できました。長文は選択範囲の置換では初回、キー入力では33回目の読み取りで全文が一致しました。クリップボードのシーケンス番号は変わりませんでした。SteamVR を使わずに1回試した結果です。VR 経由の送出を確認するまで既知の制約は残します。

### 2026-12-28の判断セット621の検証

Windows 11 ビルド26320.9877で、製品の送出処理から「a😀𠮷日本語」を64回繰り返した文（UTF-16で512単位）を送りました。標準のWin32 EDITとパッケージ版メモ帳11.2609.11.0（RichEditD2DPT）の両方で20回連続して全文が一致しました。毎回、送る前に欄を消去して空であることを確認します。EDITではキーイベントを処理する前にカーソル位置も確認します。メモ帳では前面のプロセスと試験文書、フォーカス先を照合し、読み戻したUTF-16の値を直接比較します。どちらもクリップボードのシーケンス番号は変わりませんでした。ほかのアプリや別の版のメモ帳は未検証です。

### パッケージ版メモ帳で確定文の間に編集キーを送った場合（2026-12-28）

Windows 11 ビルド26320.9877のメモ帳11.2609.11.0（RichEditD2DPT）では、編集キーの後に送った文字の位置がずれたり、その文字が消えたりしました。`b8ca783`の送出処理をリリース設定でビルドし、SteamVRを介さずに実行しました。人が操作した場合の発生頻度は測っていません。

空の試験文書に`emit_text`で`ab`を送り、`emit_control`で編集キーを1回送った後、`emit_text`で`X`を送ります。送るたびに前面のプロセスと文書、フォーカス先を照合します。最後の送信から500ミリ秒後に本文を読み戻し、毎回欄を空にします。編集キーの直後に待ち時間を設けない試験を各10回、500ミリ秒待つ試験を各2回行いました。表の`LF`は改行を表し、CRLFとCRも同じ扱いです。

| キー | 期待した本文 | 待ち時間なし（各10回とも） | 待ち時間あり（各2回とも） |
|---|---|---|---|
| Enter | `ab LF X` | `abX LF` | `ab LF X` |
| 左矢印 | `aXb` | `abX` | `aXb` |
| Backspace | `aX` | `ab` | `aX` |

確定文は`EM_REPLACESEL`で同期的に渡します。間に挟む`SendInput`はキーを入力キューに入れ、アプリが処理する前に戻る場合があります。結果はこの処理順のずれと整合します。500ミリ秒は比較用の条件で、解決を保証する値ではありません。上の文字だけの試験ではこの問題を検出できません。

### 判断セット628

文字を直接渡す欄では、Enter、左矢印、Backspaceの送出前にフォーカス先のウィンドウとスレッド、選択範囲を記録します。`EM_GETSEL`で位置だけを調べ、本文は読みません。次のキーや空でない文字列を送る前に、同じ欄で選択が解けていることを確かめます。Enterなら元の選択範囲の先頭より後ろに進み、左矢印とBackspaceなら手前に戻るか、選択範囲の先頭に移るのが条件です。最長200ミリ秒待ち、条件を満たせばすぐに送ります。

欄の切り替わりや照会の失敗、文頭で左矢印を押した場合など、移動を確認できないときは次の入力を止めます。別の操作でカーソルが同じ方向に動く場合もあるため、再送前に欄を確認してください。たとえば確定文が`ab\nX`なら、Enterの送出前に止まると`\nX`が残ります。送出後なら`X`だけを再送待ちにします。単独のキー操作は再送待ちにしません。

Windows 11 ビルド26320.9877でリリース設定のビルドを使いました。パッケージ版メモ帳11.2609.11.0と標準の複数行EDITの両方で、キーごとに20回連続で期待した本文と一致しました。各回とも`ab`、編集キー、`X`の呼び出しの間に待ち時間を入れていません。EDITの試験ではウィンドウが入力を処理する間に、別スレッドから送信します。空のEDITで左矢印を押した場合は、想定どおり`X`を送りませんでした。

SteamVRと仮想コントローラー2本を使った別の試験では、試験用EDITが前面にないためキーを送る前に止めました。

### 標準EDITでほかのキーに続けて文字を送った結果（2026-12-29）

Windows 11 ビルド26320.9877で、`dce7a0f`の送出処理をデバッグ設定でビルドしました（Rust 1.100.1）。各回とも複数行の標準EDITに`ab`を入れ、選択範囲を表の位置に設定しました。ウィンドウがメッセージを処理する間に、別スレッドからキーと`X`を順に送りました。`X`の送出後に少なくとも50ミリ秒待ち、全文とカーソル位置を確認しました。

表には本文と最終カーソル位置を示します。各条件で20回とも同じ結果でした。待ち時間はキーと`X`の送出の間に指定した値です。`\t`はタブを表します。

| キー | 選択範囲の初期値 | 待ち時間なし | 50ミリ秒待機（期待する順序） |
|---|---|---|---|
| Home | 2–2 | `abX`、0 | `Xab`、1 |
| End | 0–0 | `Xab`、3 | `abX`、3 |
| 右矢印 | 0–0 | `Xab`、2 | `aXb`、2 |
| Tab | 0–0 | `X\tab`、2 | `\tXab`、2 |
| Delete | 0–0 | `Xb`、1 | `Xb`、1 |
| 左矢印 | 2–2 | `aXb`、2 | `aXb`、2 |

選択範囲が空だと、Deleteと文字の挿入は順序が逆でも同じ結果になり得ます。そこで`a`を選択してから（位置0～1）Deleteを押す追試を行いました。待ち時間なしでは20回中18回で`X`だけが残り、期待した`Xb`になったのは2回でした。先に`X`が選択範囲を置き換えると、Deleteの対象は`b`になります。50ミリ秒待つと20回とも`Xb`が残りました。カーソル位置は全回とも1でした。

待ち時間は比較用の条件で、処理順を保証するものではありません。メモ帳とSteamVR経由の操作はこの試験では未検証です。

### 判断セット657

Home、End、右矢印、Tab、Deleteも同じく最長200ミリ秒で処理を確認します。Homeでは元の選択範囲より前への移動か、先頭での選択解除を確認します。Endと右矢印では元の範囲より後ろへの移動か、末尾での選択解除を確認します。Tabでは元の先頭より後ろに進むことが条件です。Deleteでは元の先頭にカーソルがあり、本文が短くなったことを確認します。編集キーの処理を確かめるときに `WM_GETTEXTLENGTH` で長さを調べるのは Delete だけです。本文は取得しません。

試験では`ab`に対して各キーと`X`を間隔なしで送ります。末尾からHomeなら`Xab`、先頭からEndなら`abX`、先頭から右矢印なら`aXb`、先頭からTabなら`\tXab`になることを確認します。Deleteでは先頭に置いた場合と`a`を選択した場合の両方で`Xb`になることを確認します。

Tabで別の欄に移った場合など、フォーカスが変わると次の入力を止めます。キーの送出後に処理を確認できないときは、未送信の文字から再送します。たとえば`ab\tX`のTabを送った後なら、残るのは`X`だけです。同じ欄で別の操作が起きた場合は、キーの処理と見分けられないことがあります。

Windows 11 ビルド26320.9877で標準の複数行EDIT（デバッグビルド）とメモ帳11.2609.11.0（リリースビルド）を試し、どちらも6例各20回で本文とカーソル位置が一致しました。文頭のHomeと文末のEnd、右矢印、Deleteでは`X`を送りませんでした。2文字の間に移動して`X`だけを再送すると本文は`aXb`、カーソル位置は2になりました。この4例は標準EDITで各1回、メモ帳で各20回試しました。いずれもSteamVRを介さずに送出処理を直接呼び出しました。

### メモ帳の文頭で編集した結果（2026-12-29）

Windows 11 ビルド26320.9877のパッケージ版メモ帳11.2609.11.0（`RichEditD2DPT`）で、`7ebecb1`のリリースビルドの送出処理を使いました。試験文書は空か、`ab`が入った状態から始めます。選択範囲の始点と終点がともに0であることを確認し、編集キーと`X`を間隔なしで送ります。各組み合わせで20回ずつ、送出結果と本文、カーソル位置を確認しました。

- 左矢印とBackspaceでは計80回とも本文が変わらず、カーソル位置は0のままでした。`X`の送出量は0バイトでした。
- Enterでは計40回とも改行に続いて`X`が入りました。改行をLFにそろえると本文は`\nX`または`\nXab`で、メモ帳が返したカーソル位置はどちらも2でした。

同じ版のWindowsとメモ帳で、`4a4d558`のリリースビルドを使って再送も試しました。文頭で左矢印またはBackspaceを押した後、最初の`X`の送出量が0バイトで本文とカーソル位置が変わらないことを確認しました。その後、同じ送出処理で`X`だけを再送しました。

各行でキーごとに20回ずつ結果が一致しました。計120回とも再送後の選択範囲は空でした。

| 最初の本文 | 再送前のカーソル位置 | 最後の本文 | 最後のカーソル位置 |
|---|---|---|---|
| 空欄 | 0 | `X` | 1 |
| `ab` | 0 | `Xab` | 1 |
| `ab` | 1 | `aXb` | 2 |

再送前にカーソルを2文字の間に移すと、左矢印やBackspaceが繰り返された場合に本文の違いで見分けられます。どちらの試験も再送ボタンの操作とSteamVR経由の入力は対象外です。

### 英字2文字の間に左矢印で移動した場合（判断セット642）

`abcd`のうち`bc`を位置1から3まで選択します。左矢印で選択が解除されても、`b`と`c`の間（位置2）では編集の完了を確認できません。その位置にとどまると、後続の`X`は再送待ちになります。再送前にカーソル位置を確認してください。再送時に左矢印は繰り返しません。

Windows 11 ビルド26320.9877の標準の複数行EDITで、`b592c68`のデバッグ版の送出処理を使い、左矢印と`X`を間隔なしで送りました。20回ともカーソル位置は2、本文は`abcd`のままで、`X`の送出量は0バイトでした。うち3回はWindowsのエラー1460（タイムアウト）が返りました。再送画面の操作は試験の対象外です。

### メモ帳で英字2文字を選択した結果（2026-12-29）

Windows 11 ビルド26320.9877のパッケージ版メモ帳11.2609.11.0（`RichEditD2DPT`）では、左矢印の後に20回とも`b`の前に`X`が入りました。前述の標準EDITでは`X`は未送信でした。どちらも最後のカーソル位置は2なので、位置とあわせて本文も確認してください。

`34135d0`のリリースビルドの送出処理で、空の試験文書に`abcd`を送ります。`EM_SETSEL`で`bc`を選択し、`EM_GETSEL`で始点が1、終点が3であることを確かめます。編集キーと`X`を間隔なしで送った後に本文と選択範囲を読み戻し、文書を空にします。

各行で20回連続して結果が一致し、選択範囲は毎回空でした。表では改行を`\n`で表し、カーソル位置は先頭を0として数えます。

| Xの直前のキー | 最後の本文 | 最後のカーソル位置 |
|---|---|---|
| Left | `aXbcd` | 2 |
| Enter | `a\nXd` | 3 |
| Backspace | `aXd` | 2 |

### メモ帳で補助平面の文字を編集した結果（2026-12-29）

Windows 11 ビルド26320.9877で、`a1d5c8f`の送出処理をリリース設定でビルドし、パッケージ版メモ帳11.2609.11.0（`RichEditD2DPT`）に送りました。空の試験文書に最初の文字列、編集キー、`X`を間隔を空けずに送ります。最後の送出後に`WM_GETTEXT`で本文を、`EM_GETSEL`で選択範囲を読み戻し、毎回文書を空にします。9通りすべてで20回連続して本文が一致し、選択範囲は毎回空でした。

| 最初の文字列 | Enterの後にX | 左矢印の後にX | Backspaceの後にX |
|---|---|---|---|
| `ab` | `ab\r\nX` (4) | `aXb` (2) | `aX` (2) |
| `a😀` | `a😀\r\nX` (5) | `aX😀` (2) | `aX` (2) |
| `a𠮷` | `a𠮷\r\nX` (5) | `aX𠮷` (2) | `aX` (2) |

括弧内は先頭を0としたカーソル位置です。本文は改行の表現をそろえて比較しました。Enterの後に読み戻した本文のUTF-16単位数は、カーソル位置より1大きくなりました。この版のメモ帳で下2行のEnterの結果を判定するときは、標準EDITの値6を使わないでください。D7とSteamVR経由の操作はこの試験の対象外です。

### SteamVR経由の編集キー（2026-12-28）

Windows 11 ビルド26320.9877のパッケージ版メモ帳11.2609.11.0（RichEditD2DPT）で、15回すべての本文が期待どおりでした。`0793361`をリリース設定でビルドし、英字を直接入力する状態で仮想ヘッドセットと仮想コントローラー2本を使いました。準備中に前面のプロセスまたは文書が一致せず、入力前に止めた2回は集計に含めていません。

試験側で毎回、本文を`ab`にしてカーソルを末尾に置きました。左右のレーザーが狙ったキーに当たることを確認し、左のトリガーで編集キーを押してから右のトリガーで`x`を押しました。それぞれ100ミリ秒押し、右を離した450ミリ秒後に本文を読み戻しました。改行はLFに揃えました。

| 左のトリガー | 期待した本文 | 一致した回数 |
|---|---|---|
| Enter | `ab`、改行、`x` | 5/5 |
| 左矢印 | `axb` | 5/5 |
| Backspace | `ax` | 5/5 |

この結果は自動操作での値です。装着して手で入力した場合の発生頻度は未測定です。上記の送信処理を間隔なしで呼び出す試験とは操作の間隔が異なります。

### SteamVR経由で英字2文字を選択した結果（2026-12-29）

15回とも、前述の直接送出で大文字の`X`が入った位置に小文字の`x`が入りました。入力前に中止した準備段階の2回は集計から除きました。Windows 11 ビルド26320.9877のパッケージ版メモ帳11.2609.11.0（`RichEditD2DPT`）を使いました。`94b5600`をリリース設定でビルドし、英字を直接入力する状態で仮想ヘッドセットと仮想コントローラー2本を使いました。

毎回、本文を`abcd`にして位置1から3までの`bc`が選択されていることを確認します。左右のレーザーが狙ったキーに当たることを確かめ、左のトリガーで編集キーを押してから右のトリガーで`x`を押します。各トリガーを100ミリ秒押し、右を離した450ミリ秒後に本文と選択範囲を読み戻します。

表では改行を`\n`で表し、カーソル位置は先頭を0として数えます。選択範囲は毎回空でした。

| 編集キー | 最後の本文 | 最後のカーソル位置 | 一致した回数 |
|---|---|---|---|
| Enter | `a\nxd` | 3 | 5/5 |
| 左矢印 | `axbcd` | 2 | 5/5 |
| Backspace | `axd` | 2 | 5/5 |

対象はメモ帳で英字を選択した場合です。実際のコントローラーの追跡精度や手入力での誤りの頻度は未測定です。

## 7. 依存

新しいクレートは追加していません。既存の`windows-sys` 0.61.2（公開日2025-10-06、MIT OR Apache-2.0）の`Win32_UI_Controls`を試験に加えて製品でも有効にしました。Windows専用のオーバーレイ試験でも同じバージョンを使います。`Cargo.lock`の`trimasel-overlay`に依存先を追加し、バージョンは変更していません。
