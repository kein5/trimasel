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

> **In development · No published release.** Since 2026-12-09, `trimasel.exe` connects the first implementations from milestones M1–M6. Windows operation with SteamVR is unverified. Testing so far used Linux and a simulated headset.

## Features

- **Type with either hand.** Keep your headset on, point a controller laser at a QWERTY key and squeeze and release the trigger.
- **Mix romaji and English.** TRIMASEL decides which words to convert without changing your OS input mode. Press `英 / あ` once to change the current word. The underline shows your choice.
- **Convert offline.** Kana-to-kanji conversion runs on your PC without registering a Windows IME. Typed text, field context and learning history stay on your PC.

| Where you type | How text reaches the app |
| --- | --- |
| **Generic** · `汎用` | Focus a Windows text box first. TRIMASEL sends committed text as Unicode keystrokes. Some games ignore this input. |
| **ASTAROT** | An app with a small local receiver can supply field context and receive committed text directly. Check for the `ASTAROT` badge. |

[TRIMASEL](https://github.com/kein5/trimasel) is independent of ASTAROT. ASTAROT is the first client of the protocol. The two projects are independently maintained. The keyboard has no dependency on ASTAROT code and uses no microphone. ASTAROT handles voice input.

## Get started

If you have a portable test ZIP for Windows 10 or later (x64), follow these steps. To make one, see [Build from source](#build-from-source).

1. Extract the entire ZIP to a writable folder. Keep `mozc` beside `trimasel.exe`.
2. Start SteamVR, turn on both controllers and launch `trimasel.exe` as a regular user. Close the dashboard and release both triggers.
3. Focus a text box in Generic mode. Wait for `日本語変換オン`. Until then, keys go through as typed.
4. Type `nihon`, press `Space / 変換` and choose `日本` if offered. Press `確定 / Enter` if a composition is still pending.

**Before entering a password**, finish your draft. Generic mode cannot detect password fields. Turn on `メニュー` → `パスワードなどを入力する` to discard the draft and disable conversion and learning. See the [user guide](docs/user-guide.md) for controls, privacy and troubleshooting.

### Build from source

Run these commands at the repository root with Rust `1.100.0`. Building the Windows x64 executable requires the MSVC linker. The tests and PNG preview also run on Linux without SteamVR or a conversion bundle.

```sh
cargo test --workspace
cargo run -p trimasel-app -- --render-preview target/preview
cargo build --release -p trimasel-app
```

On Windows, the last command produces `target\release\trimasel.exe`. For Japanese conversion, build the [M1 conversion bundle](docs/m1-conversion-core.md#3-build-and-test) separately and place its files in an adjacent `mozc` folder. Follow [M6 packaging](docs/m6-beta-packaging.md#2-windows-package) to create a ZIP. While notices are pending, use `-AllowPendingNotices` for test packages only.

## Japanese and English word detection

| Measure | Correct cases | Rate |
| --- | ---: | ---: |
| All cases | 362 / 366 | **98.9%** |
| English words recognized | 159 / 161 | **98.8%** |
| Ambiguous short words | 36 / 38 | **94.7%** |
| Mixed words split exactly | 22 / 24 | **91.7%** |

[Recorded M3 evaluation](docs/m3-modeless-romaji.md#7-evaluation-suite) · 2026-12-01 · Linux x86_64 · Rust 1.100.0. These deterministic cases were written while tuning the classifier. They track regressions and cannot predict accuracy in everyday chat. For example, `hi` at the start of a message becomes `ひ`.

## Documentation

- [Design](docs/design.md) covers architecture, interaction, conversion, Phase 0 verification, milestones and decisions. [Architecture decision records](docs/adr/README.md) explain individual choices and how to add a record.
- Implementation and verification notes cover [M1 conversion](docs/m1-conversion-core.md), [M2 overlay](docs/m2-overlay.md), [M3 romaji](docs/m3-modeless-romaji.md), [M4 Generic delivery](docs/m4-generic-delivery.md), [M5 local protocol](docs/m5-local-protocol.md) and [M6 Windows packaging](docs/m6-beta-packaging.md).
- [Contributor guide](AGENTS.md) sets the working rules for contributors and AI agents.

### Name

The display name is `TRIMASEL` and the repository is `trimasel`. The demon-naming table in [kein5/astarot#689](https://github.com/kein5/astarot/issues/689) associates the name with data transformation (alchemy), a reference to kana-kanji conversion. The label carries no supernatural meaning.

## License and credits

TRIMASEL and its [original English lexicon](docs/m3-modeless-romaji.md#8-english-lexicon-provenance-and-license) use the [MIT License](LICENSE). Third-party components retain their own licenses.

- **Conversion** uses [TRIMASEL’s fork](https://github.com/kein5/mozkey) of [Mozkey](https://github.com/koyasi777/mozkey) (BSD-3-Clause). Upstream [Mozc](https://github.com/google/mozc) is the alternative engine. Mozc’s open-source dictionary includes IPAdic, ICOT and public-domain material.
- **Context correction** is designed for the optional [Zenz v3.2 small Q5_K_M](https://huggingface.co/Miwa-Keita/zenz-v3.2-small-gguf) model (CC BY-SA 4.0). It is downloaded only with consent. **Mozkey’s `trimasel/v1.1.0` release build cannot load it from TRIMASEL’s data folder**, so file verification alone leaves correction off.
- **Runtime** components include llama.cpp and OpenVR. TRIMASEL loads OpenVR from SteamVR.

[NOTICE.md](NOTICE.md) contains the Windows package notices and full attributions. Entries marked `[PENDING: …]` still need confirmation. The [license ledger](docs/design.md#6-licence-ledger) records each review before adoption.

---

# 日本語

TRIMASEL は、Windows の SteamVR で日本語と英語を入力できる独立したオーバーレイキーボードです。

[導入手順](#導入手順) · [利用者ガイド](docs/user-guide.md#日本語) · [設計](docs/design.md#日本語版) · [キーボードのプレビュー](docs/images/preedit_segments.png)

> **開発中・リリース未公開**。2026-12-09 に M1〜M6 の初期実装を `trimasel.exe` に統合しました。これまでの試験は Linux と模擬ヘッドセットを使っており、Windows と SteamVR での動作は未検証です。

## 特長

- **左右どちらの手でも入力**。ヘッドセットを着けたまま、コントローラーのレーザーを QWERTY 配列のキーに合わせ、トリガーを引いて離します。
- **ローマ字と英語を続けて入力**。OS の入力モードを切り替えずに、どの語を日本語に変換するかを自動で判定します。`英 / あ` を一度押すと、入力中の語だけを切り替えられます。選択中の側に下線が付きます。
- **オフラインでかな漢字変換**。Windows の IME 登録は不要です。入力した文章、入力欄の文脈、学習履歴はすべてお使いの PC 内に留まります。

| 入力先 | アプリへの文字の渡し方 |
| --- | --- |
| **汎用** | 先に Windows の入力欄にフォーカスを合わせます。確定した文字を Unicode キー入力として送ります。ゲームによっては受け付けないことがあります。 |
| **ASTAROT** | ローカル通信用の小さな受信機能を備えたアプリから入力欄の文脈を受け取り、確定した文字を直接返します。`ASTAROT` の表示を確認してください。 |

[TRIMASEL](https://github.com/kein5/trimasel) は独立したプロジェクトです。最初の利用先である ASTAROT とは別に管理しています。キーボードは ASTAROT のコードに依存せず、マイクも使いません。音声入力は ASTAROT が担当します。

## 導入手順

Windows 10 以降（x64）向けのテスト用ポータブル ZIP が手元にある場合の手順です。ZIP を作るには[ソースからのビルド](#ソースからのビルド)を参照してください。

1. 書き込み可能なフォルダーに ZIP を丸ごと展開します。`mozc` は `trimasel.exe` と同じ階層に置きます。
2. SteamVR を起動し、両方のコントローラーの電源を入れ、通常の権限で `trimasel.exe` を起動します。ダッシュボードを閉じ、両手のトリガーを一度離します。
3. 汎用モードで入力欄にフォーカスを合わせ、`日本語変換オン` の表示を待ちます。それまでは打ったキーがそのまま入力されます。
4. `nihon` と打ち、`Space / 変換` を押します。候補に `日本` があれば選びます。未確定の文字が残っていれば `確定 / Enter` を押します。

**パスワードを入力する前に**、残したい下書きを確定してください。汎用モードではパスワード欄を検出できません。`メニュー` → `パスワードなどを入力する` をオンにすると、下書きを破棄して変換と学習を止めます。操作方法、プライバシー、トラブル対処は[利用者ガイド](docs/user-guide.md#日本語)にまとめています。

### ソースからのビルド

リポジトリのルートで Rust `1.100.0` を使って以下を実行します。Windows x64 の実行ファイルを作るには MSVC リンカーが必要です。テストと PNG プレビューの出力は、SteamVR や変換バンドルがない Linux でも実行できます。

```sh
cargo test --workspace
cargo run -p trimasel-app -- --render-preview target/preview
cargo build --release -p trimasel-app
```

Windows では最後のコマンドで `target\release\trimasel.exe` ができます。日本語変換には [M1 の変換バンドル](docs/m1-conversion-core.md#3-ビルドと試験)を別途作り、実行ファイルと同じ階層の `mozc` フォルダーに中身を置きます。ZIP の作成は [M6 のパッケージ手順](docs/m6-beta-packaging.md#日本語)に従います。帰属表示に未確認項目がある間は、テスト用に限り `-AllowPendingNotices` を使います。

## 日本語と英語の判定結果

| 評価項目 | 正解数 / 件数 | 正解率 |
| --- | ---: | ---: |
| 全体 | 362 / 366 | **98.9%** |
| 英単語を英語と判定 | 159 / 161 | **98.8%** |
| 判定が難しい短い語 | 36 / 38 | **94.7%** |
| 日英混在の語を正しく分割 | 22 / 24 | **91.7%** |

[M3 の評価記録](docs/m3-modeless-romaji.md#7-評価スイート) · 2026-12-01 · Linux x86_64 · Rust 1.100.0。判定処理の調整に使った固定のテストケースで、変更による精度の低下を調べています。日常のチャットでの正解率はこの結果からは分かりません。例えば、文頭の `hi` は `ひ` と判定されます。

## 文書

- [設計書](docs/design.md#日本語版)では構成、操作、変換、フェーズ 0 の検証計画、マイルストーン、設計判断を取り上げます。[設計判断記録](docs/adr/README.md#日本語)には各判断の背景と記録の追加方法があります。
- 実装内容と検証状況は [M1 変換](docs/m1-conversion-core.md#日本語)、[M2 オーバーレイ](docs/m2-overlay.md#日本語)、[M3 ローマ字入力](docs/m3-modeless-romaji.md#日本語)、[M4 汎用モード](docs/m4-generic-delivery.md#日本語)、[M5 ローカルプロトコル](docs/m5-local-protocol.md#日本語)、[M6 Windows パッケージ](docs/m6-beta-packaging.md#日本語)に記録しています。
- [作業規約](AGENTS.md#日本語)は開発者と AI エージェントを対象としています。

### 名称について

表示名は `TRIMASEL`、リポジトリ名は `trimasel` です。[kein5/astarot#689](https://github.com/kein5/astarot/issues/689) の悪魔名一覧でデータ変換（錬金術）に結び付く名前を、かな漢字変換にちなんで選びました。名称に超自然的な意味はありません。

## ライセンスと帰属表示

TRIMASEL と[独自の英単語リスト](docs/m3-modeless-romaji.md#8-英単語リストの出典とライセンス)は [MIT ライセンス](LICENSE) です。外部のコンポーネントにはそれぞれのライセンスが適用されます。

- **変換エンジン**には [Mozkey](https://github.com/koyasi777/mozkey) の [TRIMASEL 向けフォーク](https://github.com/kein5/mozkey)（BSD-3-Clause）を使います。代替候補は上流の [Mozc](https://github.com/google/mozc) です。Mozc のオープンソース辞書には IPAdic、ICOT の条件が適用されるデータとパブリックドメインのデータが含まれます。
- **文脈補正**は任意の [Zenz v3.2 small Q5_K_M](https://huggingface.co/Miwa-Keita/zenz-v3.2-small-gguf)（CC BY-SA 4.0）を使う設計です。ダウンロードには同意が必要です。**Mozkey の `trimasel/v1.1.0` リリースビルドは TRIMASEL のデータフォルダーからモデルを読み込めない**ため、ファイルの照合が済んでも補正はオフのままです。
- **実行時**には llama.cpp や OpenVR を利用します。OpenVR は SteamVR に含まれるものを読み込みます。

Windows パッケージの表記と帰属情報の全文は [NOTICE.md](NOTICE.md#日本語) にあります。`[PENDING: …]` は確認中の項目です。各コンポーネントは採用前に確認し、[ライセンス台帳](docs/design.md#6-ライセンス台帳)に記録します。
