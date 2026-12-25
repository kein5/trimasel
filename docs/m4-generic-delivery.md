# M4 Generic mode delivery: `SendInput` text emitter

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
2. Encodes the text as UTF-16. For every code unit it builds a key-down (`wVk = 0`, `wScan = code unit`, `KEYEVENTF_UNICODE`) followed by a key-up (the same plus `KEYEVENTF_KEYUP`). A character outside the Basic Multilingual Plane, such as 😀 (U+1F600), becomes high surrogate down, high surrogate up, low surrogate down, low surrogate up. The text is not normalized: combining marks and emoji sequences go out code unit by code unit.
3. Sends all records in one `SendInput` call. `time` and `dwExtraInfo` are 0.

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
- One `SendInput` call per `emit_*` call keeps one commit together: Microsoft Learn states that `SendInput` inserts the events serially and does not mix in other keyboard or mouse input.
- Control characters are refused because a line break inside text would reach the application as a Unicode character, not as an Enter key press, so an application that acts on the Enter key (for example to send a chat message) would not react. The keyboard sends `ControlKey::Enter` or `ControlKey::Tab` instead.

## 3. When delivery fails

- If `SendInput` inserts fewer events than it was given, `emit_*` returns `EmitError::Blocked { inserted, total, delivered_bytes, os_code }`. `inserted == 0` (`EmitError::nothing_delivered`) means the focused window received nothing.
- `delivered_bytes` is the length of the start of the text whose events were all inserted (0 for a control key), so the keyboard can keep the rest instead of losing it.
- If the insert stopped right after a key-down, the emitter sends the matching key-up once more on its own, so no key stays pressed in the target application.
- `os_code` is `GetLastError` after the short count. Microsoft Learn states that `SendInput` fails when UIPI blocks it, but that neither the return value nor `GetLastError` identifies UIPI as the cause. How Windows reports a window that runs as administrator is not verified yet; the compatibility matrix records it (Section 6).
- The overlay shows a notice for a `Blocked` result since 2026-12-09 (design Section 3.9). `EmitterSink` keeps the text after `delivered_bytes`, and the notice offers to send it again or to drop it. A blocked control key is not kept: the notice says the key was not sent, and the user presses it again. Not verified on Windows: the notice has run only against a scripted `TextEmitter`, because a Windows PC with SteamVR was not available.

## 4. What the emitter never does

- **No clipboard (D7)**: the crate calls no clipboard API. The live test checks that the clipboard sequence number does not change while it types.
- **No target restriction and no OSC (D13)**: input goes to whichever window has keyboard focus, without a SteamVR scene-process check, and TRIMASEL has no VRChat OSC output.
- **No focus change**: the emitter creates no window and calls only `SendInput`. The live test checks that the foreground window is the same before and after typing. Whether the SteamVR overlay itself keeps focus away from TRIMASEL (`WS_EX_NOACTIVATE`, Section 4.6) is checked with the M2 overlay.

## 5. Build and test

On any host:

```sh
cargo test -p trimasel-platform
```

These tests cover UTF-16 encoding (ASCII, kana, kanji, full-width characters), surrogate pairs (😀, 𠮷, a flag), combining sequences, key-down/key-up pairing, the virtual-key table, refused control characters, and short counts from a fake `SendInput` (zero, partial, partial inside a surrogate pair, a key left pressed, a failed release).

On Windows, `cargo test --workspace` also runs unit tests that compare the flag and virtual-key values with `windows-sys`, compare the scan codes with `MapVirtualKeyW` for your keyboard layout, and check the `INPUT` records. On Linux, `cargo clippy --workspace --all-targets --target x86_64-pc-windows-msvc -- -D warnings` type-checks the Windows code and tests without linking or running them.

The live test injects real keyboard input, so it runs only when you ask for it. Run it in a desktop session and leave the keyboard and mouse alone for a few seconds:

```bat
set TRIMASEL_TEST_SENDINPUT=1
cargo test -p trimasel-platform --test send_input_live -- --nocapture
```

It creates a multi-line edit window without a Windows IME context, types ASCII, kana, kanji, 😀, and 𠮷, presses every `ControlKey`, and compares the window text after each step. If Windows does not bring the window to the foreground, it prints `SKIPPED` without typing anything.

## 6. Compatibility matrix

On 2026-12-14, build `30fe6db` used the production emitter on Windows 11 x64 build 26320.9877 with SteamVR 2.19.7. The test string was `TRIMASEL かな漢字 😀𠮷`. Focus and the clipboard sequence number stayed unchanged. The keyboard layout and target IME state were not recorded. These desktop checks do not establish delivery from the VR overlay.

