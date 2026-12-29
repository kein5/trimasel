# Tools agents use

[日本語](#日本語)

## Recommended

### Repository checks and releases

From the root in Bash with mise active, review mise.toml, run `mise trust`, then `mise install gitleaks hk actionlint shellcheck osv-scanner` and `mise run --skip-tools check-tools`. Use a full clone for the HEAD history scan. OSV-Scanner queries OSV for dependencies in both Cargo lockfiles. Review effectiveUntil dates in osv-scanner.toml alongside deny.toml.

To opt in per clone, run `mise exec -- hk install`. Try `mise exec -- hk run pre-commit` on staged changes. Gitleaks reads the index. Actionlint and ShellCheck read working files. ShellCheck also checks shell steps through actionlint.

Use [trimasel-release](../skills/trimasel-release/SKILL.md) to prepare and verify the Windows ZIP or publish an authorized stable release. Both agent directories link to skills/.

### Before updating an external skill pin

1. For a skill pinned to a commit, such as a pstack skill, start a separate session to read the diff between the pinned commit and the proposed commit.
2. Check whether the instructions change meaning. Review any changes to permissions, what data the skill sends outside the system and where it sends it. Check whether the way you fetch the skill changes.
3. Briefly record the findings for each check. Update the pin in this document only after you have read the diff and recorded the findings.

### External pstack skills

This repository does not bundle any pstack skills, including [poteto-mode](https://github.com/backnotprop/pstack/blob/94ebba6275c36a116d99b2057deb94ae8123bcd4/skills/poteto-mode/SKILL.md). At the start of every task that uses one, fetch [backnotprop/pstack](https://github.com/backnotprop/pstack/tree/94ebba6275c36a116d99b2057deb94ae8123bcd4/skills) into a separate directory and check out commit `94ebba6275c36a116d99b2057deb94ae8123bcd4`. Read the applicable `skills/<name>/SKILL.md` files there. The repository owner decides when to change the pinned commit.

- Task planning and review: `poteto-mode`, `architect`, `arena`, `interrogate`, `blast-radius`.
- Understanding and refining requests: `how`, `why`, `in-your-own-words`, `reframe`, `sharpen`.
- Writing and maintaining verification steps: `create-verification-skill`, `maintain-verification-skill`.
- Editing prose: `unslop`.

### Principles for poteto-mode

Read each applicable `skills/<name>/SKILL.md` in full from that checkout. Use the `benchmark-checklist` skill from the same checkout when checking performance measurements.

- `principle-attack-the-premise`
- `principle-boundary-discipline`
- `principle-build-the-lever`
- `principle-encode-lessons-in-structure`
- `principle-exhaust-the-design-space`
- `principle-experience-first`
- `principle-explain-the-number`
- `principle-fix-root-causes`
- `principle-foundational-thinking`
- `principle-guard-the-context-window`
- `principle-laziness-protocol`
- `principle-make-operations-idempotent`
- `principle-migrate-callers-then-delete-legacy-apis`
- `principle-minimize-reader-load`
- `principle-model-the-domain`
- `principle-never-block-on-the-human`
- `principle-outcome-oriented-execution`
- `principle-prove-it-works`
- `principle-redesign-from-first-principles`
- `principle-separate-before-serializing-shared-state`
- `principle-sequence-verifiable-units`
- `principle-subtract-before-you-add`
- `principle-test-behavior-not-implementation`
- `principle-type-system-discipline`

### Other skills that poteto-mode can call

Use the following skills from the same pstack checkout when a playbook calls for them.

- Planning, implementation and review: `figure-it-out`, `swarm`, `tdd`, `no-comments`, `typescript-best-practices`.
- Writing and reporting: `technical-writing`, `show-me-your-work`, `ketchup`.
- Setup and optional formal verification: `setup-pstack`, `create-formal-verification-skill`, `maintain-formal-verification-skill`.

The [poteto-mode guide](https://github.com/backnotprop/pstack/blob/94ebba6275c36a116d99b2057deb94ae8123bcd4/skills/poteto-mode/SKILL.md) also describes optional tools for specific hosts. These reference versions identify where to get them. The guide gives alternatives when they are absent.

- Cursor Team Kit 1.2.0 provides `deslop`, `control-ui` and `control-cli`. Open the [cursor/plugins snapshot](https://github.com/cursor/plugins/tree/ddb8f8d2a0ba1b73f23431b5f03c80a3dfc6a108/cursor-team-kit) and load the `cursor-team-kit` plugin from that checkout.
- For [skill authoring](https://github.com/backnotprop/pstack/blob/94ebba6275c36a116d99b2057deb94ae8123bcd4/skills/poteto-mode/playbooks/authoring-a-skill.md), copy the linked [Anthropic skill-creator directory at `c82f95b`](https://github.com/anthropics/skills/tree/c82f95bc9d46711013adb11f692bcd915f559ce0/skills/skill-creator) into your agent's skills directory. Cursor also has a built-in `create-skill` command.

### yomiyasu, touten-gate and breaks-gate for Japanese text

Use these skills on Japanese text that people read, such as documents and release notes. They are not for pull requests, issues or work reports. This repository does not bundle them.

- `yomiyasu` revises the text and keeps its meaning. At the start of every task that uses it, fetch [nanaism/yomiyasu 3.3.0](https://github.com/nanaism/yomiyasu/tree/ddf365b5d5b36a7aa4ffab798dce1b694dbb1afd/skills/yomiyasu) into a separate directory and check out commit `ddf365b5d5b36a7aa4ffab798dce1b694dbb1afd`. Read `skills/yomiyasu/SKILL.md` there. It is under the MIT License, and the Unicode data in it is under the Unicode License V3.
- `touten-gate` and `breaks-gate` only list places to look at again, so run them after `yomiyasu`. `touten-gate` lists sentences with three or more commas (`、`). `breaks-gate` lists long paragraphs, long sentences and long stretches without a heading. A listed place may be fine as it is. Say in your report which ones you left and why.

`touten-gate` and `breaks-gate` are not published and have no commit to pin. A maintainer provides the files, and the SHA-256 values in the table below identify them.

Compare your files with the table before you run them. When a file changes, read the diff and update its value here.

| File | SHA-256 |
|---|---|
| `touten-gate/SKILL.md` | `dd3f6e80aa67594d4295dbadc4e4f41e94dd8b09d3e7cabeefaa5fd98e9d109b` |
| `touten-gate/scripts/touten_check.py` | `3106dba1f296657411762eb6f87d5adf6dd59c65a1db0602fecb159e55dd3574` |
| `breaks-gate/SKILL.md` | `eb87733b66a5833c8a587111394041fa382fe3dde47745718935350874598ac2` |
| `breaks-gate/scripts/breaks_check.py` | `107b791b3f4e6cca828e018bac57afaf2a35f47f1f75270ee10784a67432881d` |

### Impeccable for UI design

Use the [bundled Impeccable skill](../skills/impeccable/SKILL.md) from this checkout. TRIMASEL combines the agent metadata from [pbakaus/impeccable 4.13.11](https://github.com/pbakaus/impeccable/tree/d1820ca390ed5b71e9368bedfff946e2848848dd/.agents/skills/impeccable) for both agents. Keep its [license](../skills/impeccable/LICENSE) and [notices](../skills/impeccable/NOTICE.md) with the copy.

---

# 日本語

## 推奨ツール

### リポジトリの検査とリリース

miseを有効にしたBashでルートのmise.tomlを確認し、`mise trust`、`mise install gitleaks hk actionlint shellcheck osv-scanner`、`mise run --skip-tools check-tools` の順に実行します。HEADまでの履歴検査には完全なクローンを使います。OSV-Scannerは両方のCargo.lockの依存情報をOSVに照会します。osv-scanner.tomlのeffectiveUntilの期限はdeny.tomlと併せて確認します。

フックを使う場合はクローンごとに `mise exec -- hk install` を実行します。ステージ後に `mise exec -- hk run pre-commit` で試せます。Gitleaksはステージした内容を、actionlintとShellCheckは作業中のファイルを読みます。ShellCheckはactionlint経由でワークフローのシェル処理も検査します。

Windows用ZIPの準備・検証と許可済みの安定版公開には[trimasel-release](../skills/trimasel-release/SKILL.md)を使います。両エージェントのスキルディレクトリはskills/を参照します。

### 外部スキルの固定版を更新する前に

1. pstackなど、特定のコミットから取得するスキルは、差分を読むためのセッションを1つ開きます。現在の固定版と更新候補のコミットを比較します。
2. 指示の意味が変わるか、権限や外部への送信内容・送信先が変わるか、スキルの取得方法が変わるかを確認します。
3. 各項目の確認結果を短く記録します。差分を読んで結果を記録してから、この文書の固定版を更新します。

### pstackの外部スキル

このリポジトリには[poteto-mode](https://github.com/backnotprop/pstack/blob/94ebba6275c36a116d99b2057deb94ae8123bcd4/skills/poteto-mode/SKILL.md)を含め、pstackのスキルを同梱しません。いずれかを使う作業を始めるたびに、[backnotprop/pstack](https://github.com/backnotprop/pstack/tree/94ebba6275c36a116d99b2057deb94ae8123bcd4/skills)を別のディレクトリに取得し、固定コミット`94ebba6275c36a116d99b2057deb94ae8123bcd4`をチェックアウトします。取得先で必要な`skills/<名前>/SKILL.md`を読みます。固定コミットを更新する時期はリポジトリのオーナーが判断します。

- 計画とレビューには`poteto-mode`、`architect`、`arena`、`interrogate`、`blast-radius`を使います。
- 依頼の理解と整理には`how`、`why`、`in-your-own-words`、`reframe`、`sharpen`を使います。
- 検証手順の作成と保守には`create-verification-skill`、`maintain-verification-skill`を使います。
- 文章の推敲には`unslop`を使います。

### poteto-modeの原則

次の一覧から作業に必要な原則を選び、取得先の`skills/<名前>/SKILL.md`を全文読みます。性能の測定結果を確認するときは、同じ取得先の`skills/benchmark-checklist/SKILL.md`を使います。

- `principle-attack-the-premise`
- `principle-boundary-discipline`
- `principle-build-the-lever`
- `principle-encode-lessons-in-structure`
- `principle-exhaust-the-design-space`
- `principle-experience-first`
- `principle-explain-the-number`
- `principle-fix-root-causes`
- `principle-foundational-thinking`
- `principle-guard-the-context-window`
- `principle-laziness-protocol`
- `principle-make-operations-idempotent`
- `principle-migrate-callers-then-delete-legacy-apis`
- `principle-minimize-reader-load`
- `principle-model-the-domain`
- `principle-never-block-on-the-human`
- `principle-outcome-oriented-execution`
- `principle-prove-it-works`
- `principle-redesign-from-first-principles`
- `principle-separate-before-serializing-shared-state`
- `principle-sequence-verifiable-units`
- `principle-subtract-before-you-add`
- `principle-test-behavior-not-implementation`
- `principle-type-system-discipline`

### poteto-modeから呼び出すその他のスキル

手順に応じて次のスキルを同じpstackの取得先から使います。これらは同梱していません。

- 計画、実装、レビューには`figure-it-out`、`swarm`、`tdd`、`no-comments`、`typescript-best-practices`を使います。
- 執筆と報告には`technical-writing`、`show-me-your-work`、`ketchup`を使います。
- 初期設定と任意の形式検証には`setup-pstack`、`create-formal-verification-skill`、`maintain-formal-verification-skill`を使います。

[poteto-modeの手引き](https://github.com/backnotprop/pstack/blob/94ebba6275c36a116d99b2057deb94ae8123bcd4/skills/poteto-mode/SKILL.md)には環境に応じて使える道具と、使えない場合の代替手順もあります。以下の版は取得先を示すための参照版です。

- Cursor Team Kit 1.2.0には`deslop`、`control-ui`、`control-cli`があります。[cursor/pluginsの参照版](https://github.com/cursor/plugins/tree/ddb8f8d2a0ba1b73f23431b5f03c80a3dfc6a108/cursor-team-kit)を取得し、`cursor-team-kit`プラグインを読み込みます。
- [スキルを作る](https://github.com/backnotprop/pstack/blob/94ebba6275c36a116d99b2057deb94ae8123bcd4/skills/poteto-mode/playbooks/authoring-a-skill.md)ときは[Anthropicのskill-creator（`c82f95b`）](https://github.com/anthropics/skills/tree/c82f95bc9d46711013adb11f692bcd915f559ce0/skills/skill-creator)のディレクトリをエージェントのスキル置き場にコピーします。Cursorには組み込みの`create-skill`もあります。

### 日本語の文章に使うyomiyasu、touten-gate、breaks-gate

文書やリリースノートなど、人が読む日本語の文章に使います。PRとIssueと作業報告書には使いません。いずれも同梱していません。

- `yomiyasu`は意味を保ったまま文章を推敲します。使う作業を始めるたびに、[nanaism/yomiyasu 3.3.0](https://github.com/nanaism/yomiyasu/tree/ddf365b5d5b36a7aa4ffab798dce1b694dbb1afd/skills/yomiyasu)を別のディレクトリに取得し、固定コミット`ddf365b5d5b36a7aa4ffab798dce1b694dbb1afd`をチェックアウトします。取得先の`skills/yomiyasu/SKILL.md`を読みます。ライセンスはMITで、同梱のUnicode由来データはUnicode License V3です。
- `touten-gate`と`breaks-gate`は見直す箇所を挙げるだけなので、`yomiyasu`のあとに使います。`touten-gate`は読点（`、`）が3個以上の文を挙げます。`breaks-gate`は長い段落と長い文と、見出しのない長い区間を挙げます。挙がった箇所が問題ないこともあります。残した箇所と理由を報告に書きます。

`touten-gate`と`breaks-gate`は公開されておらず、固定できるコミットがありません。ファイルは保守担当者が提供し、次の表のSHA-256で特定します。

実行する前に手元のファイルを表と照合します。ファイルが変わったときは差分を読んでから、この表の値を更新します。

| ファイル | SHA-256 |
|---|---|
| `touten-gate/SKILL.md` | `dd3f6e80aa67594d4295dbadc4e4f41e94dd8b09d3e7cabeefaa5fd98e9d109b` |
| `touten-gate/scripts/touten_check.py` | `3106dba1f296657411762eb6f87d5adf6dd59c65a1db0602fecb159e55dd3574` |
| `breaks-gate/SKILL.md` | `eb87733b66a5833c8a587111394041fa382fe3dde47745718935350874598ac2` |
| `breaks-gate/scripts/breaks_check.py` | `107b791b3f4e6cca828e018bac57afaf2a35f47f1f75270ee10784a67432881d` |

### UI設計用のImpeccable

[同梱版](../skills/impeccable/SKILL.md)を使います。TRIMASELは[pbakaus/impeccable 4.13.11](https://github.com/pbakaus/impeccable/tree/d1820ca390ed5b71e9368bedfff946e2848848dd/.agents/skills/impeccable)の両エージェント用のメタデータをまとめています。[ライセンス](../skills/impeccable/LICENSE)と[第三者の権利表記](../skills/impeccable/NOTICE.md)も一緒に保管します。
