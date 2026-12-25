<h1 align="center">
  <a name="trimasel"></a>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/brand/logo-horizontal-dark.png">
    <img src="docs/brand/logo-horizontal-light.png" width="600" alt="TRIMASEL">
  </picture>
</h1>

<p align="center"> <strong>Type Japanese and English in SteamVR</strong> &nbsp;·&nbsp; A standalone overlay keyboard for Windows </p>

<p align="center"> <a href="#日本語"><strong>日本語</strong></a> &nbsp;·&nbsp; <a href="#get-started">Get started</a> &nbsp;·&nbsp; <a href="#build-from-source">Build from source</a> &nbsp;·&nbsp; <a href="docs/user-guide.md">User guide</a> &nbsp;·&nbsp; <a href="docs/design.md">Design</a> </p>

<p align="center"> <a href="#get-started"><img src="docs/images/platform.svg" alt="Windows 10 or later, x64, SteamVR"></a> <a href="LICENSE"><img src="docs/images/license.svg" alt="MIT License"></a> </p>

[![Keyboard preview with 広場 selected in 駅前の広場で and seven conversion candidates above the QWERTY keys](docs/images/preedit_segments.png)](docs/images/preedit_segments.png)

<p align="center"> 駅前の<kbd>広場</kbd>で &nbsp;·&nbsp; The seven choices above the keys are for the selected word, <strong>広場</strong>.<br> <a href="crates/trimasel-ui/src/samples.rs">Linux preview sample</a> &nbsp;·&nbsp; <a href="#build-from-source">Render the preview</a> </p>

