# Controller shortcuts for the VR keyboard

Proposal for review, 2026-12-13 · [日本語](#日本語)

**Make showing and hiding the keyboard the first action to bind.** Keep the wrist `あ` and the on-screen controls. They work without a spare button and let you recover from a missing binding. No shortcut in this proposal ships today. [Design §3](design.md) remains the baseline.

## 1. What to bind

Start with **left Index trackpad press** for visibility and **right trackpad press** for next candidate. Swap sides for right-hand access. These are opt-in examples. Ship all new actions unbound until tested. On Touch, an alternative for visibility is right A **only after** moving Jump elsewhere and checking all active profiles. Leave Vive Wands on the wrist control unless you free a button.

In the table, L and R mean a **press** on the respective Index pad. Rows that reuse a button are alternatives. For example, a writer can keep L for visibility and choose either next or commit on R. Do not stack two short actions on one input.

| Action | Suggested gesture | Who benefits and what happens |
|---|---|---|
| 1. `toggle_keyboard` | L short | Frequent chat. Open without aiming or hide like `閉じる ×`. Keep the Generic draft. Never send it. |
| 2. `next_candidate` | R short | Long text. Advance the focused segment by one eligible candidate on the displayed page, wrapping to the first. Keep segment movement on ← / →. |
| 3. `commit_composition` | R short instead of next | Long text. Commit the whole draft once without reaching for Enter. Never send an empty Enter, newline or field submission. |
| 4. `clear_composition` | R hold, dedicated | Rewriting a long draft. Discard only the Generic composition. Leave delivered text, pending delivery and learning intact. |
| 5. `toggle_private` | L hold, dedicated | Streaming or entering secrets. Switch before typing without opening the menu. Show the resulting state continuously. |
| 6. `toggle_word` | R short instead of next | Mixed Japanese and English. Apply `英 / あ` to the current word with the existing learning preference. No persistent language mode. |
| 7. `recenter` | L hold alongside L short for visibility | Reclining or out of reach. Reset the current placement without aiming at the missing keyboard. |
| 8. Either hand | R short instead of L, or both for visibility | One accessible hand. Bind the same action on either side independently of the wrist anchor. No eighth action. |

A dedicated hold replaces **all** other uses of that pad in TRIMASEL. Pair only visibility and recenter on the same press, using the same source for both. If the binding editor cannot represent that pair, use separate controls or leave recenter on screen. A two-hand chord would exclude one-handed use and could still fire both underlying game actions.

## 2. Conflicts to check before binding

Published controls as of 2026-12-13. Your active bindings may differ. [VRChat Input 2.0](https://docs.vrchat.com/docs/steamvr-input-20) allows changes by action set, including one-handed and menu contexts. Check those sets and SteamVR system bindings before assigning a press. A hold or chord cannot guarantee that another application ignores the initial press.

| Control | Published use | Decision |
|---|---|---|
| [Index](https://docs.vrchat.com/docs/valve-index) left A / right A / either B | Mute / jump / Quick Menu | Avoid all three. An unintended unmute can expose speech. |
| [Touch](https://docs.vrchat.com/docs/touch) X / A / Y | Mute / jump / Quick Menu. The text table leaves B blank. | Avoid X and Y. Free A first. Treat B as unknown. |
| Index and Touch left / right sticks, including clicks | Movement / turning. Click opens the corresponding [Action Menu](https://docs.vrchat.com/docs/action-menu). | Bind neither axes, touches nor clicks in either set, even as modifiers. |
| Index and Touch trigger / grip | Interact / grab. TRIMASEL uses trigger for lasers and grip for dragging. | Keep existing functions. No extra shortcuts. |
| Index pad | VRChat lists press, scroll and touch as reserved. Touch also contributes to finger tracking. Custom profiles can use it for movement. | Test press only. Preserve touch and scroll. Reject any overlap. |
| Vive Wand Menu | Hold opens the [Action Menu](https://docs.vrchat.com/docs/action-menu). | Avoid Menu and leave the movement pad alone. |
| VIVE System / Index System | [VIVE dashboard](https://www.vive.com/us/support/vive-pro/category_howto/turning-vive-system-on.html) / [Index power control](https://help.steampowered.com/en/faqs/view/57B5-E574-406A-4E61) | Exclude system buttons, including chords. |

## 3. Input and state rules

- [M2](m2-overlay.md) polls `GetControllerState`. The two tiers are a design constraint here, still absent from the backend. Follow [Valve's SteamVR Input flow](https://github.com/ValveSoftware/openvr/wiki/SteamVR-Input). Register a manifest before polling events, resolve handles and update active sets before reading digital actions each frame. Expose optional boolean actions with English and Japanese names in SteamVR Controller Bindings for TRIMASEL. Keep OpenVR handles behind `VrBackend`. Verify trigger, grip and haptics with the manifest before switching input paths. Retain a tested legacy startup path without the manifest if necessary.
- `/actions/global/in/toggle_keyboard` is available in Generic mode whether hidden or visible. Enable the other six under `/actions/keyboard/in/` only while visible. Initially disable shortcuts during an ASTAROT field session. Closing there dismisses the session, and Clear also discards refused commits. Keep the existing field controls and protocol. Never switch a remote field to Generic delivery.
- Use ordinary pressed states. Time each continuous press per source in the app. Release before **600 ms** fires short once. At **600 ms** fire hold once and suppress short, even on release. An unsupported duration does nothing. This is a trial threshold. Show hold progress and confirm completion visually. Never repeat. Coalesce simultaneous copies of one action until both hands release. Reject conflicting actions except the defined pair. A hidden long press never opens the keyboard.
- Cancel pending gestures on dashboard entry, standby, tracking loss, inactive input, binding changes, visibility or session changes. Require a fresh active neutral sample before rearming. Never queue a dashboard press. Cancel laser locks on visibility changes. Suppress shortcuts during dragging, active laser clicks or modal menus. Check eligibility again at execution.
- Next requires a current conversion list with at least two focusable engine entries. Use `HighlightCandidate` without selecting. Refresh stale or hover-frozen lists first and require another press. Never synthesize Space. Commit uses `Submit`, clear uses `Revert`, and word switching uses `TransliterateHalfAscii`. Require a draft and available conversion for those three. Disable all four in private input.
- The menu's private switch can discard a draft. Block the shortcut with a visible explanation until the draft is resolved. Require the modeless control and show success only after the effective state changes. Never weaken password protection. Private input bypasses conversion and learning. It cannot hide the target window from a stream.
- Reuse `Placement::recenter` with valid tracking. Controller placement returns to the anchor hand. Other modes use headset yaw and a below-eye offset, so a reclining user may still miss the keyboard. Do not silently change placement. `placement.anchor_hand` already accepts `left` or `right` and also moves the controller-attached keyboard. The opposite laser still operates `あ`.

## 4. Acceptance and integration

Before enabling any preset, test Windows SteamVR with VRChat on each target controller. Record runtime and game versions, profile, handedness and active sets. Check for doubled actions, movement, mute, jump, menus, object use and finger pose changes while hidden and visible. Verify remapping, removing bindings and wrist recovery. Reject any preset with side effects.

Test 599/600/601 ms, both hands, interrupted holds, dashboard return while pressed, empty drafts, stale candidates, private state, remote field transitions and all placement modes including reclining. Require one intended effect or none, no delayed output and no lost draft except explicit clear. These checks are **not verified**. This is a design proposal without an implementation.

After acceptance, update [design.md](design.md) §§3.1–3.2 for visibility, handedness and placement, §3.3 for gestures and suspension, §§3.4–3.6 for composition, §3.9 for privacy and §4.7 for the two input sets and fallback. Keep the conflict matrix here.

# 日本語

## VRキーボードのコントローラー操作案

2026-12-13 時点の検討案です。**最初に割り当てる操作はキーボードの開閉です。** 空きボタンがない場合や割り当てが消えた場合に備え、手首の「あ」と画面上の操作を残します。以下のショートカットは未実装です。[設計書の3章](design.md)を引き続き基準とします。

## 1. 割り当て案

Indexでは**左パッドの押し込みで開閉、右パッドの押し込みで次候補**を試します。右手で開閉したい場合は左右を入れ替えます。いずれも希望する人が設定する例です。実機検証までは新しい操作をすべて未割り当てで配布します。Touchで右Aを開閉に使う場合は、先にジャンプを別のボタンへ移し、使う設定をすべて確認します。Vive Wandはボタンを空けられなければ手首の「あ」を使います。

表のLとRはIndexの左パッドと右パッドの押し込みです。同じボタンを使う案は選択式です。例えば長文を書く人はLを開閉に使い、Rには次候補か確定のどちらかを選びます。短押し同士は重ねません。

| 操作 | 割り当て例 | 利用場面と動作 |
|---|---|---|
| 1. 開閉 `toggle_keyboard` | L短押し | 会話のたびに狙わずに開きます。閉じるときは「閉じる ×」と同じく、汎用モードの下書きを送らずに残します。 |
| 2. 次候補 `next_candidate` | R短押し | 長文の変換中、選択中の文節で表示ページ内の対象候補を1つ進め、末尾から先頭へ戻ります。文節移動は←と→を使います。 |
| 3. 確定 `commit_composition` | 次候補に代えてR短押し | 長文の入力中、Enterを狙わず下書き全体を1回確定します。空のEnter、改行、入力欄の送信は行いません。 |
| 4. 未確定を全消去 `clear_composition` | R長押し専用 | 長文を書き直すとき、汎用モードの未確定部分だけを破棄します。送出済みの文字、送出待ちの文字、学習内容は残します。 |
| 5. プライベート入力 `toggle_private` | L長押し専用 | 配信中や秘密の入力前に、メニューを開かず切り替えます。切り替え後の状態を常に表示します。 |
| 6. 英／あ `toggle_word` | 次候補に代えてR短押し | 日英が混ざる文で、現在の単語だけに「英／あ」を適用します。学習設定に従い、言語モードは固定しません。 |
| 7. 正面に戻す `recenter` | L短押しの開閉と併用してL長押し | 寝転んだときや手が届かないときに、見失ったキーボードを狙わず現在の配置を初期位置へ戻します。 |
| 8. 左右どちらでも呼び出す | Lの代わりにR短押し、または左右とも開閉 | 片手しか使えないとき、手首の基準側とは独立に左右を選べます。同じ操作を使い、8個目のアクションは増やしません。 |

長押し専用にしたパッドには、TRIMASELのほかの操作を割り当てません。同じ押し込みを共有するのは開閉と「正面に戻す」の組だけです。割り当て画面で両方に同じ入力を設定できなければ、別ボタンに分けるか、画面上で位置を戻します。両手同時押しは片手で使えず、ゲーム側で各ボタンの操作が発生する可能性もあります。

## 2. 割り当て前に確認する競合

2026-12-13に公開資料で確認した例です。お使いの設定とは異なる場合があります。[VRChat Input 2.0](https://docs.vrchat.com/docs/steamvr-input-20)では、片手操作やメニューなどのアクションセットごとに変更できます。SteamVRのシステム操作も含めて確認します。長押しや同時押しでも、押し始めに別のアプリが反応する可能性があります。

| ボタン | 公開資料の用途 | 方針 |
|---|---|---|
| [Index](https://docs.vrchat.com/docs/valve-index) 左A／右A／左右のB | ミュート／ジャンプ／クイックメニュー | いずれも避けます。意図せずミュートが外れると声が聞こえてしまいます。 |
| [Touch](https://docs.vrchat.com/docs/touch) X／A／Y | ミュート／ジャンプ／クイックメニュー。資料の表ではBの用途が空欄です。 | XとYは避け、Aは先に空けます。Bの用途は未確認です。 |
| Index・Touchの左右スティックと押し込み | 移動／旋回。押し込みで各手の[アクションメニュー](https://docs.vrchat.com/docs/action-menu)が開きます。 | 両セットで軸、接触、押し込みを未割り当てにします。同時押しにも使いません。 |
| Index・Touchのトリガー／グリップ | 操作／つかむ。TRIMASELではレーザー／ドラッグです。 | 現在の用途を維持し、ショートカットは足しません。 |
| Indexパッド | VRChatは押し込み、スクロール、接触を予約扱いにしています。接触は指の追跡にも使われ、独自設定では移動にも使えます。 | 押し込みだけを試し、接触とスクロールを維持します。競合時は使いません。 |
| Vive WandのMenu | 長押しで[アクションメニュー](https://docs.vrchat.com/docs/action-menu)が開きます。 | Menuと移動用パッドを避けます。 |
| VIVEのSystem／IndexのSystem | [VIVEのダッシュボード](https://www.vive.com/us/support/vive-pro/category_howto/turning-vive-system-on.html)／[Indexの電源操作](https://help.steampowered.com/en/faqs/view/57B5-E574-406A-4E61) | 同時押しも含めシステムボタンを除外します。 |

## 3. 入力と状態の扱い

- [M2](m2-overlay.md)は`GetControllerState`で入力を取得します。2段構成は本案の前提で、バックエンドには未実装です。[ValveのSteamVR Input手順](https://github.com/ValveSoftware/openvr/wiki/SteamVR-Input)に沿い、イベント取得前にマニフェストを登録し、ハンドルを取得します。毎フレーム、有効なセットを更新してからデジタル入力を読みます。SteamVRのTRIMASEL用バインディング画面に日英の名前で任意の真偽値アクションを公開します。OpenVRのハンドルは`VrBackend`の内側に保ちます。移行前にマニフェスト使用時のトリガー、グリップ、振動を検証します。必要ならマニフェストを使わない従来の起動経路も検証して残します。
- 汎用モードの`/actions/global/in/toggle_keyboard`は表示中も非表示中も有効です。残り6操作は`/actions/keyboard/in/`に置き、表示中だけ有効にします。ASTAROTの入力欄では閉じるとセッションが終わり、取消では受け取りを拒否された文字も消えます。初期案ではショートカットを無効にし、既存の入力欄操作とプロトコルを維持します。汎用モードへの送出に切り替えません。
- 通常の押下状態を使い、入力元ごとにアプリで連続押下時間を測ります。**600 ms未満**で離すと短押しを1回、**600 ms到達時**に長押しを1回実行し、その後離しても短押しは発生しません。対応する割り当てがなければ何もしません。しきい値は試案です。長押しの進み具合と結果を表示し、リピートしません。左右で同じ操作を同時に押したら両方を離すまで1回にまとめます。指定の組以外で競合した操作は実行しません。非表示中に長押ししても開きません。
- ダッシュボード表示、ヘッドセット待機、追跡喪失、入力無効化、割り当て変更、表示やセッションの切り替えで押下判定を破棄します。復帰後に有効な入力で解放を確認するまで再開しません。ダッシュボード中の操作は予約しません。表示変更時はレーザーの押下も解除します。ドラッグ中、レーザー押下中、メニュー操作中はショートカットを止め、実行時にも条件を確認します。
- 次候補は変換中でフォーカス可能なエンジン候補が2件以上あるときだけ、`HighlightCandidate`で選択を確定せずに進めます。表示が古い場合やホバーで固定中の場合は表示だけ更新し、再度の押下を待ちます。Spaceは送りません。確定は`Submit`、全消去は`Revert`、英／あは`TransliterateHalfAscii`を使い、下書きがあり変換が利用可能な場合に限ります。プライベート入力中はこの4操作を無効にします。
- メニューでプライベート入力を切り替えると下書きが消える場合があります。ショートカットでは下書きがある間は理由を表示して切り替えません。切り替え機能が利用でき、実際の状態が変わってから成功を表示します。パスワード欄の保護は解除しません。プライベート入力は変換と学習を止めますが、配信映像から入力先のウィンドウを隠す機能はありません。
- 追跡が有効なときに`Placement::recenter`を使います。手元配置は基準の手に戻ります。他の配置はヘッドセットの水平方向を基準に目線より下に置くため、寝転んだ姿勢では視界外に残る場合があります。配置方式は自動変更しません。`placement.anchor_hand`は既に`left`と`right`を選べ、手元配置のキーボードも一緒に移ります。「あ」は引き続き反対の手のレーザーで操作します。

## 4. 検証と設計書への反映

既定の割り当てを有効にする前に、各対象機種でWindowsのSteamVRとVRChatを使って検証します。ランタイムとゲームの版、割り当て、左右、有効なセットを記録します。表示中と非表示中に、二重発火、移動、ミュート、ジャンプ、メニュー、物の操作、指の姿勢への影響を確認します。再割り当て、解除、手首からの復帰も試します。副作用のある割り当ては採用しません。

599／600／601 ms、両手入力、長押しの中断、押したままのダッシュボード復帰、空の下書き、古い候補、プライベート入力、外部入力欄の切り替え、寝姿勢を含む全配置を試します。意図した動作が1回だけ起きるか何も起きず、遅れて送出されず、明示的な全消去以外で下書きが消えないことを確認します。実装を含まない提案のため**未検証**です。

採用後に[設計書](design.md)の3.1～3.2節に開閉・左右・配置、3.3節に押し方と中断、3.4～3.6節に変換操作、3.9節にプライベート入力、4.7節に2段の入力セットと従来経路を反映します。競合表は本書に残します。
