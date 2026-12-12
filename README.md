# TRIMASEL

A standalone SteamVR overlay keyboard for Japanese text input on Windows.

[日本語](#日本語)

> Status: in development (2026-12-09). This repository contains the design documents and the code from the first work packages of milestones M1 to M6: the conversion core, the SteamVR keyboard overlay, the no-mode-switch romaji layer, Generic mode delivery, the ASTAROT local protocol, and Windows beta packaging. Since 2026-12-09 `trimasel.exe` connects these parts; this connection has not been checked on Windows with SteamVR yet. No release has been published yet. The notes for each milestone list what has been checked and what has not.

## What TRIMASEL does

TRIMASEL lets you type Japanese and English text inside SteamVR without removing your headset or switching OS input modes.

- **Laser romaji input**: point a VR controller laser at an on-screen QWERTY overlay and type in romaji.
- **No manual mode switching**: keep typing without toggling between Japanese and English modes; the conversion layer determines what becomes Japanese and what remains English, with a one-press override when you want to change a word.
- **On-device kana-kanji conversion**: runs a local conversion engine (first candidate: the [Mozkey](https://github.com/koyasi777/mozkey) fork of [Mozc](https://github.com/google/mozc) with local Zenz neural context correction; fallback: upstream Mozc) without registering as a Windows OS IME. Typed text never leaves your PC.
- **Two delivery modes**:
  - **ASTAROT mode**: exchanges field context and committed text over a local protocol with applications that implement the thin receiver, starting with ASTAROT.
  - **Generic mode**: delivers committed text as Unicode keyboard input to the focused Windows application, for VR apps that do not integrate the local protocol.

## Relationship to ASTAROT

TRIMASEL is an independent project in [kein5/trimasel](https://github.com/kein5/trimasel) and is not part of ASTAROT.

- ASTAROT is TRIMASEL's first consumer, not its owner.
- TRIMASEL does not depend on ASTAROT's code.
- Voice input remains ASTAROT's responsibility; TRIMASEL handles typing only and includes no microphone pipeline.

## Documents

- [User guide](docs/user-guide.md) for installation, SteamVR controls, typing and troubleshooting.
- [docs/design.md](docs/design.md): architecture, UX design, conversion strategy, license ledger, Phase 0 verification plan, milestones, and recorded design decisions.
- [docs/m1-conversion-core.md](docs/m1-conversion-core.md) to [docs/m6-beta-packaging.md](docs/m6-beta-packaging.md): what each milestone's work package built and how it was checked.
- [docs/adr/](docs/adr/README.md): architecture decision records, and how to add one.
- [NOTICE.md](NOTICE.md): third-party notices for the Windows package.
- [AGENTS.md](AGENTS.md): working rules for contributors and AI agents on this repository.

## Naming

The display name is `TRIMASEL` and the repository name is `trimasel`. The name comes from the demon-naming table recorded in [kein5/astarot#689](https://github.com/kein5/astarot/issues/689), where it is associated with data transformation (alchemy), matching kana-kanji conversion. The name is a label only and implies nothing supernatural.

## License

TRIMASEL is licensed under the MIT License. See [LICENSE](LICENSE).

Third-party components that TRIMASEL bundles or uses at run time (such as Mozc/Mozkey, the Zenz model, llama.cpp, and OpenVR) keep their own licenses. [NOTICE.md](NOTICE.md) reproduces the notices for the Windows package; items marked `[PENDING]` there are not confirmed yet. The license ledger in [docs/design.md](docs/design.md) records how each component was checked, and a new component is checked and recorded before it is adopted.

---

# 日本語

Windows上のSteamVRで日本語を入力するための、独立したオーバーレイキーボードです。

> 状態: 開発中（2026-12-09時点）。このリポジトリには、設計文書と、マイルストーンM1〜M6の最初の作業パッケージのコード（変換の中核、SteamVRのキーボードオーバーレイ、モード切替なしのローマ字入力、汎用モードの文字送出、ASTAROTローカルプロトコル、Windows向けベータ版のパッケージ作成）があります。2026-12-09から`trimasel.exe`がこれらをつないでいますが、SteamVRが動くWindowsではこの接続をまだ確認していません。リリースはまだ公開していません。確認した事項と確認していない事項は、各マイルストーンの記録に書いています。

## TRIMASELでできること

ヘッドセットを外したり、OSの入力モードを切り替えたりせずに、SteamVRの中で日本語と英語を入力できます。

- **レーザーによるローマ字入力**: VRコントローラーのレーザーで画面上のQWERTY配列を押し、ローマ字で入力します。
- **モード切替なしの入力体験**: 日本語と英語のモードを手動で切り替えずに打ち続けられます。変換側が日本語にする箇所と英語のまま残す箇所を判断し、意図と違う語は1回の操作で切り替えられます。
- **端末内完結のかな漢字変換**: ローカルの変換エンジン（第1候補はローカルのZenz文脈補正を備えた[Mozc](https://github.com/google/mozc)のフォーク[Mozkey](https://github.com/koyasi777/mozkey)、代替候補は上流Mozc）を動かします。WindowsのOS IMEとしては登録しません。入力した文章はお使いのPCの外へ送信しません。
- **2つの出力モード**:
  - **ASTAROTモード**: 薄い受信側を実装したアプリ（最初の利用先はASTAROT）とローカルのプロトコルで通信し、入力欄の文脈の受け取りと確定文字の返却を行います。
  - **汎用モード**: ローカルプロトコルに対応しないVRアプリ向けに、フォーカス中のWindowsアプリへUnicodeキー入力として確定文字を送ります。

## ASTAROTとの関係

TRIMASELは[kein5/trimasel](https://github.com/kein5/trimasel)で管理する独立したプロジェクトであり、ASTAROTの一部ではありません。

- ASTAROTはTRIMASELの最初の利用者であり、所有者ではありません。
- TRIMASELはASTAROTのコードに依存しません。
- 音声入力は引き続きASTAROTの役割です。TRIMASELはキーボード入力だけを担当し、マイクの処理経路は持ちません。

## 文書

- [利用者ガイド](docs/user-guide.md#日本語)で、導入、SteamVRでの操作、入力方法、トラブル対処を説明します。
- [docs/design.md](docs/design.md): アーキテクチャ、UX設計、変換の設計、ライセンス台帳、フェーズ0検証計画、マイルストーン、設計判断の記録。
- [docs/m1-conversion-core.md](docs/m1-conversion-core.md)〜[docs/m6-beta-packaging.md](docs/m6-beta-packaging.md): 各マイルストーンの作業パッケージで作ったものと、その確認方法。
- [docs/adr/](docs/adr/README.md): 設計判断記録（ADR）と、その追加方法。
- [NOTICE.md](NOTICE.md): Windows向けパッケージに含まれるサードパーティ製コンポーネントの表記。
- [AGENTS.md](AGENTS.md): このリポジトリにおける開発者とAIエージェントの作業規約。

## 名称について

表示名は`TRIMASEL`、リポジトリ名は`trimasel`です。名称は[kein5/astarot#689](https://github.com/kein5/astarot/issues/689)に記録された悪魔名一覧に由来し、データ変換（錬金術）の連想がかな漢字変換の役割に合致することから選びました。ラベルとして用いるだけで、超自然的な意味合いはありません。

## ライセンス

TRIMASELはMITライセンスの下で公開しています。詳細は[LICENSE](LICENSE)を参照してください。

TRIMASELが同梱または実行時に利用するサードパーティ製コンポーネント（Mozc/Mozkey、Zenzモデル、llama.cpp、OpenVRなど）は、それぞれのライセンスに従います。Windows向けパッケージに必要な表記は[NOTICE.md](NOTICE.md)に載せており、`[PENDING]`の付いた項目はまだ確認中です。各コンポーネントの確認内容は[docs/design.md](docs/design.md)のライセンス台帳に記録しており、新しいコンポーネントは採用する前に確認して記録します。
