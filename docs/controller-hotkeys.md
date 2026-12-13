# Controller shortcuts for the VR keyboard

Proposal for review, 2026-12-13 · [日本語](#日本語)

**Make showing and hiding the keyboard the first action to bind.** Keep the wrist `あ` and the on-screen controls. They work without a spare button and let you recover from a missing binding. No shortcut in this proposal ships today. [Design §3](design.md) remains the baseline.

## 1. What to bind

Leave all new shortcuts **unbound on every controller**. The first setup example is a short press on the left Index pad to show or hide the keyboard. Optionally use the right pad for the next candidate. Swapping hands preserves the SteamVR conflict on both pads. On Touch, skip right A unless you can check Jump, drone controls and the SteamVR laser mouse and resolve any conflicts. On Vive Wands, keep using the wrist control unless you free a button.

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

We checked the shipped bindings on Linux for VRChat BuildID 27327856 and SteamVR BuildID 27305959 on 2026-12-13. **The same physical inputs have standard assignments. Simultaneous activation of the sets and double firing are unverified.** The dashboard suppresses application input. A shared binding alone does not establish a misfire.

Check your active profiles, including the one-handed and menu sets in [VRChat Input 2.0](https://docs.vrchat.com/docs/steamvr-input-20), and SteamVR system bindings. A hold or chord can still trigger another application on the initial press.

| Control | Standard use | Decision |
|---|---|---|
| [Index](https://docs.vrchat.com/docs/valve-index) left A / right A / either B | Mute / jump / Quick Menu | Avoid all three. An unintended unmute can expose speech. |
| [Touch](https://docs.vrchat.com/docs/touch) X / Y | Mute / Quick Menu | Avoid both. |
| Touch right A | VRChat `global` uses Jump. In `drone`, A controls flip and respawn, and trigger combinations toggle self-leveling and cycle flight presets. SteamVR `lasermouse` uses A for Home. | Moving Jump alone is insufficient. |
| Touch right B | VRChat `global` uses B for `menu`, `udon_menu` and the Safe Mode chord. SteamVR `lasermouse` uses B for Back. | Exclude B even though the published table leaves it blank. |
| Index and Touch left / right sticks, including clicks | Movement / turning. Click opens the corresponding [Action Menu](https://docs.vrchat.com/docs/action-menu). | Bind neither axes, touches nor clicks in either set, even as modifiers. |
| Index and Touch trigger / grip | Interact / grab. TRIMASEL uses trigger for lasers and grip for dragging. | Keep existing functions. No extra shortcuts. |
| Index left and right pads | VRChat lists the pads as reserved. Its `global`, `action_menu` and `one_hand` sets read thumb contact. SteamVR `lasermouse` maps both presses to right-click and reads touch and position. The pads also scroll. | Check both hands and custom movement bindings. Preserve touch, position and scrolling. Reject any side effects. |
| Vive Wand Menu | VRChat `global` uses Menu for `menu`, `udon_menu` and the Safe Mode chord. Holding it opens the [Action Menu](https://docs.vrchat.com/docs/action-menu). | Avoid Menu and leave the movement pad alone. |
| VIVE System / Index System | [VIVE dashboard](https://www.vive.com/us/support/vive-pro/category_howto/turning-vive-system-on.html) / [Index power control](https://help.steampowered.com/en/faqs/view/57B5-E574-406A-4E61) | Exclude system buttons, including chords. |

## 3. Input and state rules

- [M2](m2-overlay.md) polls `GetControllerState`. The two tiers are a design constraint here, still absent from the backend. Follow [Valve's SteamVR Input flow](https://github.com/ValveSoftware/openvr/wiki/SteamVR-Input). Register a manifest before polling events, resolve handles and update active sets before reading digital actions each frame. Expose optional boolean actions with English and Japanese names in SteamVR Controller Bindings for TRIMASEL. Keep OpenVR handles behind `VrBackend`. Verify trigger, grip and haptics with the manifest before switching input paths. Retain a tested legacy startup path without the manifest if necessary.
- `/actions/global/in/toggle_keyboard` is available in Generic mode whether hidden or visible. Enable the other six under `/actions/keyboard/in/` only while visible. Initially disable shortcuts during an ASTAROT field session. Closing there dismisses the session, and Clear also discards refused commits. Keep the existing field controls and protocol. Never switch a remote field to Generic delivery.
- Use ordinary pressed states. Time each continuous press per source in the app. Release before **600 ms** fires short once. At **600 ms** fire hold once and suppress short, even on release. An unsupported duration does nothing. This is a trial threshold. Show hold progress and confirm completion visually. Never repeat. Coalesce simultaneous copies of one action until both hands release. Reject conflicting actions except the defined pair. A hidden long press never opens the keyboard.
- Cancel pending presses immediately on dashboard entry, standby, tracking loss, inactive input, binding changes, visibility or session changes. Never queue a dashboard press. Cancel laser locks on visibility changes.
- Dragging, an active laser click or a visible modal menu blocks shortcuts. The moment any block overlaps a pending press, discard that press and its timer, even if the block ends before the threshold. Ignore presses begun while blocked. After any interruption, wait for all blocks to clear and observe a valid released state before accepting a new press. Recheck eligibility at execution.
- Next requires a current conversion list with at least two focusable engine entries. Use `HighlightCandidate` without selecting. Refresh stale or hover-frozen lists first and require another press. Never synthesize Space. Commit uses `Submit`, clear uses `Revert`, and word switching uses `TransliterateHalfAscii`. Require a draft and available conversion for those three. Disable all four in private input.
- The menu's private switch can discard a draft. Block the shortcut with a visible explanation until the draft is resolved. If the modeless input control is unavailable, do not switch. Show success only after the effective state changes. Never weaken password protection. Private input bypasses conversion and learning. It cannot hide the target window from a stream.
- Initially limit recovery to resetting the current placement with `Placement::recenter` when tracking is valid. Controller placement returns to the anchor hand. Other modes use headset yaw and a below-eye offset, so a reclining user may still miss the keyboard. Do not silently change placement. `placement.anchor_hand` already accepts `left` or `right` and also moves the controller-attached keyboard. The opposite laser still operates `あ`.

## 4. Acceptance and integration

Before enabling any preset, test Windows SteamVR with VRChat on each target controller. Record runtime and game versions, profile, handedness and active sets. Check for doubled actions, movement, mute, jump, menus, object use and finger pose changes while hidden and visible. Verify remapping, removing bindings and wrist recovery. Reject any preset with side effects.

Check both Index pads and Touch A/B before, during and after laser mouse use, including return with the button held. Repeat across drone, menu, one-handed and Safe Mode chord transitions with the relevant Touch and Wand controls.

For each block in §3, test two sequences. First, hold Clear and apply the block only from 200 to 500 ms. Second, start pressing while blocked and keep holding after the block ends. In both cases hold past 600 ms, then release. **Expect zero shortcut activations until a fresh press**, including at the threshold and on release.

Test 599/600/601 ms, both hands, interrupted holds, dashboard return while pressed, empty drafts, stale candidates, private state, remote field transitions and all placement modes including reclining. Require one intended effect or none, no delayed output and no lost draft except explicit clear. These checks are **not verified**. This is a design proposal without an implementation.

After acceptance, update [design.md](design.md) §§3.1–3.2 for visibility, handedness and placement, §3.3 for gestures and suspension, §§3.4–3.6 for composition, §3.9 for privacy and §4.7 for the two input sets and fallback. Keep the conflict matrix here.

# 日本語

## VRキーボードのコントローラー操作案

2026-12-13 時点の検討案です。**最初に割り当てる操作はキーボードの開閉です。** 空きボタンがない場合や割り当てが消えた場合に備え、手首の「あ」と画面上の操作を残します。以下のショートカットは未実装です。[設計書の3章](design.md)を引き続き基準とします。

## 1. 割り当て案

**全機種で新しいショートカットの初期割り当ては空にします。** 最初の設定例はIndexの左パッド短押しでの開閉です。必要に応じて右パッドを次候補に使えます。左右を入れ替えても両パッドともSteamVRの操作と重なります。Touchの右Aはジャンプ、ドローン操作、SteamVRのレーザーマウスを確認し、競合を解消できる場合に限って検討します。Vive Wandはボタンを空けられなければ手首の「あ」を使います。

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

2026-12-13にLinux上でVRChat BuildID 27327856とSteamVR BuildID 27305959の配布設定を照合しました。**同じ物理入力への標準操作の割り当ては確認済みです。各セットの同時有効化と二重発火は未検証です。** ダッシュボード表示中はアプリへの入力が止まるため、割り当ての重複だけでは誤発火を判定できません。

[VRChat Input 2.0](https://docs.vrchat.com/docs/steamvr-input-20)の片手操作やメニューなど、使用中の各セットとSteamVRのシステム操作を確認します。長押しや同時押しでも、押し始めに別のアプリが反応する可能性があります。

| ボタン | 標準操作 | 方針 |
|---|---|---|
| [Index](https://docs.vrchat.com/docs/valve-index) 左A／右A／左右のB | ミュート／ジャンプ／クイックメニュー | いずれも避けます。意図せずミュートが外れると声が聞こえてしまいます。 |
| [Touch](https://docs.vrchat.com/docs/touch) X／Y | ミュート／クイックメニュー | 両方とも避けます。 |
| Touch 右A | VRChatの`global`ではジャンプ、`drone`では反転とリスポーンに使います。トリガーとの組み合わせで水平維持の切り替えと飛行プリセットの変更も行います。SteamVRの`lasermouse`ではホームに戻ります。 | ジャンプの移設だけでは足りません。 |
| Touch 右B | VRChatの`global`では`menu`、`udon_menu`、Safe Modeの同時押しに使います。SteamVRの`lasermouse`では「戻る」です。 | 公開表では空欄ですが、空きボタンから除外します。 |
| Index・Touchの左右スティックと押し込み | 移動／旋回。押し込みで各手の[アクションメニュー](https://docs.vrchat.com/docs/action-menu)が開きます。 | 両セットで軸、接触、押し込みを未割り当てにします。同時押しにも使いません。 |
| Index・Touchのトリガー／グリップ | 操作／つかむ。TRIMASELではレーザー／ドラッグです。 | 現在の用途を維持し、ショートカットは足しません。 |
| Index 左右パッド | VRChatの公開表では予約扱いです。`global`、`action_menu`、`one_hand`は親指の接触を検出します。SteamVRの`lasermouse`では左右とも押し込みが右クリックで、接触と位置も読み取ります。スクロールにも使います。 | 両手と独自の移動設定を確認します。接触、位置、スクロールを維持し、副作用があれば採用しません。 |
| Vive WandのMenu | VRChatの`global`では`menu`、`udon_menu`、Safe Modeの同時押しに使います。長押しで[アクションメニュー](https://docs.vrchat.com/docs/action-menu)が開きます。 | Menuと移動用パッドを避けます。 |
| VIVEのSystem／IndexのSystem | [VIVEのダッシュボード](https://www.vive.com/us/support/vive-pro/category_howto/turning-vive-system-on.html)／[Indexの電源操作](https://help.steampowered.com/en/faqs/view/57B5-E574-406A-4E61) | 同時押しも含めシステムボタンを除外します。 |

## 3. 入力と状態の扱い

- [M2](m2-overlay.md)は`GetControllerState`で入力を取得します。2段構成は本案の前提で、バックエンドには未実装です。[ValveのSteamVR Input手順](https://github.com/ValveSoftware/openvr/wiki/SteamVR-Input)に沿い、イベント取得前にマニフェストを登録し、ハンドルを取得します。毎フレーム、有効なセットを更新してからデジタル入力を読みます。SteamVRのTRIMASEL用バインディング画面に日英の名前で任意の真偽値アクションを公開します。OpenVRのハンドルは`VrBackend`の内側に保ちます。移行前にマニフェスト使用時のトリガー、グリップ、振動を検証します。必要ならマニフェストを使わない従来の起動経路も検証して残します。
- 汎用モードの`/actions/global/in/toggle_keyboard`は表示中も非表示中も有効です。残り6操作は`/actions/keyboard/in/`に置き、表示中だけ有効にします。ASTAROTの入力欄では閉じるとセッションが終わり、取消では受け取りを拒否された文字も消えます。初期案ではショートカットを無効にし、既存の入力欄操作とプロトコルを維持します。汎用モードへの送出に切り替えません。
- 通常の押下状態を使い、入力元ごとにアプリで連続押下時間を測ります。**600 ms未満**で離すと短押しを1回、**600 ms到達時**に長押しを1回実行し、その後離しても短押しは発生しません。対応する割り当てがなければ何もしません。しきい値は試案です。長押しの進み具合と結果を表示し、リピートしません。左右で同じ操作を同時に押したら両方を離すまで1回にまとめます。指定の組以外で競合した操作は実行しません。非表示中に長押ししても開きません。
- ダッシュボード表示、ヘッドセット待機、追跡喪失、入力無効化、割り当て変更、表示やセッションの切り替えが起きた時点で押下判定を破棄します。ダッシュボード中の操作は予約しません。表示変更時はレーザーの押下も解除します。
- ドラッグ中、レーザー押下中、モーダルメニューの表示中はショートカットを抑止します。判定中にこれらが重なった時点で、押下と計測時間を破棄します。長押しのしきい値に達する前に抑止が解けても判定を再開しません。抑止中に始まった押下も受け付けません。どの中断でも、すべての抑止が解除された後に有効な解放状態を確認してから、新たな押下を受け付けます。実行時にも条件を確認します。
- 次候補は変換中でフォーカス可能なエンジン候補が2件以上あるときだけ、`HighlightCandidate`で選択を確定せずに進めます。表示が古い場合やホバーで固定中の場合は表示だけ更新し、再度の押下を待ちます。Spaceは送りません。確定は`Submit`、全消去は`Revert`、英／あは`TransliterateHalfAscii`を使い、下書きがあり変換が利用可能な場合に限ります。プライベート入力中はこの4操作を無効にします。
- メニューでプライベート入力を切り替えると下書きが消える場合があります。ショートカットでは下書きがある間は理由を表示して切り替えません。モードレス入力の制御機能がない場合は切り替えません。実際の状態が変わってから成功を表示します。パスワード欄の保護は解除しません。プライベート入力は変換と学習を止めますが、配信映像から入力先のウィンドウを隠す機能はありません。
- 初期の復帰操作は、追跡が有効なときに`Placement::recenter`で現在の配置をリセットする範囲に限ります。手元配置は基準の手に戻ります。他の配置はヘッドセットの水平方向を基準に目線より下に置くため、寝転んだ姿勢では視界外に残る場合があります。配置方式は自動変更しません。`placement.anchor_hand`は既に`left`と`right`を選べ、手元配置のキーボードも一緒に移ります。「あ」は引き続き反対の手のレーザーで操作します。

## 4. 検証と設計書への反映

既定の割り当てを有効にする前に、各対象機種でWindowsのSteamVRとVRChatを使って検証します。ランタイムとゲームの版、割り当て、左右、有効なセットを記録します。表示中と非表示中に、二重発火、移動、ミュート、ジャンプ、メニュー、物の操作、指の姿勢への影響を確認します。再割り当て、解除、手首からの復帰も試します。副作用のある割り当ては採用しません。

レーザーマウスの使用前、使用中、終了後にIndexの左右パッドとTouchのA・Bを確認し、押したままの復帰も試します。TouchとWandの該当ボタンで、ドローン、メニュー、片手操作、Safe Modeの同時押しについても切り替え前後を含めて確認します。

3節の抑止条件ごとに2通り試します。まず全消去を押し始め、200～500 msの間だけ抑止条件を重ねます。次に抑止中から押し始め、解除後も押し続けます。どちらも600 msを超えてから離します。しきい値に達した時点と離した時点を含め、**再押下までショートカットの発火はゼロ**とします。

599／600／601 ms、両手入力、長押しの中断、押したままのダッシュボード復帰、空の下書き、古い候補、プライベート入力、外部入力欄の切り替え、寝姿勢を含む全配置を試します。意図した動作が1回だけ起きるか何も起きず、遅れて送出されず、明示的な全消去以外で下書きが消えないことを確認します。実装を含まない提案のため**未検証**です。

採用後に[設計書](design.md)の3.1～3.2節に開閉・左右・配置、3.3節に押し方と中断、3.4～3.6節に変換操作、3.9節にプライベート入力、4.7節に2段の入力セットと従来経路を反映します。競合表は本書に残します。
