# TRIMASEL roadmap: 0.1.0 to 1.0.0

Status: decided by the maintainer on 2026-12-19 (eight questions, every recommendation adopted, no free-text additions). Authoritative language: English; the Japanese edition follows in the same file ([日本語](#日本語)).

Versions are cut by what has been verified, not by date. No release dates are promised. This document records the version plan and the decisions behind it. The [design specification](design.md) remains the baseline for architecture and for design decisions D1–D16.

## Decisions of 2026-12-19

1. **Version cuts follow this roadmap.** 0.1.0 through 0.5.0 each have one theme, described below. 0.6 and later are not filled in advance.
2. **0.1.0 waits for three hardware checks.** Two-handed typing, readability and comfort while wearing the headset, and a first launch with the network disconnected must pass before publication. The wearing check is the maintainer's own step, because readability and fatigue cannot be measured unattended.
3. **`main` is created from the 0.1.0 integration commit.** The stable branch appears for the first time at 0.1.0, taken from the approved integration commit rather than tagging `develop` alone. This matches the branch policy in `AGENTS.md`.
4. **A clipboard fallback is decided again only after the VRChat result.** Generic mode stays SendInput-only (D7). If testing in an isolated VRChat field shows that text does not arrive, the clipboard alternative goes back to the maintainer as a fresh decision. Nothing is pre-approved.
5. **Protocol v1 freezes after the 0.3.0 end-to-end check.** The freeze waits until a real ASTAROT VR field has opened the keyboard and received committed text. Optional fields can still be added inside v1 afterwards, because unknown fields are ignored.
6. **The standalone Steam Frame build runs in parallel as an experimental separate artifact.** It is not a 1.0.0 condition. The Linux build is also outside 1.0.0.
7. **Distribution is the portable ZIP only.** No installer is added, and no self-update either. Updating means replacing the extracted folder.
8. **TRIMASEL keeps its own Zenz download through 1.0.0.** The pinned revision, SHA-256 check, and consent screen stay in this repository. Moving model retrieval to Decarabia is reconsidered only after 1.0.0.

## Where things stand

M1–M6 are all in `develop`, and `trimasel.exe` connects them: the conversion core, the SteamVR overlay with two laser pointers, no-mode-switch Japanese-English detection (379 of 383 on the evaluation set), Generic mode over SendInput, the versioned local protocol v1, and the Windows portable ZIP with the consent flow and notices. The Mozkey migration is also done. PR #227 moved the bundle directly to Mozkey v1.4.0 on 2026-12-18 under an approved exception to the 14-day rule, so the migration is not what 0.1.0 waits for.

Issues #6–#11 stay open because verification gates remain, not because implementation is missing. #6 and #8 are candidates for closure after independent verification. #7 needs tracked hands and the wearing check, #9 needs per-app delivery and focus, #10 needs a real ASTAROT VR field, and #11 needs offline setup and removal in VR. Draft PR #228 holds the 0.1.0 notes, the changelog, and the compatibility and installation evidence. The compatibility matrix in [m4-generic-delivery.md](m4-generic-delivery.md) still has six empty rows: Notepad, Chromium-based browsers, Firefox, Discord, VRChat, and administrator windows.

Two pull requests stay out of every version below. #43 is never merged, because measurement on 2026-12-14 showed that even 30 ms spacing does not save long input from Notepad corruption. #45 (`windows-sys` 0.61.2 to 0.101.0) stays held.

## Versions

### 0.1.0 — first public release (Windows, portable ZIP)

The contents are the current `develop`. The cut condition is the three hardware checks from decision 2: two-handed typing works, candidates stay readable and comfortable while wearing the headset, and basic conversion works on a first launch with the network disconnected. The procedure and pass criteria live in [0.1.0-hardware-checks.md](0.1.0-hardware-checks.md). Notepad corruption of emoji and supplementary-plane characters goes into the notes as a known limitation. `main` is created from the integration commit at this point (decision 3).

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
2. **0.1.0は実機の3点を通してから公開します。** 両手で打てること、装着して候補が読めて疲れないこと、通信を切った初回起動で基本変換が動くことが条件です。読みやすさと疲れは無人では測れないため、装着確認は保守担当者自身の手番です。
3. **`main`は0.1.0の統合コミットから作ります。** 安定版ブランチは0.1.0で初めて作り、`develop`だけにタグを付けるのではなく承認済みの統合コミットから取ります。`AGENTS.md`のブランチ規約に合わせた形です。
4. **クリップボード代替はVRChatの結果を見てから再判断します。** 汎用モードはSendInputのみのままです（D7）。隔離したVRChatの入力欄で文字が届かないと分かれば、クリップボード案は新しい判断として保守担当者へ戻ります。先回りの承認はありません。
5. **プロトコルv1は0.3.0の通し確認のあとで凍結します。** ASTAROTの実際のVR入力欄がキーボードを開き、確定文字を受け取るところまで確かめてから凍結します。知らない項目を無視する仕様なので、任意項目の追加は凍結後もv1の中でできます。
6. **Steam Frame単体版は実験的な別成果物として並行します。** 1.0.0の条件には入れません。Linux版も1.0.0の外です。
7. **配布はポータブルZIPのみです。** インストーラーも自己更新も足しません。更新は展開したフォルダーの入れ替えで行います。
8. **Zenzの取得は1.0.0まで自前のままです。** 固定リビジョン、SHA-256照合、同意画面はこのリポジトリが持ち続けます。Decarabiaへの寄せは1.0.0のあとで再検討します。

## いまの実物

M1〜M6は全部`develop`に入っていて、`trimasel.exe`がそれらをつないでいます。変換コア、両手レーザーのSteamVRオーバーレイ、モード切替なしの日英判定（評価セットで379/383）、SendInputの汎用モード、版管理つきローカルプロトコルv1、同意フローとNOTICEつきのWindowsポータブルZIPです。Mozkey移行も終わっています。2026-12-18に14日ルールの例外が承認され、PR #227がMozkey v1.4.0への直接移行として入ったため、0.1.0が待つのは移行ではありません。

Issue #6〜#11が開いたままなのは実装が無いからではなく、検証の関門が残っているからです。#6と#8は独立検証のあとで完了候補です。#7は両手と装着確認、#9はアプリ別の到達とフォーカス、#10はASTAROTのVR入力欄、#11はオフライン導入とVRでの削除が残っています。ドラフトPR #228には0.1.0のノート、変更履歴、互換性と導入の記録が用意されています。[m4-generic-delivery.md](m4-generic-delivery.md#日本語)の互換性検証表は、メモ帳、Chromium系、Firefox、Discord、VRChat、管理者権限の窓の6行ともまだ空欄です。

2つのPRは下のどの版にも入れません。#43は絶対にマージしません。2026-12-14の実測で、30ms間隔でも長い入力の文字化けを救えないことが出ているためです。#45（`windows-sys` 0.61.2→0.101.0）は保留のままです。

## 版の切り方

### 0.1.0 — 最初の公開版（Windows、ポータブルZIP）

中身は今の`develop`のままです。切る条件は決定2の実機3点で、両手で打てること、装着して候補が読めて疲れないこと、通信を切った初回起動で基本変換が動くことです。手順と合格条件は[0.1.0-hardware-checks.md](0.1.0-hardware-checks.md#日本語)に置きます。メモ帳の絵文字と補助平面の文字化けは既知の制約としてノートに明記します。`main`はこの時に統合コミットから作ります（決定3）。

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
