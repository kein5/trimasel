# TRIMASEL roadmap: 0.1.0 to 1.0.0

Status: decided by the maintainer on 2026-12-19 (eight questions, every recommendation adopted, no free-text additions). Authoritative language: English; the Japanese edition follows in the same file ([日本語](#日本語)).

Versions are cut by what has been verified, not by date. No release dates are promised. This document records the version plan and the decisions behind it. The [design specification](design.md) remains the baseline for architecture and for design decisions D1–D16.

## Decisions of 2026-12-19

1. **Version cuts follow this roadmap.** 0.1.0 through 0.5.0 each have one theme, described below. 0.6 and later are not filled in advance.
2. **Track three hardware checks.** The original 0.1.0 gate covered two-handed typing, headset readability and comfort, and offline first launch. See the updated publication condition under 0.1.0 below.
3. **`main` is created from the 0.1.0 integration commit.** The stable branch appears for the first time at 0.1.0, taken from the approved integration commit rather than tagging `develop` alone. This matches the branch policy in `AGENTS.md`.
4. **A clipboard fallback is decided again only after the VRChat result.** Generic mode uses EM_REPLACESEL and SendInput (D7). If testing in an isolated VRChat field shows that text does not arrive, the clipboard alternative goes back to the maintainer as a fresh decision. Nothing is pre-approved.
5. **Protocol v1 freezes after the 0.3.0 end-to-end check.** The freeze waits until a real ASTAROT VR field has opened the keyboard and received committed text. Optional fields can still be added inside v1 afterwards, because unknown fields are ignored.
6. **The standalone Steam Frame build runs in parallel as an experimental separate artifact.** It is not a 1.0.0 condition. The Linux build is also outside 1.0.0.
7. **Distribution is the portable ZIP only.** No installer is added, and no self-update either. Updating means replacing the extracted folder.
8. **TRIMASEL keeps its own Zenz download through 1.0.0.** The pinned revision, SHA-256 check, and consent screen stay in this repository. Moving model retrieval to Decarabia is reconsidered only after 1.0.0.

## Where things stand

M1–M6 are all in `develop`, and `trimasel.exe` connects them: the conversion core, the SteamVR overlay with two laser pointers, no-mode-switch Japanese-English detection (390 of 394 on the evaluation set), Generic mode over EM_REPLACESEL and SendInput, the versioned local protocol v1, and the Windows portable ZIP with the consent flow and notices. The Mozkey migration is also done. PR #227 moved the bundle directly to Mozkey v1.4.0 on 2026-12-18 under an approved exception to the 14-day rule, so the migration is not what 0.1.0 waits for.

Two issues closed on 2026-12-30. We verified switching conversion servers on Windows for [#6](https://github.com/kein5/trimasel/issues/6#issuecomment-8212532385). [#8](https://github.com/kein5/trimasel/issues/8#issuecomment-8211726049) met all five regression criteria for Japanese and English input. Four issues remain open.

| Issue | What the tests showed | What remains |
|---|---|---|
| [#7](https://github.com/kein5/trimasel/issues/7) | Two virtual controllers could type in SteamVR. | Wear the headset and type with both hands in a VR scene. Check readability, fatigue and stutter. |
| [#9](https://github.com/kein5/trimasel/issues/9) | The [compatibility matrix](m4-generic-delivery.md) has partial results for Notepad, Edge and an elevated window. Text from a normal process did not reach the elevated window. | Finish those three checks. Test Firefox, Discord and VRChat for text delivery and focus changes. |
| [#10](https://github.com/kein5/trimasel/issues/10) | In the [ASTAROT receiver test](m5-local-protocol.md#astarot-receiver-module-2026-12-30), retrying a rejected commit inserted the text once. | Open the keyboard from a real ASTAROT VR field and check conversion using the text before the cursor, commit, retry, discard and close. |
| [#11](https://github.com/kein5/trimasel/issues/11) | [Replacing the test ZIP](m6-beta-packaging.md#51-checking-an-update-between-two-portable-builds-2026-12-30) preserved settings and saved data. Confirming erasure removed the test data. | Disconnect a fresh Windows environment before first launch. Check basic Japanese conversion with no model or saved data and confirm there are no automatic downloads or network errors. |

Draft PR #228 holds the 0.1.0 notes, the changelog, and the compatibility and installation evidence.

Decision 621 lifts the hold on #43 only for the switch to `EM_REPLACESEL`. The key timing workaround remains rejected. #45 (`windows-sys` 0.61.2 to 0.101.0) stays held.

## Versions

### 0.1.0 — first public release (Windows, portable ZIP)

The maintainer approved 0.1.0 once the change in #43 reaches `develop`. Continue tracking [the three hardware checks](0.1.0-hardware-checks.md) separately. Approval does not imply that all three passed. Create `main` from the integration commit (decision 3).

### 0.2.0 — text that reliably arrives

This version covers Generic mode reliability and nothing else. It applies the result of the limited EM_REPLACESEL experiment, tries WM_UNICHAR next if that fails, and documents any destination that still does not receive text as an honest limitation. Filling all six rows of the compatibility matrix with real applications is the completion condition. The isolated VRChat field check belongs here, and its result decides whether D7 goes back for a fresh decision (decision 4). Issue #9 can close here.

### 0.3.0 — works together with ASTAROT 0.10.0

The check runs end to end: a real ASTAROT VR field opens the keyboard, Zenz correction uses the field context, and committed text never arrives twice (Issue #10). Protocol v1 freezes after this check passes (decision 5). The in-VR menu for frequently used settings and the controller hotkey design (PR #37, unassigned by default on every device) also land around here.

### 0.4.0 — conversion and typing feel

Japanese-English detection gets measured again on an evaluation set built to resemble everyday chat. The current 99.0% comes from a suite written while tuning, and the README itself says it does not predict everyday accuracy. The English word list stays hand-written and grows by topic. This version also runs the upstream google/mozc fallback path (D14) once for real, so a Mozkey standstill would not strand the project, and measures whether Zenz inference disturbs VR frame time.

### 0.5.0 — distribution in order

Install, update, and removal get checked end to end. Learning data survives an update, and removal erases data only when you choose it explicitly (Issue #11). Distribution stays the portable ZIP only (decision 7), so this version proves the ZIP path instead of adding another one.

### 1.0.0 — the finished Windows release

0.6 and later are not filled in advance. Fix releases for problems found in real use go in as needed, and 1.0.0 is cut when every condition below holds.

## Conditions for 1.0.0

1. Two-handed input runs end to end on a worn headset, with a recorded check of readability and fatigue.
2. The compatibility matrix is filled with real applications, and destinations that do not receive text are documented with reasons.
3. The ASTAROT VR field check has passed end to end, and protocol v1 is frozen.
4. A fully offline first launch, Zenz consent, download and corruption detection, data preservation across updates, and explicit removal are all verified on hardware.
5. The upstream mozc fallback has been run once for real.
6. Japanese-English detection has been re-measured on an evaluation set that was not used for tuning, with the numbers and weak spots documented.
7. Issues #6–#11 can all close with evidence.

Linux and the standalone Steam Frame build are outside these conditions (decision 6). The design specification already puts non-Windows platforms and standalone headsets outside v1, while keeping the platform boundary for later. The Frame prototype, which has shown an OpenVR overlay and passed an unattended self-test for writing to the Android clipboard inside Lepton, continues as an experimental separate artifact in parallel.

## Compatibility promises

- **Local protocol v1** is declared stable at 1.0.0. Optional fields are added inside v1, and a change that alters meaning starts a parallel v2. The core promise is that TRIMASEL and ASTAROT can still talk to each other when their versions differ, as long as both speak v1.
- **User data** in `%LOCALAPPDATA%\trimasel\` (learning, settings, downloaded models) is never erased by an update. A format change ships with migration on load, and a file that cannot be migrated stays in place.
- **Conversion server isolation** stays a promise. TRIMASEL does not touch the profiles or named pipes of Mozc, Mozkey, or Google Japanese Input on your PC.
- During 0.x, settings items and menu structure may change. Breaking protocol changes stop once v1 freezes in 0.3.0.
- Dependencies and tools follow the 14-day rule, with exceptions and their reasons recorded in the ledger. Every Zenz model update re-checks the license and the pinned revision.

## What paces the work

Code is not the bottleneck. There is one Windows and Steam Frame hardware slot, and SERGULATH lease recovery plus its I1/S1 re-measurement go first. TRIMASEL's two-handed check, wearing check, and offline first launch queue behind them in series. Nothing in this roadmap asks for the hardware out of turn.

Three project dependencies matter:

1. **SERGULATH** is the hardware verification tool. Without unattended runs on virtual headset and controllers, overlay capture, and sleep-recovery automation, two-handed operation cannot be checked reproducibly. Its I1/S1 checks passing is the practical precondition for TRIMASEL 0.1.0.
2. **ASTAROT 0.10.0** is the protocol partner. 0.3.0 depends on an ASTAROT field that can actually open the keyboard. The dependency runs one way, because ASTAROT already contains the first integration stage and does not stop if TRIMASEL ships late.
3. **Decarabia** could host model retrieval someday, but not before 1.0.0 (decision 8). The CC-BY-SA-4.0 attribution in four places and the consent wording remain TRIMASEL's responsibility either way.

Tracking Mozkey is the standing external cost. The fork carries patches for the isolated pipe, sandboxed startup, and the OSS dictionary, so every upstream move needs a rebase. Running the upstream mozc path in 0.4.0 keeps the escape route real in case that cost stops being payable.

---

# 日本語

# TRIMASEL ロードマップ（0.1.0〜1.0.0）

保守担当者が2026-12-19に決定しました（8問すべて推奨どおり、自由記入の追加はありません）。正本は英語版で、この日本語版は同じ内容を続けます。

版は日付ではなく、何が確認できたら切るかで区切ります。公開日の約束はしません。この文書は版の計画と、その土台になった決定を記録します。構成と設計判断D1〜D16の基準は[設計書](design.md#日本語版)のままです。

## 2026-12-19の決定

1. **版の切り方はこのロードマップどおりです。** 0.1.0から0.5.0までは版ごとにテーマを1つ持ち、内容は下に書きます。0.6以降は先に埋めません。
2. **実機の3点を追跡します。** 当初の0.1.0の条件は両手操作、装着時の読みやすさと快適さ、オフラインでの初回起動でした。変更後の公開条件は下の0.1.0の節に記載します。
3. **`main`は0.1.0の統合コミットから作ります。** 安定版ブランチは0.1.0で初めて作り、`develop`だけにタグを付けるのではなく承認済みの統合コミットから取ります。`AGENTS.md`のブランチ規約に合わせた形です。
4. **クリップボード代替はVRChatの結果を見てから再判断します。** 汎用モードはEM_REPLACESELとSendInputを使います（D7）。隔離したVRChatの入力欄で文字が届かないと分かれば、クリップボード案は新しい判断として保守担当者へ戻ります。先回りの承認はありません。
5. **プロトコルv1は0.3.0の通し確認のあとで凍結します。** ASTAROTの実際のVR入力欄がキーボードを開き、確定文字を受け取るところまで確かめてから凍結します。知らない項目を無視する仕様なので、任意項目の追加は凍結後もv1の中でできます。
6. **Steam Frame単体版は実験的な別成果物として並行します。** 1.0.0の条件には入れません。Linux版も1.0.0の外です。
7. **配布はポータブルZIPのみです。** インストーラーも自己更新も足しません。更新は展開したフォルダーの入れ替えで行います。
8. **Zenzの取得は1.0.0まで自前のままです。** 固定リビジョン、SHA-256照合、同意画面はこのリポジトリが持ち続けます。Decarabiaへの寄せは1.0.0のあとで再検討します。

## いまの実物

M1〜M6は全部`develop`に入っていて、`trimasel.exe`がそれらをつないでいます。変換コア、両手レーザーのSteamVRオーバーレイ、モード切替なしの日英判定（評価セットで390/394）、EM_REPLACESELとSendInputの汎用モード、版管理つきローカルプロトコルv1、同意フローとNOTICEつきのWindowsポータブルZIPです。Mozkey移行も終わっています。2026-12-18に14日ルールの例外が承認され、PR #227がMozkey v1.4.0への直接移行として入ったため、0.1.0が待つのは移行ではありません。

2026-12-30に2件のIssueを閉じました。

[変換処理の #6](https://github.com/kein5/trimasel/issues/6#issuecomment-8212532385) ではWindowsで変換サーバーを切り替えて確認しました。[日英入力の #8](https://github.com/kein5/trimasel/issues/8#issuecomment-8211726049) では5つの回帰基準をすべて満たしました。

残る4件は引き続き検証します。

| Issue | 確認したこと | 残る確認 |
|---|---|---|
| [#7](https://github.com/kein5/trimasel/issues/7) | SteamVRで仮想コントローラー2台を使って入力できました。 | ヘッドセットを装着し、VRシーンで両手入力を試します。文字の読みやすさや疲れ、表示の引っかかりを確かめます。 |
| [#9](https://github.com/kein5/trimasel/issues/9) | メモ帳とEdge、管理者権限のウィンドウで[入力試験](m4-generic-delivery.md)の一部を終えました。通常権限から管理者権限のウィンドウには文字が届きませんでした。 | この3件の残りを確認します。FirefoxとDiscord、VRChatでも文字が届くか、フォーカスが移らないかを調べます。 |
| [#10](https://github.com/kein5/trimasel/issues/10) | [ASTAROTの受信処理の試験](m5-local-protocol.md#astarotの受信モジュールとの接続試験2026-12-30)では、一度拒否した文字を再送すると1回だけ入りました。 | 実際のASTAROTのVR入力欄から開き、カーソル前の文字を使った変換と確定を試します。再送と破棄、閉じた後の状態も確認します。 |
| [#11](https://github.com/kein5/trimasel/issues/11) | [試験用ZIPの入れ替え](m6-beta-packaging.md#51-ポータブル版の更新試験2026-12-30)で設定と保存データが残りました。消去を確定すると試験用データが消えました。 | モデルと保存データがない新しいWindows環境で、初回起動前に回線を切ります。自動取得や通信エラーが起きずに日本語を変換できるか確認します。 |

ドラフトPR #228には0.1.0のノート、変更履歴、互換性と導入の記録が用意されています。

判断セット621で、`EM_REPLACESEL`への切り替えに限り#43の保留を解除しました。キーの送出間隔を変える案は採用しません。#45（`windows-sys` 0.61.2→0.101.0）は保留のままです。

## 版の切り方

### 0.1.0 — 最初の公開版（Windows、ポータブルZIP）

保守担当者は#43の変更が`develop`に入ることを条件に0.1.0の公開を承認しました。[実機3点の確認](0.1.0-hardware-checks.md#日本語)は別途続けます。公開の承認だけで3点を合格にはしません。 `main`は統合コミットから作ります（決定3）。

### 0.2.0 — 文字が確実に届く版

汎用モードの信頼性だけに絞ります。EM_REPLACESELの限定実験の結果を反映し、駄目なら第二候補のWM_UNICHARを試し、それでも届かない送り先は制約として正直に書きます。互換性検証表の6行を実アプリで埋めることがこの版の完成条件です。隔離したVRChat入力欄での確認がここに入り、その結果がD7を再判断へ戻すかどうかを決めます（決定4）。Issue #9を閉じられるのはここです。

### 0.3.0 — ASTAROT 0.10.0と組んで使える版

ASTAROTの実際のVR入力欄からキーボードを開き、入力欄の文脈でZenz補正が効き、確定文字が二重に入らないことを通しで確認します（Issue #10）。プロトコルv1はこの確認を通ってから凍結します（決定5）。VR内メニューのよく使う設定と、コントローラーのホットキー設計案（PR #37、初期割り当ては全機種未割り当て）の実装もこのあたりです。

### 0.4.0 — 変換と使い心地の版

日常のチャットに近い評価セットを作り直して日英判定を測り直します。今の99.0%は調整しながら書いた試験の数字で、README自身が日常のチャットでの精度は予測できないと書いています。英単語リストは自作のまま話題ごとに足します。上流google/mozcへの差し替え経路（D14）を実際に1回通し、Mozkeyが止まっても困らないことを確かめるのもこの版です。Zenz推論がVRのフレーム時間を荒らさないことの実測もここに置きます。

### 0.5.0 — 配布を整える版

導入、更新、削除を通しで確認します。学習データが更新で残り、削除は明示的に選んだ時だけ消えることです（Issue #11）。配布はポータブルZIPのみなので（決定7）、この版は別の配布経路を足すのではなくZIPの経路を確かめます。

### 1.0.0 — Windows版の完成

0.6以降は無理に埋めません。実利用で出た不具合と使いにくさを直す版を必要なだけ挟み、下の条件が全部そろったら1.0.0を切ります。

## 1.0.0の完成条件

1. 装着した実機で両手入力が最後まで通り、視認性と疲労の確認記録があること。
2. 互換性検証表が実アプリで埋まっていて、届かない送り先は理由つきで文書にあること。
3. ASTAROTのVR入力欄との通し確認が済み、プロトコルv1が凍結されていること。
4. 完全オフラインの初回起動、Zenzの同意と取得と破損検出、更新でのデータ保持、明示的な削除が実機で確認できていること。
5. 上流mozcへの差し替えを1回通してあること。
6. 日英判定を調整用ではない評価セットで測り直して、数字と弱いところが文書にあること。
7. Issue #6〜#11が全部、根拠つきで閉じられる状態であること。

Linux版とSteam Frame単体版はこの条件の外です（決定6）。設計書がWindows以外とスタンドアロンヘッドセットをv1の範囲外と明記していて、プラットフォーム境界は将来のために残してある形だからです。Frame単体の試作はOpenVRオーバーレイの表示に成功し、Lepton内のAndroidクリップボードへ直接書く経路の無人self-testも通っています。実験的な別成果物として並行して進めます。

## 互換性の約束

- **ローカルプロトコルv1**は1.0.0で安定と宣言します。任意項目の追加はv1の中で行い、意味を変える変更はv2を並行して立てます。TRIMASELとASTAROTの版がずれても、v1同士なら話せることが約束の本体です。
- **利用者データ**（`%LOCALAPPDATA%\trimasel\`の学習、設定、取得済みモデル）は更新で消しません。形式を変える時は読み込み時の移行を付け、移行できない時は元のファイルを残します。
- **変換サーバーの分離**は約束として維持します。お使いのPCのMozcやMozkeyやGoogle日本語入力のプロファイルと名前付きパイプには触れません。
- 0.xの間は設定項目とメニュー構成を変えて構いません。プロトコルの破壊的変更だけは0.3.0の凍結以降しません。
- 依存とツールは14日ルールです。例外は理由つきで台帳に残します。Zenzのモデル更新ごとにライセンスと固定リビジョンを再確認します。

## 律速と依存の順序

律速はコードではなく実機の順番待ちです。WindowsとSteam Frameの枠が1つしかなく、SERGULATHのリース復旧とI1/S1再測定が先です。TRIMASELの両手確認と装着確認とオフライン初回起動はそのあとに直列で入ります。このロードマップのどの作業も、順番を飛ばして実機を取りに行きません。

プロジェクト同士の依存は3つあります。

1. **SERGULATH**が実機検証の道具です。仮想HMDとコントローラーでの無人試験、オーバーレイの取得、スリープ復帰の自動化が無いと、両手操作の再現性のある確認ができません。I1/S1確認が通ることがTRIMASEL 0.1.0の実質的な前提です。
2. **ASTAROT 0.10.0**がプロトコルの相手です。0.3.0はASTAROT側の入力欄が実際にキーボードを開ける状態に依存します。依存は片方向で、ASTAROTには組み込み第1段が既に入っているため、TRIMASELの公開が遅れてもASTAROTは止まりません。
3. **Decarabia**は将来のモデル取得先になり得ますが、1.0.0より前には寄せません（決定8）。CC-BY-SA-4.0の帰属表示4か所と同意の文面は、どちらにせよTRIMASEL側の責任として残ります。

外の依存ではMozkeyの追従が継続コストです。フォークに隔離パイプとサンドボックス起動とOSS辞書のパッチを抱えているので、上流が動くたびに載せ替えが要ります。0.4.0で上流mozc経路を通しておくのは、このコストが払えなくなった時の逃げ道を実物にしておくためです。