| Target | Version | ASCII, kana, kanji | 😀, 𠮷 | Editing keys | Limits found | Status |
|---|---|---|---|---|---|---|
| Win32 multiline edit | OS build above | Pass | Pass | Pass | IME context removed | Passed |
| Notepad | 11.2609.11.0 | Pass | Failed | — | Saved four U+FFFD characters instead of the pair | Failed |
| Edge Beta | 160.0.4443.13 | Pass | Pass | — | Local textarea only | Partial |
| Firefox | — | — | — | — | No controlled test window | Not verified |
| Discord (desktop app) | — | — | — | — | No controlled test window | Not verified |
| VRChat chatbox and in-world fields | 27327856 (installed on 2026-12-14) | — | — | — | No isolated session for a private test | Not verified |
| A window running as administrator (UIPI) | — | — | — | — | No controlled test window | Not verified |

On 2026-12-18, the foreground check stopped input to the Win32 edit, Notepad 11.2609.11.0 and Edge 160.0.4443.21 on the same Windows build. No text was sent. The results above are from 2026-12-14. SteamVR was reserved by another task, so overlay focus and VRChat delivery were not tested.

A dash denotes an untested case. Firefox, Discord and an elevated target still need controlled test windows. VRChat acceptance of `KEYEVENTF_UNICODE` remains unknown. Keep D7 in place pending a local test that cannot publish text.

## 7. Dependencies

No new crate. `windows-sys` 0.61.2 (released 2025-10-06, MIT OR Apache-2.0, pinned in M1) gains the `Win32_UI_Input_KeyboardAndMouse` feature for `SendInput`, and, for the live test only, `Win32_System_DataExchange`, `Win32_UI_Input_Ime`, and `Win32_UI_WindowsAndMessaging`. `Cargo.lock` is unchanged.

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
2. 文字列を UTF-16 に変換し、コード単位ごとに押下（`wVk = 0`、`wScan = コード単位`、`KEYEVENTF_UNICODE`）と、それに続く解放（同じ値に `KEYEVENTF_KEYUP` を加えたもの）を作ります。😀（U+1F600）のような基本多言語面の外の文字は、上位サロゲートの押下、上位サロゲートの解放、下位サロゲートの押下、下位サロゲートの解放の順になります。正規化はしません。結合文字や絵文字の連なりも、コード単位ごとにそのまま送ります。
3. すべてのレコードを1回の `SendInput` で送ります。`time` と `dwExtraInfo` は 0 です。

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
- `emit_*` の1回の呼び出しを1回の `SendInput` にまとめるため、1回の確定は途中で分かれません。Microsoft Learn によると、`SendInput` はイベントを順に挿入し、ほかのキーボードやマウスの入力を間に挟みません。
- 文字列の中の改行はアプリに Enter キーの押下ではなく Unicode の文字として届くため、Enter キーで動くアプリ（チャットの送信など）は反応しません。そのため制御文字は受け付けず、キーボード側が `ControlKey::Enter` や `ControlKey::Tab` を送ります。

## 3. 送出に失敗したとき

- `SendInput` が渡した数より少ないイベントしか挿入しなかった場合、`emit_*` は `EmitError::Blocked { inserted, total, delivered_bytes, os_code }` を返します。`inserted == 0`（`EmitError::nothing_delivered`）は、フォーカス中のウィンドウに何も届かなかったことを表します。
- `delivered_bytes` は、イベントがすべて挿入された先頭部分の長さ（バイト数。制御キーでは 0）です。キーボードは残りを捨てずに保持できます。
- 押下の直後で挿入が止まった場合は、対応する解放だけをもう一度送り、相手のアプリでキーが押されたままにならないようにします。
- `os_code` は件数が足りなかった直後の `GetLastError` です。Microsoft Learn には、UIPI に遮断されると `SendInput` は失敗するが、戻り値でも `GetLastError` でも原因が UIPI だとは分からない、とあります。管理者として動くウィンドウに対して Windows が実際にどう報告するかは未検証で、互換性検証表（6節）で記録します。
- 2026-12-09 以降、オーバーレイは `Blocked` のときに通知を表示します（設計書 3.9節）。`EmitterSink` が `delivered_bytes` より後ろの文字を保持し、通知で送り直すか捨てるかを選べます。遮断された制御キーは保持しません。通知はキーを送れなかったことを伝え、利用者がもう一度押します。Windows では未検証です。SteamVR が動く Windows の PC がなかったため、通知は台本どおりに動く `TextEmitter` でしか動かしていません。

## 4. 送出部が行わないこと

