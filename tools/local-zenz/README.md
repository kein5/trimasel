# Local Zenz comparison

[日本語](#日本語)

This validation target uses the existing [llama.cpp v0.7.0](https://github.com/ggml-org/llama.cpp/tree/620d2225cc436ab0b001e3200e590e3b286ef9ab) without patches. Build in an x64 MSVC PowerShell session with Ninja. Set `$llama` to a clean checkout, `$build` to a fresh build directory and the three environment variables below to absolute paths.

- `TRIMASEL_TEST_UPSTREAM_MOZC_DIR` holds the isolated upstream server and launcher.
- `TRIMASEL_TEST_MOZKEY_DIR` holds the v1.4.0 reference bundle.
- `TRIMASEL_TEST_GGUF` points to the separately consented Zenz v3.2 small Q5_K_M file. The test checks it against the model catalog. It downloads nothing.

```powershell
cmake -C scripts/llama-release.cmake -S tools/local-zenz -B $build -G Ninja "-DLLAMA_SOURCE=$llama"
if ($LASTEXITCODE) { throw 'CMake failed' }
cmake --build $build --target trimasel_zenz
if ($LASTEXITCODE) { throw 'Build failed' }
Copy-Item "$build/trimasel_zenz.exe" $env:TRIMASEL_TEST_UPSTREAM_MOZC_DIR -ErrorAction Stop
cargo test -p trimasel-mozc --test conversion upstream_candidate_quality_against_mozkey -- --ignored --nocapture
```

Each run uses a fresh profile with learning off. The [18 cases](../../crates/trimasel-mozc/tests/data/homophones.tsv) specify romaji, reading, left context and expected commit. The test records the commit, up to five visible candidates and segment data. Without Zenz both engines use explicit conversion. With Zenz both engines receive the same context and romaji, wait for live correction and commit with Enter. Neither receives an extra conversion key from the test. Both must commit 熱い for tea and 暑い for weather with Zenz. Any previously correct commit that changes fails the test.

Each comparison prints `comparison-start` before opening a session for each case. The line gives the server, Zenz setting, key sequence and case number. `Initial` means direct commit, `OneSpace` one press of Space and `TwoSpaces` two presses. For example, `case=10/18` identifies the tenth row of the 18-case file.

If a correction is still pending, the failure names the case and says whether the check ran before selection or after the last press of Space. Discard the incomplete run and repeat the comparison.

The scorer reads one UTF-8 prompt on stdin and exits after one completion. The tokenizer override applies only in memory. No port is opened. Only the focused segment may change. All other segments must match, and Mozc must already have supplied the replacement ID. Test live editing, history, process cleanup, offline operation and VR responsiveness separately before changing the default. Do not distribute the validation binary.

## Compare the first five candidates

With `--nocapture`, each test prints a `page-summary` for each Zenz setting. Compare the `Initial`, `OneSpace` and `TwoSpaces` results separately.

Each test compares the first five entries on the page returned just before Enter. It uses all entries if there are fewer than five.

Each `page-diff` line gives the key sequence, Zenz setting and four fields from the test case. The last three numbers give the number of entries compared for Mozkey and upstream Mozc, then the first position where the entries differ. Positions start at 1. If one list ends after two matching entries, the first difference is at position 3.

| Field | Count |
|---|---|
| `cases` | Pairs of results for the same input and context. |
| `empty_mozkey` | Cases where Mozkey returned no candidates. |
| `empty_upstream` | Cases where upstream Mozc returned no candidates. |
| `both_empty` | Cases included in both empty counts. |
| `page_diffs` | Cases where text, order or length differs within the first five entries. |

Two empty lists count as a match. Check the empty counts before drawing conclusions about ranking. Even when the lists match, the selected position and committed text can differ. Check `first-space-summary` and `space-summary` separately.

## Check the candidate page after each press of Space

With `--nocapture`, each press of Space produces a `space-page` line. In the `TwoSpaces` test, compare `press=1` and `press=2` for the same case.

The `page` field describes the candidates TRIMASEL returns to the caller.

- `missing` means there is no page.
- `empty` means the page has no candidates.
- `unfocused` means the page has candidates but no selected position.
- `focused` means the selected position is known. Positions count from 1 on the page. Even though the comparison lists only the first five candidates, selecting the sixth gives `position=6`.

The test prints `position=-` when the position is unknown. It never infers a position from the committed text, even if that text appears on the page.

Compare each `space-page` line with the preceding `space-reply` line for the same case and press. The latter describes decoded server replies before TRIMASEL builds the page.

With `replies=1`, `window` describes the candidate window and `words` describes the separate flat list of candidate words. Both use `missing`, `empty`, `unfocused` and `focused` as above.

`replies=0` or `replies=multiple` means the test cannot attribute the page to a single reply.

`outside` means the selected index does not refer to any returned entry. The window uses candidate indices. The flat list counts from its first entry.

`window=no_id` means the selected entry has no candidate ID. TRIMASEL skips entries without IDs when building the page.

A focused entry in `words` does not establish a position on the displayed page. If `window=missing` and `page=missing`, the reply itself lacked the candidate window.

## Find when the displayed text differed

Each `space-steps` line pairs both servers on the same case and keystrokes. For example, `case=3/18` identifies the third of 18 cases. In `TwoSpaces`, the first press comes from that same trial.

`before_equal` compares the displayed text before the first Space, `first_equal` compares it after that press and `commit_equal` compares the text committed by Enter. For example, `before_equal=false` means the previews already differed before either server received the first Space from the test.

`first_position` compares the selected positions after the first press. `final_position` compares them just before Enter. The values are `same`, `different` and `unknown`. If either position is unavailable, the result is `unknown` even when the text matches.

## Compare the commit after one press of Space

On Windows, prepare both bundles and the model. Once Cargo has cached the dependencies, run this command from the TRIMASEL root.

```powershell
cargo test --release --locked --offline -p trimasel-mozc --test conversion -- --ignored --exact upstream_candidate_commit_after_one_space --nocapture
```

For each case the test waits for corrections, presses Space once and commits with Enter. Each `first-space` line shows the text before and after Space and the selected position after Space. Positions count from 1 on the visible page.

If the committed text or position differs, `first-space-diff` lists the two positions and the two commits. Each pair gives Mozkey first and upstream Mozc second.

The comparison uses the candidates TRIMASEL returns to the caller. A dash (`-`) means no selected position is available in that result.

In `first-space-summary`, `commit_diffs` counts different commits across all cases. `positions_compared` counts only cases where both results include a selected position. Of those, `position_diffs` counts pairs with different positions.

## Compare the selection after two presses of Space

Use the same bundles and model on Windows. From the TRIMASEL root, run the [Space test](../../docs/m1-conversion-core.md#32-comparing-the-same-readings-and-preceding-text) after Cargo has cached the locked dependencies.

```powershell
cargo test --release --locked --offline -p trimasel-mozc --test conversion -- --ignored --exact upstream_candidate_focus_after_two_spaces --nocapture
```

The test pairs the two servers' results for each input and preceding text. Each `space-diff` line lists the Zenz setting, the four test fields, the two positions and the two commits. Both pairs give Mozkey first and upstream Mozc second. Positions start at 1 on the visible page.

Read the `space-summary` lines separately for Zenz off (`false`) and on (`true`). Check the case count.

`position_diffs` counts cases with different positions and `commit_diffs` counts cases with different committed text. A case can count toward both.

A passing test can still report differences. Resolve all position differences and rerun the comparison before changing the default.

## Check the Mozkey preview before selection

With Zenz enabled, each test prints one `mozkey-preview` line per Mozkey case after waiting for updates. Read it with the `first-space` line for one press of Space, the `browse` line for two or the next result line for direct commits. The test clears the record before typing each reading, so it excludes warm-up and earlier cases.

| Field | Meaning |
|---|---|
| `pending_seen` | Mozkey reported a pending Zenz correction at least once during typing or the wait. |
| `applied` | Mozkey marked the final preview as corrected before the first Space or Enter. |
| `last_code` | Last [recognized status code](../../docs/m1-conversion-core.md#3-build-and-test) during that interval, or `none` if no code matched. The test omits free-form diagnostics. |
| `after_wait` | Status on the first reply that no longer reports a pending correction after the last wait. |

If that reply gives a recognized code, `after_wait` shows it. Otherwise, `no_code` means the code was missing or empty and `unrecognized` means the test did not recognize the value. The test never prints that value.

If Mozkey never reported a pending correction, `after_wait` shows `not_seen`. If the last reply still reported one, it shows `pending`. A code in `last_code` may come from an earlier reply. For example, `last_code=server_loading` and `after_wait=no_code` mean the reply that ended the wait gave no reason.

For example, `same_as_mozc` means the scorer returned the same text. An `applied=false` result alone does not identify a timeout. Upstream Mozc uses a separate local scorer and does not produce this line.

# 日本語

検証には既存の[llama.cpp v0.7.0](https://github.com/ggml-org/llama.cpp/tree/620d2225cc436ab0b001e3200e590e3b286ef9ab)を無改変で使います。Ninjaが使えるx64 MSVC環境のPowerShellで上記のコマンドを実行します。`$llama`には未変更のソース、`$build`には新しいビルド先を指定します。次の環境変数には絶対パスを設定します。

- `TRIMASEL_TEST_UPSTREAM_MOZC_DIR`は分離した上流版サーバーとランチャーのフォルダーです。
- `TRIMASEL_TEST_MOZKEY_DIR`は比較用のv1.4.0のフォルダーです。
- `TRIMASEL_TEST_GGUF`は同意して別途取得したZenz v3.2 small Q5_K_Mのファイルです。テストはモデル台帳と照合します。ダウンロードは行いません。

各試験は新しいプロファイルで学習を無効にして実行します。[18例](../../crates/trimasel-mozc/tests/data/homophones.tsv)にはローマ字、読み、直前の文、期待する確定結果を記載しました。確定結果と表示候補の先頭5件まで、文節情報を記録します。Zenz無効時は両方とも明示的に変換します。有効時は両方に同じ文脈とローマ字を渡し、入力中の補正を待ってEnterで確定します。テストからはどちらにも変換キーを送りません。お茶は「熱い」、気温は「暑い」と両方で確定できることが有効時の条件です。現行版で正解した例が不正解になるとテストは失敗します。

各試験は入力例ごとにセッションを開く前に `comparison-start` を出力します。サーバー名とZenzの設定に続くのは操作と例番号です。

`Initial` は直接確定する試験です。`OneSpace` はSpaceを1回、`TwoSpaces` は2回押してから確定します。`case=10/18` は試験データ全18行のうち10行目です。

補正待ちで試験が止まると例番号とともに候補を選ぶ前か最後のSpaceの後かを表示します。途中までの結果は集計から外し、比較をやり直してください。

補正プログラムは標準入力からUTF-8で1件を受け取り、結果を返して終了します。トークナイザーの設定はメモリ内だけで変更します。通信ポートは開きません。変更できるのは選択中の文節だけです。他の文節がすべて一致し、置き換える語のIDをMozcが提示済みの場合に限ります。既定の切り替え前に入力中の編集と学習履歴、プロセスの終了、オフライン動作、VRでの応答性を別途検証します。検証用のバイナリは配布しません。

## 先頭5件の候補を比べる

`--nocapture` を付けると各試験がZenzの設定ごとに `page-summary` を出力します。`Initial`、`OneSpace`、`TwoSpaces` の結果を分けて確認してください。

比較するのはEnterを押す直前に返ったページの先頭5件です。5件に満たない場合はすべて比べます。

`page-diff` の各行にはキー操作とZenzの設定、試験データの4項目が並びます。末尾の3つの数値はMozkeyで比べた件数、上流版Mozcで比べた件数、初めて差が出た位置です。

位置は1から数えます。先頭2件が同じで片方の一覧だけがそこで終わる場合、最初の差は3番目です。

| 項目 | 数えるもの |
|---|---|
| `cases` | 入力と直前の文が同じ結果の組 |
| `empty_mozkey` | Mozkeyから候補が返らなかった例 |
| `empty_upstream` | 上流版Mozcから候補が返らなかった例 |
| `both_empty` | 両サーバーとも候補を返さず、上の2項目に重複して数えた例 |
| `page_diffs` | 先頭5件までで候補の文字列や順序、件数が異なる例 |

両方の一覧が空の場合も一致と数えます。候補の順位を評価する前に、一覧が空だった例数を確認してください。

一覧が同じでも選択位置や確定する語が異なる場合があります。`first-space-summary` と `space-summary` も確認してください。

## Spaceを押すたびに候補の一覧と選択位置を確認する

`--nocapture` を付けると、Spaceを押すたびに `space-page` の行が出ます。`TwoSpaces` の試験では同じ例の `press=1` と `press=2` を見比べてください。

`page` はTRIMASELが呼び出し元に返した候補の状態を示します。

- 一覧が返らなければ `missing` です。
- 一覧があっても候補が0件なら `empty` です。
- 候補があっても選択位置が分からなければ `unfocused` です。
- 選択位置が分かれば `focused` です。`position` はページの先頭を1として数えます。先頭5件の外でも、6番目なら `position=6` と表示します。

選択位置が分からないときは `position=-` と表示します。確定した語が候補にあっても、そこから位置を推定しません。

同じ例でSpaceを押すたびに、`space-page` とその直前の `space-reply` を見比べます。`space-reply` は、TRIMASELが一覧を作る前に読み取ったサーバーの応答です。

`replies=1` なら、`window` は表示用の候補一覧を表します。`words` は別のリストに入った全候補を表します。上の4つの値はどちらでも同じ意味です。

`replies=0` または `replies=multiple` の場合、どの応答から一覧ができたかを特定できません。

`outside` は選択位置に該当する候補が応答にない場合です。表示用の一覧では候補に付いた番号を使い、全候補のリストでは先頭から数えます。

`window=no_id` は選択中の候補に識別子がない場合です。TRIMASELは識別子のない候補を一覧から外します。

`words` に選択位置があっても、表示したページの選択位置は分かりません。`window=missing` と `page=missing` がそろえば、サーバーの応答にも表示用の候補一覧がなかったと分かります。

## どの段階で表示が違ったかを調べる

`space-steps` の各行で、同じ例に同じキーを送った結果を比べます。`case=3/18` は18例のうち3番目です。`TwoSpaces` の途中の状態はその試行で1回目のSpaceを押した直後に記録します。

`before_equal` は最初のSpaceを押す前の表示が一致したかを示します。`first_equal` は1回押した後の表示、`commit_equal` はEnterで確定した語を比べます。たとえば `before_equal=false` なら、Spaceを押す前にすでに差がありました。

`first_position` は1回押した後の選択位置、`final_position` は確定直前の選択位置を比べます。一致は `same`、相違は `different` です。どちらかの位置が分からなければ、文字が同じでも `unknown` です。

## Spaceを1回押して確定した語を比べる

Windowsで両サーバーとモデルを用意し、依存パッケージの取得後にTRIMASELのルートから実行します。

```powershell
cargo test --release --locked --offline -p trimasel-mozc --test conversion -- --ignored --exact upstream_candidate_commit_after_one_space --nocapture
```

各例で補正を待ち、Spaceを1回押してからEnterで確定します。`first-space` の行にSpaceを押す前後の表示と押した後の選択位置を記録します。選択位置は表示中のページの先頭が1です。

確定した語か選択位置に差があると `first-space-diff` の行に両者の位置と語が並びます。どちらもMozkeyが先で上流版Mozcが後です。

比較にはTRIMASELが呼び出し元に返す候補を使います。選択位置が分からない場合の表示は `-` です。

`first-space-summary` の `commit_diffs` は全例で確定した語を比べたときに差があった例数です。`positions_compared` は両方の結果に選択位置がある例数です。そのうち位置が異なる例を `position_diffs` に数えます。

## Spaceを2回押したときの選択位置を比べる

Windowsで上の試験と同じサーバーとモデルを使います。依存パッケージを取得済みの状態で、TRIMASELのルートから[Spaceの試験](../../docs/m1-conversion-core.md#32-同じ読みと前の文を使った比較)を実行してください。

```powershell
cargo test --release --locked --offline -p trimasel-mozc --test conversion -- --ignored --exact upstream_candidate_focus_after_two_spaces --nocapture
```

入力と直前の文が同じ例を両サーバーで照合します。差があると `space-diff` の行にZenzの設定と試験データの4項目、両者の選択位置と確定した語が並びます。

位置も語もMozkeyが先で、上流版Mozcが後です。表示中のページの先頭を1と数えます。

`space-summary` の行でZenzの無効時（`false`）と有効時（`true`）の例数をそれぞれ確認してください。

`position_diffs` は選択位置が違う例の数で、`commit_diffs` は確定した語が違う例の数です。同じ例で位置も語も異なるときは、それぞれに1件ずつ加えます。

試験に合格しても選択位置に差が残る場合があります。選択位置の差をすべて解消し、再試験で一致を確認してから既定を切り替えます。

## 選択前のMozkeyの表示を調べる

Zenzが有効な場合は各試験でMozkeyの補正を待ってから `mozkey-preview` を出力します。Spaceが1回なら `first-space`、2回なら `browse` の行と見比べてください。直接確定したときは直後の結果の行と見比べます。

読みを入力する前に毎回記録を消すため、準備運転や前の例の結果は含みません。

| 項目 | 読み方 |
|---|---|
| `pending_seen` | 読みの入力中か補正を待つ間に、Mozkeyが一度でも補正待ちを報告すると `true` になります。 |
| `applied` | 最初のSpaceかEnterを押す直前の表示をMozkeyが補正済みとした場合に `true` になります。 |
| `last_code` | その間に受け取った[既知の状態コード](../../docs/m1-conversion-core.md#3-ビルドと試験)のうち最後のものです。既知のコードが届かなければ `none` になります。自由記述は記録しません。 |
| `after_wait` | 最後の補正待ちが終わったときの応答を示します。 |

この応答に既知のコードがあると、`after_wait` にそのコードが出ます。コードがないか空の場合は `no_code`、未知の値の場合は `unrecognized` と表示します。未知の値そのものは記録しません。

`after_wait` は補正待ちの応答が一度もなければ `not_seen`、最後の応答でも待ちが続いていれば `pending` になります。

`last_code` は以前の応答の値が残ることがあります。例えば `last_code=server_loading` で `after_wait=no_code` の場合、待ちが終わったときの応答に理由はありません。

たとえば `same_as_mozc` は補正プログラムが同じ語を返したことを示します。`applied=false` だけでは時間切れと判断できません。上流版Mozcでは別の補正プログラムを使うため、この行は出ません。
