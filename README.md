<p align="center"><img src="docs/images/trimasel.svg" width="96" alt=""></p>
<h1 align="center">TRIMASEL</h1>
<p align="center">Type Japanese and English in SteamVR with a standalone overlay keyboard for Windows.</p>
<p align="center">
  <a href="https://github.com/kein5/trimasel/actions"><img src="docs/images/ci.svg" alt="CI not configured"></a>
  <a href="LICENSE"><img src="docs/images/license.svg" alt="MIT License"></a>
  <a href="#get-started"><img src="docs/images/platform.svg" alt="Target platform: Windows 10 or later, x64, SteamVR"></a>
</p>
<p align="center">
  <a href="#日本語"><strong>日本語</strong></a> ·
  <a href="#get-started">Get started</a> ·
  <a href="docs/user-guide.md">User guide</a> ·
  <a href="docs/design.md">Design</a>
</p>

![Keyboard preview with 広場 selected in 駅前の広場で and seven conversion candidates above the QWERTY keys](docs/images/preedit_segments.png)

<p align="center"><em>Built-in preview on Linux · <a href="crates/trimasel-ui/src/samples.rs">Sample composition</a> · <a href="#build-from-source">Render it yourself</a></em></p>

> **In development · No published release.** Since 2026-12-09, `trimasel.exe` has included the initial implementations of milestones M1–M6. Tests used Linux and a simulated headset. TRIMASEL remains unverified on Windows with SteamVR.

## Features

- **Type with either hand.** With your headset on, point a controller laser at a QWERTY key. Squeeze the trigger and release it.
- **Mix romaji and English.** TRIMASEL decides which words to convert without changing your OS input mode. Press `英 / あ` once to switch just the word you’re typing. An underline shows your selection.
- **Convert offline.** Kana-to-kanji conversion runs on your PC. You don’t need to register a Windows IME. Your text, field context and learning history stay on your PC.

| Where you type | How text reaches the app |
| --- | --- |
| **Generic** · `汎用` | Focus a Windows text box first. TRIMASEL sends committed text as Unicode keystrokes. Some games ignore this input. |
| **ASTAROT** | An app with a small local receiver can supply field context and receive committed text directly. Check for the `ASTAROT` badge. |

