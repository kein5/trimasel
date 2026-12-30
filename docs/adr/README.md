# Architecture decision records

[日本語](#日本語)

This folder holds TRIMASEL's architecture decision records (ADRs): one file per design decision, with the context, the options, and the consequences. The folder was created on 2026-12-02, after milestones M1 to M6 added code. The first ADR was added on 2026-12-09.

[design.md](../design.md) stays the baseline design document and is kept up to date ([AGENTS.md](../../AGENTS.md), "Project identity and scope"). ADRs complement it with the context and options behind individual decisions; they do not replace it.

## Where earlier decisions stay

- Decisions D1–D16 stay in [design.md](../design.md) Section 10. They are not copied into this folder.
- Decisions taken inside a milestone stay in that milestone's notes ([m1-conversion-core.md](../m1-conversion-core.md) to [m6-beta-packaging.md](../m6-beta-packaging.md)).
- ADR numbers start at 0001 and are separate from D1–D16. An ADR that replaces one of those decisions names it in its Status line (for example "Supersedes design.md D7").

## Adding an ADR

1. Create `NNNN-short-title.md` from the template below. `NNNN` is the next free four-digit number; the title is lowercase words joined by hyphens (for example `0001-overlay-frame-rate.md`). Numbers are never reused.
2. Write the English section first, then the Japanese section with the same structure and facts ([AGENTS.md](../../AGENTS.md), "Documentation and language rules").
3. In the same pull request, add a row to the index in both the English and the Japanese sections of this file.
4. If the decision changes something that [design.md](../design.md) states, update design.md in the same pull request and link the ADR from the changed section.

## Status values

| Status | Meaning |
|---|---|
| Proposed | Under discussion; nothing is decided yet. |
| Accepted | Decided. Write the date and where it was decided (issue or pull request). |
| Rejected | Considered and not adopted. The file stays as a record. |
| Superseded by NNNN | Replaced by a later ADR. The file stays; only its Status line changes. |

An accepted ADR is not rewritten. A change of decision goes into a new ADR that supersedes the old one.

## Template

```markdown
# NNNN. Title

Status: Proposed | Accepted (YYYY-MM-DD, Issue #N) | Rejected | Superseded by NNNN
Authoritative language: English; the Japanese edition follows ([日本語](#日本語)).

## Context

## Options

## Decision

## Consequences

## References

---

# 日本語

## 背景

## 選択肢

## 決定

## 影響

## 参考
```

## Index

| ADR | Title | Status | Date |
|---|---|---|---|
| [0001](0001-reject-unknown-field-hint.md) | Reject unknown `field_hint` values at the protocol boundary | Accepted | 2026-12-09 |
| [0002](0002-mozc-zenz.md) | Run upstream Mozc and apply Zenz corrections in TRIMASEL | Accepted | 2026-12-27 |
| [0003](0003-mozc-space-selection.md) | Compare candidate positions after Space before switching to upstream Mozc | Accepted | 2026-12-30 |

---

# 日本語

このフォルダーには、TRIMASELの設計判断記録（ADR）を置きます。1つの設計判断を1つのファイルにし、背景、選択肢、影響を記録します。マイルストーンM1〜M6でコードが追加された後の2026-12-02に、このフォルダーを作りました。最初のADRは2026-12-09に追加しました。

[design.md](../design.md)は引き続き基準の設計文書であり、最新の状態に保ちます（[AGENTS.md](../../AGENTS.md)の「プロジェクトの位置づけと範囲」）。ADRは個々の判断の背景と選択肢を記録して設計文書を補うもので、設計文書に代わるものではありません。

## これまでの判断の置き場所

- 判断D1〜D16は[design.md](../design.md)の10章に残し、このフォルダーへは写しません。
- マイルストーンの作業中に決めたことは、そのマイルストーンの記録（[m1-conversion-core.md](../m1-conversion-core.md)〜[m6-beta-packaging.md](../m6-beta-packaging.md)）に残します。
- ADRの番号は0001から始め、D1〜D16とは別に数えます。D1〜D16のいずれかを置き換えるADRは、状態の行でその判断を示します（例: 「Supersedes design.md D7」）。

## ADRの追加方法

1. 下のひな形から`NNNN-short-title.md`を作ります。`NNNN`は空いている次の4桁の番号、題名は小文字の英単語をハイフンでつないだものです（例: `0001-overlay-frame-rate.md`）。番号は再利用しません。
2. 英語の節を先に書き、同じ構成と事実で日本語の節を続けます（[AGENTS.md](../../AGENTS.md)の「文書と言語の規約」）。
3. 同じPRで、このファイルの英語と日本語の両方の一覧に行を追加します。
4. 判断によって[design.md](../design.md)の記述が変わる場合は、同じPRでdesign.mdを更新し、変更した節からADRへリンクします。

## 状態の値

| 状態 | 意味 |
|---|---|
| Proposed | 検討中で、まだ何も決まっていません。 |
| Accepted | 決定済み。決定日と、決定した場所（IssueまたはPR）を書きます。 |
| Rejected | 検討したうえで採用しなかった判断。記録としてファイルを残します。 |
| Superseded by NNNN | 後のADRに置き換えられた判断。ファイルは残し、状態の行だけを変えます。 |

決定済みのADRは書き換えません。判断を変えるときは、古いADRを置き換える新しいADRを作ります。

## ひな形

英語の節と同じひな形です。状態の行は英語の値で書きます。

```markdown
# NNNN. Title

Status: Proposed | Accepted (YYYY-MM-DD, Issue #N) | Rejected | Superseded by NNNN
Authoritative language: English; the Japanese edition follows ([日本語](#日本語)).

## Context

## Options

## Decision

## Consequences

## References

---

# 日本語

## 背景

## 選択肢

## 決定

## 影響

## 参考
```

## 一覧

| ADR | 題名 | 状態 | 日付 |
|---|---|---|---|
| [0001](0001-reject-unknown-field-hint.md) | プロトコルの境界で未知の`field_hint`の値を拒否する | Accepted | 2026-12-09 |
| [0002](0002-mozc-zenz.md) | 上流Mozcを使いTRIMASELでZenzの補正を適用する | Accepted | 2026-12-27 |
| [0003](0003-mozc-space-selection.md) | Spaceで選ぶ候補の位置を上流版Mozcへの移行条件に加える | Accepted | 2026-12-30 |
