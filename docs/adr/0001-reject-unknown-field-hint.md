# 0001. Reject unknown `field_hint` values at the protocol boundary

Status: Accepted (2026-12-09, PR #24)
Authoritative language: English; the Japanese edition follows ([日本語](#日本語)).

## Context

`open_keyboard` of the ASTAROT local protocol carries an optional `field_hint` with seven known values ([design.md](../design.md) Section 4.5).

Until 2026-12-09 two crates read that value on their own, and they disagreed about a name neither knows:

- `trimasel-protocol` (M5) refused the message with `invalid_message`.
- `trimasel-modeless` (M3) had `FieldHint::from_protocol`, which read an unknown name as `chat`.

The crates were not connected, so the difference had no effect. The acceptance review of Issues #6 to #11 on 2026-12-06 recorded it. Connecting both crates to `trimasel.exe` needs one rule.

## Options

1. **Reject at the protocol boundary.** An unknown name fails to decode. The client receives `error` with `invalid_message` and `recoverable: true`, and no session opens.
2. **Read an unknown name as `chat` in every layer.** The protocol accepts any string. The field is converted and learned like a chat field.
3. **Read it as `chat` and warn the client.** As option 2, plus an `error` or a new notice that the hint was not understood.

## Decision

Option 1. [Pull request #24](https://github.com/kein5/trimasel/pull/24) applied it to the code as described below and was merged into `develop` on 2026-12-09. The maintainer accepted the decision on the same date.

- `FieldHint` is one typed enum in `trimasel-conversion`. `trimasel-modeless` re-exports it. `FieldHint::from_protocol` was removed.
- `trimasel-protocol` converts its own `field_hint` enum into that type with an exhaustive `match`, and `ProtocolServer` passes it to the engine through `ConversionEngine::set_field_hint`. Below the protocol decoder, no code reads a field kind from a string.

Reasons:

- **A kind this version does not know may be one that must not be converted or learned.** `password`, `ascii_only`, and `url` already exist because some fields must stay away from conversion, learning, and `composition_update`. Reading a new kind of that sort as `chat` would send its text to all three. Refusing sends nothing anywhere.
- **The written rule already was rejection.** design.md Section 4.5, [m5-local-protocol.md](../m5-local-protocol.md), and the protocol tests stated it. The `chat` reading in M3 could not be reached by a client.
- **The client can recover.** The connection stays open, and the client can send `open_keyboard` again with a known value or without `field_hint`.
- **One typed definition cannot drift.** A kind added to the protocol does not compile until the conversion boundary knows it.

## Consequences

- A client that sends a kind added in a later TRIMASEL version to an older TRIMASEL gets `invalid_message` and has to retry with a known value. Option 2 would have opened the keyboard without a retry.
- Unknown JSON fields are still ignored, as the framing rule says. Only an unknown value of `field_hint` is refused.
- Adding a kind means adding it to the enum in `trimasel-conversion` and to the one in `trimasel-protocol`.
- Not decided here: how a client learns which kinds a running TRIMASEL knows before it sends one. `welcome.capabilities` could list them; nothing does so today.

## References

- [design.md](../design.md) Sections 4.4 and 4.5.
- [m5-local-protocol.md](../m5-local-protocol.md) Section 5; [m3-modeless-romaji.md](../m3-modeless-romaji.md) Section 5.
- Tests: `unknown_field_hint_is_rejected` and `field_hints_use_the_same_names_as_the_conversion_boundary` in `crates/trimasel-protocol/src/message.rs`; `the_field_kind_reaches_the_conversion_boundary_for_converted_fields_only` in `crates/trimasel-protocol/tests/protocol.rs`; `the_field_hint_reaches_the_language_decision` in `crates/trimasel-modeless/tests/engine.rs`.

---

# 日本語

## 背景

ASTAROTローカルプロトコルの`open_keyboard`は、任意の項目`field_hint`を持ちます。既知の値は7つです（[design.md](../design.md) 4.5節）。

2026-12-09までは2つのクレートがこの値を別々に読んでおり、どちらも知らない名前の扱いが食い違っていました。

- `trimasel-protocol`（M5）は、メッセージを`invalid_message`で拒否していました。
- `trimasel-modeless`（M3）には`FieldHint::from_protocol`があり、知らない名前を`chat`として読んでいました。

2つのクレートはつながっていなかったため、この違いは動作に現れませんでした。2026-12-06のIssue #6〜#11の受け入れ確認で、この違いが記録されました。両方のクレートを`trimasel.exe`につなぐには、規則を1つにする必要があります。

## 選択肢

1. **プロトコルの境界で拒否する。** 知らない名前はデコードに失敗します。クライアントは`invalid_message`と`recoverable: true`の`error`を受け取り、セッションは開きません。
2. **すべての層で、知らない名前を`chat`として読む。** プロトコルはどんな文字列も受け付けます。その入力欄は、chatの欄と同じように変換と学習の対象になります。
3. **`chat`として読み、クライアントに知らせる。** 選択肢2に加えて、ヒントを理解できなかったことを`error`または新しい通知で伝えます。

## 決定

選択肢1を採用します。[PR #24](https://github.com/kein5/trimasel/pull/24)が次のとおりコードへ反映し、2026-12-09に`develop`へマージされました。保守担当者は同じ日にこの判断を決定済みとしました。

- `FieldHint`は`trimasel-conversion`にある型付きの列挙型で、定義は1つだけです。`trimasel-modeless`はそれを再エクスポートします。`FieldHint::from_protocol`は削除しました。
- `trimasel-protocol`は自分の`field_hint`の列挙型を網羅的な`match`でこの型に変換し、`ProtocolServer`が`ConversionEngine::set_field_hint`でエンジンに渡します。プロトコルのデコーダーより下で、入力欄の種類を文字列から読むコードはありません。

理由:

- **この版が知らない種類の欄は、変換や学習をしてはいけない欄かもしれません。** `password`、`ascii_only`、`url`は、変換、学習、`composition_update`に渡してはいけない入力欄があるために存在します。同じ性質の新しい種類を`chat`として読むと、その文字列が3つすべてに渡ります。拒否すれば、どこにも渡りません。
- **文書上の規則は、もともと拒否でした。** design.md 4.5節、[m5-local-protocol.md](../m5-local-protocol.md)、プロトコルの試験が拒否を明記していました。M3の`chat`としての読み方には、クライアントから到達できませんでした。
- **クライアントは回復できます。** 接続は保たれ、クライアントは既知の値を指定するか`field_hint`を省いて、`open_keyboard`を送り直せます。
- **型付きの定義が1つなら、食い違いが起きません。** プロトコルに種類を追加しても、変換の境界がその種類を知るまでコンパイルできません。

## 影響

- 新しい版のTRIMASELで追加された種類を古いTRIMASELに送ったクライアントは、`invalid_message`を受け取り、既知の値で送り直す必要があります。選択肢2なら、送り直さなくてもキーボードが開きました。
- 知らないJSONの項目は、フレーミングの規則どおり引き続き無視します。拒否するのは`field_hint`の知らない値だけです。
- 種類を追加するときは、`trimasel-conversion`の列挙型と`trimasel-protocol`の列挙型の両方に追加します。
- ここでは決めていないこと: 動いているTRIMASELがどの種類を知っているかを、クライアントが送る前に知る方法。`welcome.capabilities`に並べる方法が考えられますが、現在は何も並べていません。

## 参考

- [design.md](../design.md) 4.4節、4.5節。
- [m5-local-protocol.md](../m5-local-protocol.md) 5節、[m3-modeless-romaji.md](../m3-modeless-romaji.md) 5節。
- 試験: `crates/trimasel-protocol/src/message.rs`の`unknown_field_hint_is_rejected`と`field_hints_use_the_same_names_as_the_conversion_boundary`、`crates/trimasel-protocol/tests/protocol.rs`の`the_field_kind_reaches_the_conversion_boundary_for_converted_fields_only`、`crates/trimasel-modeless/tests/engine.rs`の`the_field_hint_reaches_the_language_decision`。