> **In development. No published release yet.** Windows tests confirmed Japanese conversion and a visible keyboard overlay in SteamVR. Two-handed input and readability while wearing the headset remain unverified. [Check app compatibility](docs/m4-generic-delivery.md#6-compatibility-matrix) before typing. Notepad can corrupt emoji and some kanji.

## Features

Point either controller's laser at a QWERTY key, then squeeze and release the trigger. You can keep your headset on and type romaji and English without switching your OS input mode.

TRIMASEL decides which words to convert. The underline on <kbd>英 / あ</kbd> shows which language it chose. Press the key once to switch just the current word.

Kana-to-kanji conversion runs offline on your PC. You don't need to register a Windows IME. Your text, field context and learning history stay on your PC.

| Where you type | How text reaches the app |
| --- | --- |
| **Generic** · `汎用` | Focus a Windows text box first. TRIMASEL sends committed text as Unicode keystrokes. Some games ignore this input. |
| **ASTAROT** | An app with a small local receiver can supply field context and receive committed text directly. Check for the `ASTAROT` badge. |

[TRIMASEL](https://github.com/kein5/trimasel) and ASTAROT are independent projects maintained separately. ASTAROT's first integration uses the conversion engine directly. Its shipping message field does not yet open this keyboard. TRIMASEL doesn't depend on ASTAROT code or use a microphone. ASTAROT handles voice input.

## Get started

These steps cover the portable test ZIP for Windows 10 or later (x64). To create the ZIP, see [Build from source](#build-from-source).

1. Extract the entire ZIP to a writable folder. Keep `mozc` beside `trimasel.exe`.
2. Start SteamVR and turn on both controllers. Run `trimasel.exe` as a regular user. Close the dashboard and release both triggers.
3. In Generic mode, focus a text box. Wait for `日本語変換オン`. Until then, each key goes through as typed.

### Try typing 日本

<p align="center"> <kbd>n</kbd> <kbd>i</kbd> <kbd>h</kbd> <kbd>o</kbd> <kbd>n</kbd> &nbsp;→&nbsp; <kbd>Space / 変換</kbd> &nbsp;→&nbsp; <strong>日本</strong> </p>

Type `nihon` and press <kbd>Space / 変換</kbd>. Choose `日本` if it appears. Press <kbd>確定 / Enter</kbd> only if you still have uncommitted text.

> **Generic mode cannot detect password fields.** Before typing a password, commit any draft you want to keep. Turn on <kbd>メニュー</kbd> → <kbd>パスワードなどを入力する</kbd>. This discards the draft and disables conversion and learning.

The [user guide](docs/user-guide.md) covers controls, privacy and troubleshooting.

### Build from source

With [mise](https://mise.jdx.dev/) activated in your shell, run these commands from the repository root. [mise.toml](mise.toml) selects the Rust toolchain. You need the MSVC linker to build the Windows x64 executable. On Linux, you can run the tests and render the PNG preview without SteamVR or a conversion bundle.

```sh
mise trust
mise install rust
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
| All cases | 390 / 394 | **99.0%** |
| English words recognized | 168 / 170 | **98.8%** |
| Ambiguous short words | 36 / 38 | **94.7%** |
| Mixed words split exactly | 26 / 28 | **92.9%** |

[Recorded M3 evaluation](docs/m3-modeless-romaji.md#7-evaluation-suite) · 2026-12-24 · Linux x86_64 · Rust 1.100.1.

The deterministic tests written while tuning the classifier help catch regressions. Their scores can't predict accuracy in everyday chat. For example, TRIMASEL converts `hi` at the start of a message to `ひ`.

## Documentation

[Design](docs/design.md) covers the architecture, controls, conversion, Phase 0 verification, milestones and design decisions. The [architecture decision records](docs/adr/README.md) explain individual choices and how to add a record.

Implementation and test notes by milestone

| Input and conversion | Delivery and packaging |
| --- | --- |
| [M1 · Conversion engine](docs/m1-conversion-core.md) | [M4 · Generic delivery](docs/m4-generic-delivery.md) |
| [M2 · SteamVR overlay](docs/m2-overlay.md) | [M5 · Local protocol](docs/m5-local-protocol.md) |
| [M3 · Romaji detection](docs/m3-modeless-romaji.md) | [M6 · Windows packaging](docs/m6-beta-packaging.md) |

[Contributor and AI agent guide](AGENTS.md) · [CI runs](https://github.com/kein5/trimasel/actions)

### Name

The display name is `TRIMASEL` and the repository name is `trimasel`. The demon-naming table in [kein5/astarot#689](https://github.com/kein5/astarot/issues/689) links the name to data transformation (alchemy). The name refers to kana-kanji conversion and has no supernatural meaning.

## License and credits

TRIMASEL and its [original English lexicon](docs/m3-modeless-romaji.md#8-english-lexicon-provenance-and-license) use the [MIT License](LICENSE). Third-party components retain their own licenses.

- **Conversion** uses [TRIMASEL's fork](https://github.com/kein5/mozkey) of [Mozkey](https://github.com/koyasi777/mozkey) (BSD-3-Clause). Upstream [Mozc](https://github.com/google/mozc) is the alternative engine. Mozc's open-source dictionary includes IPAdic, ICOT and public-domain material.
- **Context correction** is designed to use the optional [Zenz v3.2 small Q5_K_M](https://huggingface.co/Miwa-Keita/zenz-v3.2-small-gguf) model (CC BY-SA 4.0). TRIMASEL downloads the model only with your consent. Restart TRIMASEL after installation. In a Windows test with the packaged scorer, あつい converted to 熱い for tea and 暑い for air temperature.
- **Runtime** components include llama.cpp and OpenVR. TRIMASEL loads OpenVR from SteamVR.

[NOTICE.md](NOTICE.md) lists the Windows package notices and full attributions. The marker `[PENDING: …]` means an entry still needs confirmation. The [license ledger](docs/design.md#6-licence-ledger) records each review before adoption.

---

# 日本語

<p align="center"> <strong>SteamVRで日本語と英語を入力</strong><br> TRIMASELはWindows用の独立したオーバーレイキーボードです。 </p>

<p align="center"> <a href="#導入手順">導入手順</a> &nbsp;·&nbsp; <a href="#ソースからのビルド">ソースからのビルド</a> &nbsp;·&nbsp; <a href="docs/user-guide.md#日本語">利用者ガイド</a> &nbsp;·&nbsp; <a href="docs/design.md#日本語版">設計</a> </p>

[![「駅前の広場で」の「広場」を選択し、QWERTY配列のキーの上に7つの変換候補を表示した画面](docs/images/preedit_segments.png)](docs/images/preedit_segments.png)

<p align="center"> 駅前の<kbd>広場</kbd>で &nbsp;·&nbsp; キーの上に並んでいるのは「広場」の変換候補です。<br> <a href="crates/trimasel-ui/src/samples.rs">Linuxでの表示例に使ったデータ</a> &nbsp;·&nbsp; <a href="#ソースからのビルド">プレビューの出力方法</a> </p>

> **開発中・リリース未公開**　Windowsで日本語変換とSteamVR上のキーボード表示を確認しました。両手での操作とヘッドセット装着時の読みやすさは未検証です。メモ帳では絵文字や一部の漢字が文字化けすることがあります。入力前に[アプリごとの確認結果](docs/m4-generic-delivery.md#日本語)をご覧ください。

## 特長

左右どちらかのコントローラーのレーザーをQWERTY配列のキーに合わせ、トリガーを引いて離すと入力できます。ヘッドセットを着けたままローマ字と英語を続けて打てます。OSの入力モードの切り替えは不要です。

どの語を日本語に変換するかはTRIMASELが自動で判定します。判定結果の目印は<kbd>英 / あ</kbd>の下線です。このキーを一度押すと入力中の語だけを切り替えられます。

かな漢字変換はオフラインで利用できます。WindowsにIMEとして登録する必要はありません。入力した文章や入力欄の文脈、学習履歴はお使いのPCの外に出ません。

| 入力先 | アプリへの文字の渡し方 |
| --- | --- |
| **汎用** | 先にWindowsの入力欄にフォーカスを合わせます。確定した文字をUnicodeキー入力として送ります。ゲームによっては受け付けないことがあります。 |
| **ASTAROT** | ローカル通信用の小さな受信機能を備えたアプリから入力欄の文脈を受け取り、確定した文字を直接返します。`ASTAROT`の表示を確認してください。 |

[TRIMASEL](https://github.com/kein5/trimasel)とASTAROTはそれぞれ独立したプロジェクトとして管理しています。ASTAROTの第1段階の統合では変換エンジンを直接使います。配布版のメッセージ欄からはまだこのキーボードを開けません。TRIMASELはASTAROTのコードに依存しません。マイクも使いません。音声入力はASTAROTが担当します。

## 導入手順

Windows 10以降（x64）向けのテスト用ポータブルZIPを使う手順です。ZIPを作るには[ソースからのビルド](#ソースからのビルド)を参照してください。

1. 書き込み可能なフォルダーにZIPの中身をすべて展開します。`mozc`は`trimasel.exe`と同じ階層に置きます。
2. SteamVRを起動して両方のコントローラーの電源を入れます。次に通常の権限で`trimasel.exe`を起動します。ダッシュボードを閉じて両手のトリガーを一度離します。
3. 汎用モードで入力欄にフォーカスを合わせます。`日本語変換オン`と表示されるまで待ちます。それまでは打ったキーがそのまま入力されます。

### 「日本」と入力する

<p align="center"> <kbd>n</kbd> <kbd>i</kbd> <kbd>h</kbd> <kbd>o</kbd> <kbd>n</kbd> &nbsp;→&nbsp; <kbd>Space / 変換</kbd> &nbsp;→&nbsp; <strong>日本</strong> </p>

`nihon`と入力して<kbd>Space / 変換</kbd>を押します。候補に「日本」があれば選びます。未確定の文字が残っている場合だけ<kbd>確定 / Enter</kbd>を押してください。

> **パスワードを入力する前に**　汎用モードではパスワード欄を検出できません。残したい下書きは先に確定してください。<kbd>メニュー</kbd> → <kbd>パスワードなどを入力する</kbd>をオンにすると、下書きを破棄して変換と学習を止めます。

操作方法やプライバシー、トラブル対処は[利用者ガイド](docs/user-guide.md#日本語)にまとめています。

### ソースからのビルド

シェルで[mise](https://mise.jdx.dev/)を有効にし、リポジトリのルートで次のコマンドを実行します。Rustの版は[mise.toml](mise.toml)で指定しています。Windows x64の実行ファイルを作るにはMSVCリンカーが必要です。LinuxではSteamVRや変換バンドルがなくてもテストを実行でき、PNGプレビューも出力できます。

```sh
mise trust
mise install rust
cargo test --workspace
cargo run -p trimasel-app -- --render-preview target/preview
cargo build --release -p trimasel-app
```

Windowsでは最後のコマンドで`target\release\trimasel.exe`が生成されます。

日本語変換には別途ビルドした[M1の変換バンドル](docs/m1-conversion-core.md#3-ビルドと試験)が必要です。バンドルの中身は実行ファイルと同じ階層の`mozc`フォルダーに置きます。

ZIPを作るときは[M6のパッケージ手順](docs/m6-beta-packaging.md#日本語)に従います。帰属表示に未確認項目がある間、`-AllowPendingNotices`を使えるのはテスト用のZIPだけです。

## 日本語と英語の判定結果

| 評価項目 | 正解数 / 件数 | 正解率 |
| --- | ---: | ---: |
| 全体 | 390 / 394 | **99.0%** |
| 英単語を英語と判定 | 168 / 170 | **98.8%** |
| 判定が難しい短い語 | 36 / 38 | **94.7%** |
| 日英混在の語を正しく分割 | 26 / 28 | **92.9%** |

[M3の評価記録](docs/m3-modeless-romaji.md#7-評価スイート) · 2026-12-24 · Linux x86_64 · Rust 1.100.1。

判定処理の調整に使った固定のテストケースで変更による精度の低下を調べています。この結果から日常のチャットでの正解率は分かりません。例えば文頭の`hi`は`ひ`と判定されます。

## 文書

[設計書](docs/design.md#日本語版)では構成や操作、変換の仕組みを説明しています。フェーズ0の検証計画やマイルストーン、設計判断もこの設計書の一部です。[設計判断記録](docs/adr/README.md#日本語)では各判断の背景と記録の追加方法を説明しています。

各段階の実装内容と検証状況

| 入力と変換 | 文字の送信と配布 |
| --- | --- |
| [M1・変換エンジン](docs/m1-conversion-core.md#日本語) | [M4・汎用モード](docs/m4-generic-delivery.md#日本語) |
| [M2・オーバーレイ](docs/m2-overlay.md#日本語) | [M5・ローカルプロトコル](docs/m5-local-protocol.md#日本語) |
| [M3・ローマ字入力](docs/m3-modeless-romaji.md#日本語) | [M6・Windowsパッケージ](docs/m6-beta-packaging.md#日本語) |

[開発者とAIエージェントの作業規約](AGENTS.md#日本語) · [CIの実行履歴](https://github.com/kein5/trimasel/actions)

### 名称について

表示名は`TRIMASEL`、リポジトリ名は`trimasel`です。[kein5/astarot#689](https://github.com/kein5/astarot/issues/689)の悪魔名一覧ではデータ変換（錬金術）にTRIMASELという名前が対応しています。かな漢字変換にちなんでこの名前を選びました。名称に超自然的な意味はありません。

## ライセンスと帰属表示

TRIMASELと[独自の英単語リスト](docs/m3-modeless-romaji.md#8-英単語リストの出典とライセンス)は[MITライセンス](LICENSE)です。外部のコンポーネントにはそれぞれのライセンスが適用されます。

- **変換エンジン**には[Mozkey](https://github.com/koyasi777/mozkey)の[TRIMASEL向けフォーク](https://github.com/kein5/mozkey)（BSD-3-Clause）を使います。代替候補は上流の[Mozc](https://github.com/google/mozc)です。Mozcのオープンソース辞書にはIPAdicやICOTの条件が適用されるデータが含まれます。パブリックドメインのデータも含まれます。
- **文脈補正**は任意の[Zenz v3.2 small Q5_K_M](https://huggingface.co/Miwa-Keita/zenz-v3.2-small-gguf)（CC BY-SA 4.0）を使う設計です。ダウンロードには同意が必要です。導入後にTRIMASELを再起動してください。Windowsで配布用の構成を試すと、「あつい」はお茶の話では「熱い」に、気温の話では「暑い」に変換されました。
- **実行時**にはllama.cppやOpenVRを利用します。OpenVRはSteamVRから読み込みます。

Windowsパッケージの表記と帰属情報の全文は[NOTICE.md](NOTICE.md#日本語)にあります。`[PENDING: …]`は確認中の項目です。各コンポーネントの採用前にライセンスを確認し、結果を[ライセンス台帳](docs/design.md#6-ライセンス台帳)に記録します。
