# TRIMASEL Agent Guide

This document defines the working rules for AI agents and contributors in `kein5/trimasel`. English is the authoritative language in this repository; Japanese follows in the same file. If the English and Japanese sections disagree, fix the mismatch so both state the same facts, with English as the reference.

[日本語](#日本語)

See [Tools agents use](docs/agent-tools.md) for the pinned source to fetch at the start of every task that uses pstack skills, including poteto-mode.

## Project identity and scope

- TRIMASEL is a standalone SteamVR overlay keyboard for Japanese text input on Windows. It is not part of ASTAROT.
- Do not add a dependency on ASTAROT's repository or code. Shared needs (such as OpenVR overlay rendering or laser input) are implemented inside TRIMASEL.
- Do not design or add a microphone or voice-input pipeline. Voice input stays ASTAROT's job.
- Do not register TRIMASEL as a Windows OS IME. Conversion runs inside TRIMASEL's own local conversion boundary.
- Treat [docs/design.md](docs/design.md) as the baseline design document and keep it up to date. Architecture decision records in [docs/adr/](docs/adr/README.md) (introduced on 2026-12-02) complement it with the context and options behind individual decisions; they do not replace it. When an ADR changes something that design.md states, update design.md in the same pull request.

## Working posture

- Check the current branch, `HEAD`, and uncommitted changes before starting work. Do not discard or revert changes you did not make.
- Stay within the scope of the request. Do not add unrequested features, rewrite unrelated documents, or run external actions (pushing, opening pull requests, publishing releases, uploading files) unless the task asks for them.
- Keep verified facts separate from assumptions or inferences. If something has not been verified on the target environment, write "not verified" and state the reason.
- When reporting measured values (latency, memory, build time), include the OS, hardware, versions, and test conditions. Do not state one PC's measurement as a general guarantee.
- Store large temporary working data, build caches, or model downloads under the designated cache directory (for example `/data/projects/astarot-cache/trimasel-design/` on the shared development host), never under `~/.cache` or `/tmp` on the root disk.

## Documentation and language rules

- **Bilingual documents**: write the English section first as the authoritative text, then write the Japanese section in the same file with matching structure and facts. Write each language naturally rather than producing a word-for-word literal translation.
- **No private forms of address or personal metadata in public text**: public texts (README, design documents, code comments, commit messages, issues, pull requests, release notes) never name the maintainer with a private form of address, and leave out personal names (except legally required copyright lines such as `LICENSE`), task roles, and details of the development machine.
- **User-facing wording**: write from the user's side, never from the developer's seat. Write "your PC" rather than "this PC", describe what the user sees and can do, and avoid exposing internal implementation names unless the user must act on them.
- **Direct prose**: put the point first, keep one idea per sentence, state causes with mechanisms, and avoid promotional words, filler openers, and unverified claims. Replace relative time references ("recently", "earlier", "this time") with explicit dates (ISO 8601 in developer docs) or versions.

## Git, branches, and commits

- `develop` is the default integration branch. `main` is reserved for stable releases.
- Create a topic branch from `develop` for new work and integrate changes into `develop` using **merge commits only** (no squash merges and no rebase merges on pull requests). Never rewrite history on `develop` or `main`.
- Write commit messages in English following [Conventional Commits 1.0.0](https://www.conventionalcommits.org/en/v1.0.0/):
  - Format: `<type>(<scope>)!: <summary>`
  - Use an imperative, lowercase summary with no trailing period (for example `docs(design): add initial TRIMASEL design specification`).
  - Mark breaking changes in settings, file formats, or the ASTAROT local protocol with `!` and a `BREAKING CHANGE:` footer.

## Dependencies and version maturity (14-day rule)

- Every tool, runtime, SDK, package, and dependency version newly adopted or upgraded must be at least **14 days old** from its public release date before it is pinned in this repository.
- Record the pinned version and its release date in the commit or pull request that introduces or updates it.
- Exceptions (such as an urgent fix for an actively exploited security vulnerability) require documenting the reason and obtaining explicit maintainer approval before adoption.

## Licensing, bundling, and privacy

- **Check licenses before adoption**: before adopting or bundling any third-party code, binary, dictionary, font, or model, verify its license text and redistribution obligations directly from the upstream source and record it in the license ledger (and in `NOTICE.md` once bundling starts).
- **License compatibility**: do not adopt or bundle components whose license conflicts with TRIMASEL's MIT distribution or lacks clear redistribution permission. Do not make non-commercial or restrictive models a default.
- **No copyleft code contamination**: ideas from copyleft projects (such as Meltype's no-mode-switch UX concept) must be designed and implemented clean-room; do not copy code, dictionaries, or data files from GPL-licensed sources.
- **On-device privacy**: typed text, composition buffers, field context, and learning history must never leave the user's PC. Never add telemetry, remote conversion endpoints, or silent model downloads; any optional download requires explicit user consent showing file size, checksum, and license.

## Verification and work reports

Every completion report must state these four items clearly:

1. Summary of changes (files created or modified and key decisions).
2. Checks run and their results.
3. Checks not run and the reason (for example, design-only scope or Windows hardware unavailable).
4. Remaining concerns or decisions waiting on the maintainer (with options, impacts, and a recommendation).

---

# 日本語

この文書は`kein5/trimasel`で作業するAIエージェントと開発者の規約を定めます。このリポジトリでは英語を正本とし、同じファイルの中に日本語を続けます。英語と日本語で内容が食い違った場合は英語を基準にして揃え、両方が同じ事実を示す状態に保ちます。

poteto-modeなどのpstackスキルを使う作業を始めるたびに取得する固定版は[エージェント用のツール](docs/agent-tools.md)を参照してください。

## プロジェクトの位置づけと範囲

- TRIMASELはWindows上のSteamVRで動作する独立した日本語入力用オーバーレイキーボードです。ASTAROTの一部ではありません。
- ASTAROTのリポジトリやコードへの依存を追加しません。OpenVRオーバーレイ描画やレーザー入力など共通して必要になる仕組みはTRIMASEL自身のコードとして実装します。
- マイクや音声入力の処理経路は設計・実装しません。音声入力はASTAROTの担当です。
- TRIMASELをWindowsのOS IMEとして登録しません。かな漢字変換はTRIMASEL自身のローカル変換境界の中で処理します。
- [docs/design.md](docs/design.md)を基準の設計文書として扱い、最新の状態に保ちます。[docs/adr/](docs/adr/README.md)の設計判断記録（ADR、2026-12-02導入）は、個々の判断の背景と選択肢を記録して設計文書を補うもので、設計文書に代わるものではありません。ADRによってdesign.mdの記述が変わる場合は、同じPRでdesign.mdを更新します。

## 作業の基本姿勢

- 作業を始める前に、現在のブランチ、`HEAD`、未コミットの差分を確認します。自分が作っていない変更は消したり戻したりしません。
- 依頼の目的と範囲を守ります。依頼にない機能追加、関係のない文書の書き換え、外部への操作（push、PR作成、リリース公開、ファイル送信）は指示があるときだけ行います。
- 確かめた事実と推測を分けて書きます。対象環境で確かめていない事項は「未検証」と明記し、理由を添えます。
- 遅延、メモリ使用量、ビルド時間などの計測値を書くときは、OS、ハードウェア、版、計測条件を必ず添えます。1台のPCの結果を一般的な保証として書きません。
- 大きな一時データ、ビルドキャッシュ、モデルの作業ファイルはルートディスク上の`~/.cache`や`/tmp`に置かず、指定のキャッシュ先（共有開発環境では`/data/projects/astarot-cache/trimasel-design/`など）を使います。

## 文書と言語の規約

- **日英併記**: 同じファイルの中で英語の節を正本として先に書き、同じ構成と事実で日本語の節を続けます。逐語訳にせず、それぞれの言語で自然な表現にします。
- **公開文書の表記制約**: 公開文書（README、設計文書、コードコメント、コミットメッセージ、Issue、PR、リリースノート）では、保守担当者を私的な呼び方で表記しません。また、法的表記が必要な箇所（`LICENSE`の著作権表示など）を除き、個人の氏名、作業分担、作業マシンの詳細を書きません。
- **利用者向け文言**: 開発者の立場から書かず、利用者の視点で書きます。「このPC」ではなく「お使いのPC」と書き、利用者が目にする状態と取れる行動を中心に説明し、利用者が操作する必要のない内部識別子は出しません。
- **簡潔で根拠のある記述**: 結論を先に置き、1文に1つの話題を収め、因果には仕組みを添えます。根拠のない称賛や誇張、前置き表現を避けます。「最近」「先ほど」「今回」のような相対的な時間表現は使わず、日付（開発者向け文書ではISO 8601形式）または版で書きます。

## Git、ブランチ、コミット

- `develop`を既定の統合ブランチとし、`main`は正式リリース専用とします。
- 新しい作業は`develop`からトピックブランチを切り、PRは**マージコミットのみ**で`develop`へ統合します（squashマージやrebaseマージは使いません）。`develop`と`main`の履歴は書き換えません。
- コミットメッセージは英語で[Conventional Commits 1.0.0](https://www.conventionalcommits.org/en/v1.0.0/)に従います。
  - 形式: `<type>(<scope>)!: <summary>`
  - 要約は命令形で先頭を小文字にし、末尾にピリオドを付けません（例: `docs(design): add initial TRIMASEL design specification`）。
  - 設定、ファイル形式、ASTAROTローカルプロトコルに後方互換を壊す変更がある場合は、`!`と`BREAKING CHANGE:`フッターを付けます。

## ツールと依存の成熟期間（14日ルール）

- 新規採用または更新するツール、ランタイム、SDK、パッケージ、依存ライブラリは、公開日から**14日以上経過した版**のみを採用します。
- 追加や更新を行うコミットまたはPRには、固定した版と公開日を記載します。
- 悪用中の脆弱性への緊急対応などやむを得ない例外は、理由を文書化したうえで保守担当者の明示的な承認を得てから適用します。

## ライセンス、同梱物、プライバシー

- **採用前のライセンス確認**: サードパーティ製のコード、バイナリ、辞書、フォント、モデルを採用または同梱する前に、上流の原文からライセンスと再配布条件を直接確認し、ライセンス台帳（同梱開始後は`NOTICE.md`）へ記録します。
- **ライセンス適合性**: TRIMASELのMITライセンス配布と両立しないもの、または再配布許諾が不明確なものは採用・同梱しません。非商用など制限の強いモデルは既定にしません。
- **コピーレフトコードの混入防止**: コピーレフトなプロジェクトから着想を得たアイデア（Meltypeのモード切替なしUXなど）はクリーンルームで設計・実装し、GPLライセンス下のコード、辞書、データファイルは一切取り込みません。
- **端末内完結のプライバシー**: 入力文字、変換中文字列、入力欄の文脈、学習履歴はお使いのPCの外へ一切送信しません。テレメトリ、外部変換API、無断のモデルダウンロードは入れません。任意のダウンロードを行う場合は、ファイルサイズ、チェックサム、ライセンスを示したうえで明示的な同意を得ます。

## 検証と完了の報告

作業完了の報告には、次の4点を明記します。

1. 変更の要点（作成・変更したファイルと主な判断）。
2. 実行した検証とその結果。
3. 実行しなかった検証とその理由（設計のみの範囲、Windows実機の不在など）。
4. 残っている懸念や保守担当者の判断が必要な事項（選択肢、影響、推奨案を添える）。
