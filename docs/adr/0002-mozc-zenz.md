# 0002. Run upstream Mozc and apply Zenz corrections in TRIMASEL

Status: Accepted (2026-12-27, [PR #326](https://github.com/kein5/trimasel/pull/326)). [ADR 0003](0003-mozc-space-selection.md) extends the pre-switch comparison.

Authoritative language: English. The Japanese edition follows ([日本語](#日本語)).

## Context

TRIMASEL sends keys and field context to its isolated Mozkey v1.4.0 server. The server composes romaji, segments readings, supplies candidates and learns selections. It also schedules Zenz corrections. Replacing the server alone loses live correction. The model file contains weights, with no code for deciding which correction to display or learn.

## Options

- Use the upstream server boundary in [design decision D14](../design.md). Keep session commands, candidate IDs, segment editing and history modes. TRIMASEL must maintain Windows isolation and a launcher independently of Mozkey.
- Embed [mozc-ffi v0.3.0](https://github.com/Malorn44/mozc-ffi/tree/v0.3.0). Its [ABI 2](https://github.com/Malorn44/mozc-ffi/blob/v0.3.0/core/mozc_ffi.h) accepts kana, segment lengths and preceding text. It supports prediction, learning and erasure. TRIMASEL would have to implement romaji composition, cursor movement, candidate IDs and transliteration. It exposes one profile per process and no separate read-only history setting. A native crash would also stop the overlay.

## Decision

Keep D14's isolated server and add an optional CPU scorer controlled by TRIMASEL. Keep the current default until the comparison passes.

1. Use the upstream Mozc server. Regenerate bindings from upstream schemas and isolate its pipe, kernel objects, registry and profile. Retain PID checks and job supervision.
2. Start with a fresh profile. Leave the old data untouched on upgrade. A fresh profile preserves rollback but loses the old rankings. Keep both profiles within the scope of data erasure.
3. Only reorder existing candidates. Discard unmatched output. Reordering preserves the mapping to Mozc selections. Generated alternatives need rules for validating readings, projecting segments and learning words Mozc did not propose.

## Consequences

The current [build](../m1-conversion-core.md) also reads the tokenizer and dual-liveness patches from the fork. Verify Japanese tokenization and process cleanup with an independent llama.cpp build. Replace scorer detection in the application, runtime configuration and package validation together.

TRIMASEL would show Mozc results immediately. After the debounce interval, it would pass only permitted context and the reading to local inference. Keep the existing verified model, consent and attribution flow. Skip inference for private input. Discard replies after edits, focus changes, explicit selection, cancellation or commit. Preserve the original order on failure or timeout.

For reordering, match the result to a complete sequence of candidates for the current segments. Keep the original IDs. Apply the chosen sequence in Mozc before committing once. Verify that the displayed text, committed text and learned selection agree. Never learn a preview. Keep Zenz feedback off by default.

Before switching, run both engines on Windows with separate clean profiles and identical synthetic inputs, with Zenz off and on. Compare the first result, top five, boundaries and committed text per case. Check ranking after restart and erasure. Include mixed English, private input, scorer failure and offline startup. Require no regressions on previously correct cases. Remove the fork, its generated bindings and packaging checks only after replacing their functions.

## References

- [Server lifecycle and fork changes](../m1-conversion-core.md)
- [Windows conversion tests](../../crates/trimasel-mozc/tests/conversion.rs)
- [License ledger and model attribution](../design.md#6-licence-ledger)

---

# 日本語

## 背景

TRIMASELはキー入力と入力欄の文脈を専用のMozkey v1.4.0サーバーに渡します。サーバーはローマ字をかなに変換し、読みを文節に分けて候補を返します。選んだ候補の学習とZenzによる入力中の補正も担います。サーバーだけを上流版に替えると補正が失われます。モデルファイルに入っているのは重みで、どの補正を表示して学習するかは別途決める必要があります。

## 選択肢

- [設計判断D14](../design.md)に沿って上流版のサーバーを使います。セッションの操作や候補ID、文節編集、履歴モードを引き継げます。Windowsでの分離と起動処理はTRIMASELで保守します。
- [mozc-ffi v0.3.0](https://github.com/Malorn44/mozc-ffi/tree/v0.3.0)を組み込みます。[ABI 2](https://github.com/Malorn44/mozc-ffi/blob/v0.3.0/core/mozc_ffi.h)にはかなと文節長、直前の文脈を渡せます。予測や学習、履歴消去もできます。ローマ字入力やカーソル移動、候補IDの管理、文字種変換は自前で実装します。プロファイルはプロセスごとに1つで、履歴を読み取り専用にする設定はありません。ライブラリが異常終了するとオーバーレイも停止します。

## 決定

D14の専用サーバーを使い、TRIMASELが必要に応じてCPUでZenzを実行する構成を採用します。品質比較に合格するまで既定の構成は変更しません。

1. 上流Mozcの専用サーバーを使います。上流の定義から通信コードを再生成します。パイプやカーネルオブジェクト、レジストリ、プロファイルを分離し、PIDの照合とジョブによる監視を続けます。
2. 新しいプロファイルで始め、更新時に旧データを残します。旧版に戻せますが、以前の候補順位は引き継げません。データ消去の対象には新旧両方を含めます。
3. 既存候補だけを並べ替えます。候補に一致しない補正は破棄します。並べ替えならMozcの選択操作との対応を保てます。候補外の補正には読みの検証や文節への割り当て、Mozcが出さなかった語の学習規則が必要です。

## 影響

現行の[ビルド](../m1-conversion-core.md)はトークナイザーとプロセス監視のパッチもフォークから取得します。独立してビルドしたllama.cppで日本語のトークン分割と終了時の後処理を検証します。アプリでの補正機能の検出と実行時の設定、配布物の検査を同時に更新します。

Mozcの候補をすぐに表示します。入力が一定時間止まったら、利用を許可された文脈と読みだけを端末内の推論処理に渡します。モデルの検証と同意、帰属表示には既存の仕組みを使います。プライベート入力では推論しません。編集やフォーカス移動、明示的な選択、取消、確定の後に届いた結果は破棄します。失敗時や時間切れのときは元の順位を保ちます。

並べ替えでは現在の各文節の候補をつないで補正結果と一致する組み合わせを探し、元のIDを保持します。選択をMozcに反映してから一度だけ確定します。表示と確定結果、学習した候補の一致を検証します。プレビューは学習しません。Zenzへのフィードバック学習は既定でオフにします。

切り替え前にWindowsで新旧それぞれに空のプロファイルを用意します。同じ試験用入力でZenzの有効時と無効時を調べます。各例で先頭候補と上位5件、文節境界、確定結果を比べます。再起動後と履歴消去後の順位も確認します。英語交じりの入力やプライベート入力、補正処理の障害、オフライン起動も試します。現行版で正解した例が退行しないことを切り替えの条件とします。フォークと生成コード、配布物の検査は代替機能を用意してから外します。

## 参考

- [サーバーの起動とフォークの変更点](../m1-conversion-core.md)
- [Windowsの変換テスト](../../crates/trimasel-mozc/tests/conversion.rs)
- [ライセンス台帳とモデルの帰属表示](../design.md#6-ライセンス台帳)
