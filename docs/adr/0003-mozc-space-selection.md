# 0003. Compare candidate positions after Space before switching to upstream Mozc

Status: Accepted (2026-12-30, decision 676 following [PR #501](https://github.com/kein5/trimasel/pull/501)). Extends the comparison in [ADR 0002](0002-mozc-zenz.md).

Authoritative language: English. The Japanese edition follows ([日本語](#日本語)).

## Context

With Zenz enabled, Mozkey and upstream Mozc showed the same first five candidates in the same order in all 18 Windows test cases. After two presses of Space, the selection and the text committed by Enter differed in 12 cases. For example, after 「淹れたてのお茶が」 and `atsui`, Mozkey selected 「熱い」 in position 2 and upstream Mozc selected 「アツい」 in position 4.

## Options

- Record the selected position for diagnosis only. A change in the word committed by the same keystrokes could go unnoticed if we compare only the list and the result of committing without Space.
- Require the selected positions to match after the same sequence of Space presses. This catches changes in how users reach a candidate even when the list stays the same.

## Decision

Decision 676 adds the selected position after Space to the checks in [ADR 0002](0002-mozc-zenz.md). All existing checks still apply.

On Windows, use separate clean profiles and compare the selected position for each case with Zenz off and on. Give both servers the same preceding text, input and key sequence.

Keep Mozkey as the default until the existing checks pass and a repeat comparison confirms that all differences in selection after Space have been resolved.

## Consequences

A test can pass on both servers while they select different candidates. The [M1 comparison procedure](../m1-conversion-core.md#32-comparing-the-same-readings-and-preceding-text) pairs the positions and committed text across servers. The 12 differences remain unresolved. This decision leaves the server architecture and correction method in ADR 0002 unchanged.

## References

- [Windows conversion tests](../../crates/trimasel-mozc/tests/conversion.rs)
- [Synthetic readings and preceding text](../../crates/trimasel-mozc/tests/data/homophones.tsv)

---

# 日本語

## 背景

WindowsでZenzを有効にして試した18例では、Mozkeyと上流版Mozcで上位5件の候補と順序がすべて一致しました。Spaceを2回押すと、12例で選択位置とEnterで確定する語が異なりました。

「淹れたてのお茶が」に続けて `atsui` と入力した例では、Mozkeyは2番目の「熱い」を選び、上流版は4番目の「アツい」を選びました。

## 選択肢

- 選択位置は調査用に記録するだけにします。候補一覧とSpaceを押さずに確定した結果だけを比べると、同じキー操作で別の語が入ることに気づけない場合があります。
- Spaceを同じ回数押した後に選択位置が一致することを移行条件にします。候補の並びが同じでも、目的の候補を選ぶ操作の違いが分かります。

## 決定

判断セット676で、[設計判断0002](0002-mozc-zenz.md)の比較項目にSpaceを押した後の候補の選択位置を加えました。従来の項目もすべて残します。

Windowsでサーバーごとに空のプロファイルを用意します。前の文と入力、キー操作を揃え、Zenzの有効時と無効時に例ごとの選択位置を比べます。

上流版への移行には従来の条件に加え、選択位置の差をすべて解消して再試験で一致を確認する必要があります。それまではMozkeyを既定とします。

## 影響

両サーバーで試験に合格しても、選んだ候補が違う場合があります。[M1の比較手順](../m1-conversion-core.md#32-同じ読みと前の文を使った比較)に沿ってサーバー間で選択位置と確定結果を照合します。

12例の差は未解消です。設計判断0002で決めたサーバー構成と補正方法は変わりません。

## 参考

- [Windowsの変換試験](../../crates/trimasel-mozc/tests/conversion.rs)
- [試験用の読みと前の文](../../crates/trimasel-mozc/tests/data/homophones.tsv)