- **クリップボードを使わない（D7）**: このクレートはクリップボードの API を一切呼びません。実機試験では、入力の前後でクリップボードのシーケンス番号が変わらないことを確かめます。
- **送り先を制限せず、OSC も持たない（D13）**: 入力は、SteamVR のシーンのプロセスかどうかを確かめずに、キーボードフォーカスを持つウィンドウへ送ります。TRIMASEL に VRChat の OSC 送信はありません。
- **フォーカスを動かさない**: 送出部はウィンドウを作らず、`SendInput` だけを呼びます。実機試験では、入力の前後でフォアグラウンドのウィンドウが同じであることを確かめます。SteamVR オーバーレイそのものが TRIMASEL にフォーカスを移さないこと（`WS_EX_NOACTIVATE`、4.6節）は、M2 のオーバーレイで確認します。

## 5. ビルドと試験

どの OS でも:

```sh
cargo test -p trimasel-platform
```

この試験は、UTF-16 への変換（ASCII、かな、漢字、全角文字）、サロゲートペア（😀、𠮷、国旗）、結合文字の連なり、押下と解放の組、仮想キーの表、制御文字の拒否、偽の `SendInput` を使った件数不足（0件、一部、サロゲートペアの途中、押されたままのキー、解放の再送の失敗）を確かめます。

Windows では `cargo test --workspace` で次の単体試験も動きます。フラグと仮想キーの値を `windows-sys` と比べる試験、スキャンコードをお使いのキーボード配列での `MapVirtualKeyW` の結果と比べる試験、`INPUT` レコードの中身を確かめる試験です。Linux では、`cargo clippy --workspace --all-targets --target x86_64-pc-windows-msvc -- -D warnings` で Windows 向けのコードと試験の型検査ができます（リンクと実行はしません）。

実機試験は本物のキーボード入力を送るため、明示的に指定したときだけ動きます。デスクトップのセッションで実行し、数秒の間キーボードとマウスに触れないでください。

```bat
set TRIMASEL_TEST_SENDINPUT=1
cargo test -p trimasel-platform --test send_input_live -- --nocapture
```

試験は Windows の IME を切り離した複数行のエディットウィンドウを作り、ASCII、かな、漢字、😀、𠮷 を入力し、すべての `ControlKey` を押して、手順ごとにウィンドウの文字列を比べます。Windows がウィンドウをフォアグラウンドにしなかった場合は、何も入力せずに `SKIPPED` と表示します。

## 6. 互換性検証表

2026-12-14にWindows 11 x64（ビルド26320.9877）とSteamVR 2.19.7の環境で、`30fe6db`の汎用モードの送信処理を使って`TRIMASEL かな漢字 😀𠮷`を入力しました。フォーカスとクリップボードの連番に変化はありませんでした。キーボード配列と入力先のIMEの状態は記録していません。デスクトップでの試験のため、VRオーバーレイからの入力は未検証です。

| 送り先 | 版 | ASCII、かな、漢字 | 😀、𠮷 | 編集キー | 見つかった制約 | 状態 |
|---|---|---|---|---|---|---|
| Win32 複数行編集欄 | 上記のOS | 合格 | 合格 | 合格 | IMEを切り離して試験 | 合格 |
| メモ帳 | 11.2609.11.0 | 合格 | 不合格 | — | 末尾の2文字がU+FFFD 4個に変わって保存された | 不合格 |
| Edge Beta | 160.0.4443.13 | 合格 | 合格 | — | ローカルのテキストエリアのみ | 一部確認 |
| Firefox | — | — | — | — | 試験専用の入力先なし | 未検証 |
| Discord（デスクトップアプリ） | — | — | — | — | 試験専用の入力先なし | 未検証 |
| VRChatのチャットボックスとワールド内の入力欄 | 27327856（2026-12-14の導入版） | — | — | — | 他人に見えない試験環境を用意できず | 未検証 |
| 管理者として動くウィンドウ（UIPI） | — | — | — | — | 試験専用の入力先なし | 未検証 |

2026-12-18に同じWindowsビルドでWin32編集欄、メモ帳11.2609.11.0、Edge 160.0.4443.21を試しました。入力先が前面にあることを確認できず、文字は送っていません。表の実測値は2026-12-14のものです。SteamVRは別の作業用に予約されていたため、オーバーレイ操作時のフォーカスとVRChatへの入力は未検証です。

「—」は未試験です。Firefox、Discord、管理者権限のウィンドウは試験専用の入力先を用意して確認する必要があります。VRChatが`KEYEVENTF_UNICODE`を受け付けるかは未検証です。外部に投稿されない環境で確認するまでD7の方針を維持します。

## 7. 依存

新しいクレートは追加していません。M1 で固定した `windows-sys` 0.61.2（公開日 2025-10-06、MIT OR Apache-2.0）に、`SendInput` のための `Win32_UI_Input_KeyboardAndMouse` を加え、実機試験のためだけに `Win32_System_DataExchange`、`Win32_UI_Input_Ime`、`Win32_UI_WindowsAndMessaging` を加えました。`Cargo.lock` は変わりません。