[TRIMASEL](https://github.com/kein5/trimasel) and ASTAROT are independent projects maintained separately. ASTAROT’s first integration uses the conversion engine directly. Its shipping message field does not yet open this keyboard. TRIMASEL doesn’t depend on ASTAROT code or use a microphone. ASTAROT handles voice input.

## Get started

These steps cover the portable test ZIP for Windows 10 or later (x64). To create the ZIP, see [Build from source](#build-from-source).

1. Extract the entire ZIP to a writable folder. Keep `mozc` beside `trimasel.exe`.
2. Start SteamVR and turn on both controllers. Launch `trimasel.exe` as a regular user, then close the dashboard and release both triggers.
3. In Generic mode, focus a text box and wait for `日本語変換オン`. Until it appears, TRIMASEL sends each key as typed.
4. Type `nihon` and press `Space / 変換`. Choose `日本` if it appears. If any text is still uncommitted, press `確定 / Enter`.

**Before entering a password**, commit any text you want to keep. Generic mode cannot detect password fields. Turn on `メニュー` → `パスワードなどを入力する` to discard the draft and disable conversion and learning.

The [user guide](docs/user-guide.md) covers controls, privacy and troubleshooting.

### Build from source

Run these commands from the repository root with Rust `1.100.0`. You need the MSVC linker to build the Windows x64 executable. On Linux, you can run the tests and render the PNG preview without SteamVR or a conversion bundle.

```sh
cargo test --workspace
cargo run -p trimasel-app -- --render-preview target/preview
cargo build --release -p trimasel-app
```

On Windows, the last command produces `target\release\trimasel.exe`.

For Japanese conversion, build the [M1 conversion bundle](docs/m1-conversion-core.md#3-build-and-test) separately. Put its files in a `mozc` folder beside the executable.

Follow [M6 packaging](docs/m6-beta-packaging.md#2-windows-package) to create a ZIP. While notices are pending, use `-AllowPendingNotices` for test packages only.

## Japanese and English word detection

| Measure | Correct cases | Rate |
| --- | ---: | ---: |
| All cases | 362 / 366 | **98.9%** |
| English words recognized | 159 / 161 | **98.8%** |
| Ambiguous short words | 36 / 38 | **94.7%** |
| Mixed words split exactly | 22 / 24 | **91.7%** |

[Recorded M3 evaluation](docs/m3-modeless-romaji.md#7-evaluation-suite) · 2026-12-01 · Linux x86_64 · Rust 1.100.0.

The deterministic tests written while tuning the classifier help catch regressions. Their scores can’t predict accuracy in everyday chat. For example, TRIMASEL converts `hi` at the start of a message to `ひ`.

## Documentation

- [Design](docs/design.md) describes the architecture, interaction and conversion. It also covers Phase 0 verification, milestones and design decisions. [Architecture decision records](docs/adr/README.md) explain individual choices and how to add a record.
- See the implementation and verification notes for [M1 conversion](docs/m1-conversion-core.md), [M2 overlay](docs/m2-overlay.md), [M3 romaji](docs/m3-modeless-romaji.md), [M4 Generic delivery](docs/m4-generic-delivery.md), [M5 local protocol](docs/m5-local-protocol.md) and [M6 Windows packaging](docs/m6-beta-packaging.md).
- The [Contributor guide](AGENTS.md) sets the working rules for contributors and AI agents.

### Name

The display name is `TRIMASEL` and the repository name is `trimasel`. The demon-naming table in [kein5/astarot#689](https://github.com/kein5/astarot/issues/689) links the name to data transformation (alchemy). The name refers to kana-kanji conversion and has no supernatural meaning.

## License and credits

TRIMASEL and its [original English lexicon](docs/m3-modeless-romaji.md#8-english-lexicon-provenance-and-license) use the [MIT License](LICENSE). Third-party components retain their own licenses.

- **Conversion** uses [TRIMASEL’s fork](https://github.com/kein5/mozkey) of [Mozkey](https://github.com/koyasi777/mozkey) (BSD-3-Clause). Upstream [Mozc](https://github.com/google/mozc) is the alternative engine. Mozc’s open-source dictionary includes IPAdic, ICOT and public-domain material.
- **Context correction** is designed to use the optional [Zenz v3.2 small Q5_K_M](https://huggingface.co/Miwa-Keita/zenz-v3.2-small-gguf) model (CC BY-SA 4.0). TRIMASEL downloads the model only with your consent. Restart TRIMASEL after installation. Correction with the packaged scorer still needs verification on Windows.
- **Runtime** components include llama.cpp and OpenVR. TRIMASEL loads OpenVR from SteamVR.

[NOTICE.md](NOTICE.md) lists the Windows package notices and full attributions. The marker `[PENDING: …]` means an entry still needs confirmation. The [license ledger](docs/design.md#6-licence-ledger) records each review before adoption.

---

# 日本語

TRIMASEL は Windows 用の独立したオーバーレイキーボードです。SteamVR で日本語と英語を入力できます。

[導入手順](#導入手順) · [利用者ガイド](docs/user-guide.md#日本語) · [設計](docs/design.md#日本語版) · [キーボードのプレビュー](docs/images/preedit_segments.png)

> **開発中・リリース未公開**。2026-12-09 に M1〜M6 の初期実装を `trimasel.exe` に統合しました。試験には Linux と模擬ヘッドセットを使いました。Windows と SteamVR での動作は未検証です。

## 特長

- **左右どちらの手でも入力**。ヘッドセットを着けたままコントローラーのレーザーを QWERTY 配列のキーに合わせます。トリガーを引いて離すと入力できます。
- **ローマ字と英語を続けて入力**。TRIMASEL がどの語を日本語に変換するか自動で判定します。OS の入力モードを切り替える必要はありません。`英 / あ` を一度押すと入力中の語だけを切り替えられます。選んだ側に下線が付きます。
- **オフラインでかな漢字変換**。Windows に IME として登録する必要はありません。入力した文章、入力欄の文脈、学習履歴はお使いの PC の外には出ません。

| 入力先 | アプリへの文字の渡し方 |
| --- | --- |
| **汎用** | 先に Windows の入力欄にフォーカスを合わせます。確定した文字を Unicode キー入力として送ります。ゲームによっては受け付けないことがあります。 |
| **ASTAROT** | ローカル通信用の小さな受信機能を備えたアプリから入力欄の文脈を受け取り、確定した文字を直接返します。`ASTAROT` の表示を確認してください。 |

[TRIMASEL](https://github.com/kein5/trimasel) と ASTAROT はそれぞれ独立したプロジェクトとして管理しています。ASTAROT の第1段階の統合では変換エンジンを直接使います。配布版のメッセージ欄からはまだこのキーボードを開けません。TRIMASEL は ASTAROT のコードに依存しません。マイクも使いません。音声入力は ASTAROT が担当します。

## 導入手順

Windows 10 以降（x64）向けのテスト用ポータブル ZIP を使う手順です。ZIP を作るには[ソースからのビルド](#ソースからのビルド)を参照してください。

1. 書き込み可能なフォルダーに ZIP の中身をすべて展開します。`mozc` は `trimasel.exe` と同じ階層に置きます。
2. SteamVR を起動して両方のコントローラーの電源を入れます。次に通常の権限で `trimasel.exe` を起動します。ダッシュボードを閉じて両手のトリガーを一度離します。
3. 汎用モードで入力欄にフォーカスを合わせます。`日本語変換オン` と表示されるまで待ちます。それまでは打ったキーがそのまま入力されます。
4. `nihon` と入力して `Space / 変換` を押します。候補に `日本` があれば選びます。未確定の文字が残っていれば `確定 / Enter` を押します。

**パスワードを入力する前に**、残したい下書きを確定してください。 汎用モードではパスワード欄を検出できません。`メニュー` → `パスワードなどを入力する` をオンにすると、下書きが破棄されて変換と学習が止まります。

操作方法やプライバシー、トラブル対処は[利用者ガイド](docs/user-guide.md#日本語)にまとめています。

### ソースからのビルド

Rust `1.100.0` を使ってリポジトリのルートで次のコマンドを実行します。Windows x64 の実行ファイルを作るには MSVC リンカーが必要です。Linux では SteamVR や変換バンドルがなくてもテストを実行でき、PNG プレビューも出力できます。

```sh
cargo test --workspace
cargo run -p trimasel-app -- --render-preview target/preview
cargo build --release -p trimasel-app
```

Windows では最後のコマンドで `target\release\trimasel.exe` が生成されます。

日本語変換を使う場合は [M1 の変換バンドル](docs/m1-conversion-core.md#3-ビルドと試験)を別途作ります。バンドルの中身は実行ファイルと同じ階層の `mozc` フォルダーに置きます。

ZIP を作るときは [M6 のパッケージ手順](docs/m6-beta-packaging.md#日本語)に従います。帰属表示に未確認項目がある間は `-AllowPendingNotices` をテスト用の ZIP に限って使います。

## 日本語と英語の判定結果

| 評価項目 | 正解数 / 件数 | 正解率 |
| --- | ---: | ---: |
| 全体 | 362 / 366 | **98.9%** |
| 英単語を英語と判定 | 159 / 161 | **98.8%** |
| 判定が難しい短い語 | 36 / 38 | **94.7%** |
| 日英混在の語を正しく分割 | 22 / 24 | **91.7%** |

[M3 の評価記録](docs/m3-modeless-romaji.md#7-評価スイート) · 2026-12-01 · Linux x86_64 · Rust 1.100.0。

判定処理の調整に使った固定のテストケースで変更による精度の低下を調べています。この結果から日常のチャットでの正解率は分かりません。例えば文頭の `hi` は `ひ` と判定されます。

## 文書

- [設計書](docs/design.md#日本語版)では構成や操作、変換の仕組みを説明しています。フェーズ 0 の検証計画やマイルストーン、設計判断も載せています。[設計判断記録](docs/adr/README.md#日本語)では各判断の背景と記録の追加方法を説明しています。
- 各段階の実装内容と検証状況を記録しています。 [M1 変換](docs/m1-conversion-core.md#日本語) · [M2 オーバーレイ](docs/m2-overlay.md#日本語) · [M3 ローマ字入力](docs/m3-modeless-romaji.md#日本語) · [M4 汎用モード](docs/m4-generic-delivery.md#日本語) · [M5 ローカルプロトコル](docs/m5-local-protocol.md#日本語) · [M6 Windows パッケージ](docs/m6-beta-packaging.md#日本語)
- [作業規約](AGENTS.md#日本語)には開発者と AI エージェントが守るルールをまとめています。

### 名称について

表示名は `TRIMASEL`、リポジトリ名は `trimasel` です。[kein5/astarot#689](https://github.com/kein5/astarot/issues/689) の悪魔名一覧ではデータ変換（錬金術）に TRIMASEL という名前が対応しています。かな漢字変換にちなんでこの名前を選びました。名称に超自然的な意味はありません。

## ライセンスと帰属表示

TRIMASEL と[独自の英単語リスト](docs/m3-modeless-romaji.md#8-英単語リストの出典とライセンス)は [MIT ライセンス](LICENSE) です。外部のコンポーネントにはそれぞれのライセンスが適用されます。

- **変換エンジン**には [Mozkey](https://github.com/koyasi777/mozkey) の [TRIMASEL 向けフォーク](https://github.com/kein5/mozkey)（BSD-3-Clause）を使います。代替候補は上流の [Mozc](https://github.com/google/mozc) です。Mozc のオープンソース辞書には IPAdic や ICOT の条件が適用されるデータが含まれます。パブリックドメインのデータも含まれます。
- **文脈補正**は任意の [Zenz v3.2 small Q5_K_M](https://huggingface.co/Miwa-Keita/zenz-v3.2-small-gguf)（CC BY-SA 4.0）を使う設計です。ダウンロードには同意が必要です。導入後に TRIMASEL を再起動してください。配布用スコアラーでの補正は Windows 実機で未検証です。
- **実行時**には llama.cpp や OpenVR を利用します。OpenVR は SteamVR から読み込みます。

Windows パッケージの表記と帰属情報の全文は [NOTICE.md](NOTICE.md#日本語) にあります。`[PENDING: …]` は確認中の項目です。各コンポーネントの採用前にライセンスを確認し、結果を[ライセンス台帳](docs/design.md#6-ライセンス台帳)に記録します。
