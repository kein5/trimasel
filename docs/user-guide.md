# TRIMASEL user guide

[日本語](#日本語)

This guide covers the Windows x64 portable release. First launch, offline Japanese conversion (Mozc), license and attribution notices, and committed text delivery to Windows Notepad and standard edit fields are verified on Windows. Operation while wearing a physical VR headset (including Steam Frame) is not verified yet. The labels below match the default Japanese keyboard.

## 1. Install and open the keyboard

1. Extract the entire ZIP to a dedicated folder you can write to, such as `%USERPROFILE%\TRIMASEL-app`. Keep it separate from the data folder `%LOCALAPPDATA%\trimasel\`. Neither folder should contain the other. Keep `mozc` beside `trimasel.exe`. You can use Japanese conversion offline without downloading a model or registering a Windows IME.
2. Start SteamVR, turn on both controllers and run `trimasel.exe` as a regular user. Close the SteamVR dashboard and release both triggers. Wait for `日本語変換オン` before typing Japanese. While conversion starts or is unavailable, keys go through as typed.
3. In a game, check what's behind the keyboard before you pull the trigger. Point either laser at a key, squeeze the trigger and release it to type. Moving well away before releasing cancels the keystroke.
4. Hold the grip over the top bar to move the keyboard. Choose `正面に戻す` to bring it back in front of you. In Generic mode, `閉じる ×` hides the keyboard and keeps your draft. Aim the opposite controller at the wrist button `あ` (left wrist by default) to reopen it.

TRIMASEL reads trigger and grip directly. There is no separate SteamVR binding to install.

### Restart Japanese conversion (after 0.1.0)

If all three automatic restarts fail, open **Menu → Conversion settings** and choose **Restart**. This button appears only when the server has stopped trying to recover. Restarting does not save changes to your settings.

You can keep typing directly while the server starts. Wait for `Japanese conversion on` (`日本語変換オン`) before typing text you want to convert.

### Resize the keyboard (after 0.1.0)

Start with your controllers at least 5 cm apart. Point both lasers at the top bar and squeeze both grips. Spread your hands to enlarge the keyboard or bring them closer to shrink it.

If the keyboard follows one hand, grab the bar with your free hand first. You can then point the other laser at the bar and squeeze the second grip.

Release either grip to keep the new width until you quit. You can still move the keyboard with the other hand.

If tracking stops during a resize, the keyboard returns to its previous width. Release both grips and grab the bar again.

### If typing also activates something in the game

If a game responds as soon as you pull the trigger, cancelling the keystroke cannot undo the action in the game.

Choose a place where an accidental action won't affect anyone. Type one letter in a field that won't send a message. If an object behind the key responds, move the keyboard in front of an empty area and try the same letter again.

If the game still reacts, stop typing and check the game's trigger binding in SteamVR. Changing it is optional. TRIMASEL never changes your bindings.

## 2. Choose where to type

- **Generic (`汎用`)**. Click the destination text box in Windows first. Try a short word and check where it lands. Only committed text reaches the window. Composition stays on the keyboard. With no composition, editing keys such as Backspace and Enter go to the window. Enter may send a message.
- **ASTAROT**. When a compatible app opens a field, the badge changes to `ASTAROT`. The app can supply surrounding text and receives commits directly over a local connection. Closing the field returns the keyboard to Generic mode. Check the badge before continuing.

### Send confirmed text to ASTAROT 0.12.0

Enable the TRIMASEL input node in ASTAROT and apply the workflow. The keyboard still shows Generic. Each time you confirm text, ASTAROT can accept it into the workflow. Check the connected outputs before typing. Accepted text goes only to ASTAROT. Private typing stays in the focused field.

If the receiver is unavailable or refuses the text, TRIMASEL tries the original field. If it cannot confirm the target, it keeps the unsent text. Check the field before retrying or discard the text.

If the reply is lost, check ASTAROT before typing again. TRIMASEL cannot tell whether the workflow received the text and will not send it again.

### Review text from ASTAROT 0.11.0

Start TRIMASEL with `trimasel --astarot-review`. In ASTAROT, enable the TRIMASEL output and turn off direct chatbox output to avoid sending before review. Open the keyboard in Generic mode. Finish any composition and leave private typing before reviewing queued text.

If the message contains a line break, a tab or another control character, the panel says **ASTAROT: review only**. You can read all pages and choose **Discard**. No part of the message goes to VRChat or any other window. This also applies to a trailing line break that is invisible in the preview.

For other messages on Windows, focus the intended field and choose **Type in focused field** on the last page, or choose **Discard** to skip the message.

Linux supports review and discard only. Quitting clears the queue.

## 3. Type Japanese and English together

Type `nihon`, press `Space / 変換` and choose `日本` if offered. Use `▼ 他の候補` for more choices or keys 1–7 for the displayed candidates during conversion. Press `確定 / Enter` to commit a pending composition. For an English word such as `hello`, Space commits the word and a space when the keyboard selects English.

Check the underlined side of `英 / あ` before committing. Press once to switch between the original letters and Japanese, or again to switch back. The choice applies to that word and can be remembered on your PC.

### Type hiragana without romaji (after 0.1.0)

Finish or cancel the current word. On the letter keyboard, choose **Kana** (五十音) at the right end of the candidate strip. Start on the right with あ and read down each column. Choose **ABC** in the same spot to return to letters when the word is finished.

For `がっこう`, press **か→が**, **が**, **つ→っ**, **っ**, **こ**, **う**. For `ぱ`, press **は→ぱ**, then **ぱ**.

Each selection lasts for one character. Press the same modifier again to go back without typing.

- **Convert** shows the candidates. **Clear** during conversion brings back the reading. With a modifier selected, **Clear** clears that selection first. With just the reading left, it clears the draft.
- **Commit** enters the text. When the draft is empty, that key becomes **Enter** and may send your message. **Bksp** deletes one character while you edit the reading.
- If conversion is starting or unavailable, the kana go straight to your field. The keyboard hides **Kana** during private typing and in password or ASCII-only fields identified by a connected app.

### Choose kana with a flick (after 0.1.0)

Choose **Kana**. With no word in progress, press **Flick** at the left end of the candidate strip. The middle of the keyboard now has twelve keys.

- For か, point at the か key, pull the trigger and release it in place.
- For き, start on the same key and slide left while holding the trigger. Release when き lights up. Slide up for く, right for け or down for こ.
- A **×** means releasing will type nothing. Move to a letter before releasing, or point off the keyboard to cancel the press.

The keys on either side work as on the kana grid. Finish or cancel the word, then choose **Kana** to return to the grid or **ABC** to type letters.

### Japanese punctuation and kaomoji (after 0.1.0)

Finish or cancel the current word. Choose **記号** (Symbols), then **和文** (JP) at the right end of the candidate strip. Select a bracket, punctuation mark or kaomoji to insert it as shown. For example, one press inserts `(^_^)` without pressing Enter. Choose **ABC** at the bottom right to return to letters. The palette stays hidden when a connected app marks its field as password or ASCII only.

### Saved phrases (after 0.1.0)

To reuse a greeting, save it in `%LOCALAPPDATA%\trimasel\phrases.txt` on your PC. TRIMASEL never adds phrases from your typing history. Anyone who can read the file can see the text. Keep secrets out of it.

#### Add a phrase

Close the Phrases panel. Open `%LOCALAPPDATA%\trimasel` in File Explorer. Create the folder if it is missing.

Create or edit `phrases.txt` in Notepad. Use one phrase per line, up to 140 characters each. Save as UTF-8, up to 64 KiB, and close the editor.

Leave out tabs and other control characters. TRIMASEL ignores blank lines and spaces at either end.

#### Preview and insert

Focus the destination and finish or cancel any composition. On the letter keyboard, choose **Phrases** at the left of the candidate strip. Choose a phrase to preview it in full.

**Insert** types the phrase once without pressing Enter. **Close** cancels.

Private typing hides phrases. Connected password and ASCII-only fields also hide them. In Generic mode, turn on private typing before entering a secret.

Check the destination before choosing **Insert**. In Generic mode, Windows can report several fields as one control. On a test page in Edge, switching fields while holding **Insert** put the phrase in the second field on release.

If the destination changes while you hold the trigger, **point that controller away from the keyboard**. Wait for the button highlight to disappear, then release the trigger to cancel.

If the preview is still open, choose **Close**. Whenever the destination changes, focus the intended field, reopen the list and choose the phrase again.

#### Delete a phrase

Choose **Delete…** in its preview and confirm with **Delete**. You can also remove lines in Notepad while the panel is closed.

Reopen **Phrases** to reload the file. Clearing conversion history leaves saved phrases intact.

## 4. Protect secrets and clear learning

- Before entering a secret, finish any draft you want to keep. Turn on `メニュー` → `パスワードなどを入力する`. This discards the draft and sends keys directly without conversion or learning. Turn it off to resume conversion. It starts off each time. Fields marked as passwords by a connected app apply this protection automatically. Generic mode cannot detect password fields.
- To erase learned conversion preferences and word choices permanently, choose `メニュー` → `変換の学習を消す` → `消す`. Settings stay intact. If the keyboard reports a partial failure, retry when Japanese conversion is running.

## 5. Optional Zenz model

**You can skip this download.** Restart TRIMASEL after installing the model. Japanese input works without it.

1. With Mozkey installed, open `メニュー` → `文脈から漢字を選ぶ（Zenz）`. Review the source, destination, attribution and CC BY-SA 4.0 terms for Zenz v3.2 small (Q5_K_M, 73,871,936 bytes). Only choosing `ダウンロード` after viewing the last page starts a download. You can review notices under `ライセンス`.
2. For offline setup, copy `ggml-model-Q5_K_M.gguf` from the source shown on the consent screen into `%LOCALAPPDATA%\trimasel\models\` and choose `ファイルから追加…`.
3. TRIMASEL checks the size and SHA-256. If they differ, replace the file with the specified version. On restart, TRIMASEL passes the verified path to Mozkey. `モデル照合済み` confirms the file check only.

## 6. If text is missing in Generic mode

In Windows Notepad and standard Windows edit fields, committed text including emoji and supplementary characters such as `𠮷` is verified to arrive intact across 20 consecutive long mixed passages. Other applications and other Notepad versions remain unverified. Before retrying a long passage, check what already appeared so you do not duplicate text.

Check focus before retrying. A change of focus can send text to another window. TRIMASEL cannot read the existing text or confirm what appeared. Administrator windows and Windows confirmation prompts are unsupported. Some games ignore Unicode input, drop fast input or mishandle emoji. If your Windows IME interferes, try direct input in the target window. There is no clipboard fallback.

If a warning appears, check what arrived, focus the intended field and choose `もう一度送る` to retry the unsent text or `この文字を捨てる` to discard it. For a failed editing key, close the notice and press the key again if needed.

If replacing the selection would exceed the limit in a standard Windows edit field, TRIMASEL leaves the selected text in place. Make room in the field before choosing `もう一度送る`. TRIMASEL skips lines and editing keys it has already sent.

## 7. Update or remove TRIMASEL

If the program and data folders are the same or one is inside the other, quit TRIMASEL and leave the old folder intact. Extract a fresh copy to a separate folder as described in section 1. Deleting a shared folder can erase your settings and learning history.

- **Keep your data.** Quit TRIMASEL. Replace only the separate program folder to update, or delete it to uninstall.
- **Permanently erase settings, saved phrases, learning, the user dictionary and models.** Choose `メニュー` → `保存データを消して終了` → `消して終了` **before** deleting the program folder. Wait for TRIMASEL to quit.

---

# 日本語

Windows x64 向けポータブル版の利用ガイドです。Windows 上での初回起動、オフラインの日本語変換（Mozc）、ライセンスと帰属の表示、Windows のメモ帳と標準の入力欄への文字入力は確認済みです。実機の VR ヘッドセット（Steam Frame を含む）を装着した状態での動作は未検証です。以下では初期設定の日本語表示を使います。

## 1. 導入してキーボードを開く

1. 書き込みできる専用フォルダー（例：`%USERPROFILE%\TRIMASEL-app`）に ZIP を丸ごと展開します。保存先の `%LOCALAPPDATA%\trimasel\` とは別にし、本体用と保存用のフォルダーは入れ子にしないでください。`mozc` フォルダーは `trimasel.exe` と同じ階層に置きます。モデルの取得や Windows IME の登録をせずに、オフラインで日本語変換を使えます。
2. SteamVR を起動して両方のコントローラーの電源を入れ、通常の権限で `trimasel.exe` を起動します。SteamVR ダッシュボードを閉じ、両手のトリガーを一度離します。日本語を打つときは `日本語変換オン` の表示を待ちます。変換の起動中や停止中は打ったキーがそのまま入力されます。
3. ゲーム中はトリガーを引く前にキーボードの奥を確認してください。左右どちらかのレーザーをキーに合わせ、トリガーを引いて離すと入力できます。離す前にキーから大きく外すと打鍵を取り消せます。
4. 上部のバーをグリップでつかんで移動します。`正面に戻す` で目の前に戻せます。汎用モードでは `閉じる ×` で下書きを残してキーボードを隠せます。手首（初期設定は左手）の `あ` を反対の手で選ぶと再び開きます。

TRIMASEL はトリガーとグリップを直接読み取るため、SteamVR に専用のバインディングを追加する必要はありません。

### 日本語変換を再起動する（0.1.0より後の機能）

自動再起動が3回とも失敗したときだけ、「メニュー」→「変換の設定」に「変換を再起動」ボタンが出ます。押しても変更途中の設定は保存されません。

起動中も文字を直接入力できます。日本語に変換したいときは `日本語変換オン`（英語表示では `Japanese conversion on`）の表示を待ってください。

### キーボードの大きさを変える（0.1.0より後の機能）

コントローラー同士を5 cm以上離してください。左右のレーザーで上部の移動バーを指し、両手のグリップを握ります。手を広げるとキーボードが大きくなり、近づけると小さくなります。

キーボードが片手についてくるときは、先に空いている手でバーをつかみます。次にもう一方の手でバーを指してグリップを握ります。

どちらかのグリップを離すと、アプリを終了するまでその幅を保ちます。もう一方の手ではそのままキーボードを動かせます。

大きさを変えている途中で追跡が途切れると元の幅に戻ります。両手のグリップを離してからバーをつかみ直してください。

### 文字を打つとゲームも反応するとき

トリガーを引いた時点で反応するゲームがあります。離す前に打鍵を取り消しても、ゲーム側の操作は元に戻りません。

誤って操作しても誰にも影響しない場所で、メッセージを送信しない欄に1文字だけ打ってみてください。キーの奥にある物が反応したら、何もない場所にキーボードを移して同じ文字をもう一度打ちます。

それでもゲームが反応したら入力を止め、SteamVR でそのゲームのトリガーの割り当てを確認してください。割り当ての変更は任意です。TRIMASEL が割り当てを変更することはありません。

## 2. 入力先を選ぶ

- **`汎用`**。先に Windows の入力欄をクリックします。短い単語で入力先を確認してください。変換中の文字はキーボードにだけ表示され、確定すると入力先に届きます。変換中の文字がないときは Backspace や Enter なども入力先に届きます。Enter でメッセージが送信されることがあります。
- **ASTAROT**。対応アプリが入力欄を開くと表示が `ASTAROT` に変わります。アプリは入力欄の前後の文章を渡すことができ、確定した文字をお使いの PC 内で直接受け取ります。入力欄を閉じると汎用モードに戻ります。続けて打つ前に表示を確認してください。

### 確定した文字を ASTAROT 0.12.0 に送る

ASTAROT で TRIMASEL 入力ノードを有効にしてワークフローを適用します。キーボードの表示は「汎用」のままです。確定するたびに文字がワークフローに届くので、入力前に接続先を確認してください。ASTAROT が受け付けた文字は入力欄には入りません。プライベート入力では入力欄にだけ届きます。

受信先が使えない場合や文字を拒否した場合は元の入力欄に送ります。元の欄を確認できないときは未送信の文字が残ります。入力先を確かめてから送り直すか破棄してください。

応答が途切れると受領の有無がわからないため、TRIMASEL は再送しません。打ち直す前に ASTAROT で受信を確認してください。

### ASTAROT 0.11.0 から届く文を確認する

`trimasel --astarot-review` で起動します。ASTAROT で TRIMASEL への出力を有効にしてください。確認前の送信を防ぐには、チャットボックスへの直接出力を切ります。汎用モードでキーボードを開きます。変換やプライベート入力を終えると、確認待ちの文が表示されます。

改行やタブなどの制御文字を含む文には「ASTAROT：確認のみ」と表示されます。全ページを読んで「破棄」を選べます。VRChat やほかのウィンドウには一文字も入力されません。プレビューで見えない末尾の改行も対象です。

Windows でそれ以外の文を入力するには、入力先の欄を選び、最後のページで「選択中の欄に入力」を押します。入力しないときは「破棄」を選びます。

Linux では確認と破棄だけができます。終了すると確認待ちの文は消えます。

## 3. 日本語と英語を続けて打つ

`nihon` と打ち、`Space / 変換` を押して、候補に `日本` があれば選びます。`▼ 他の候補` でさらに候補を表示できます。変換中は数字キーの 1〜7 でも候補を選べます。未確定の文字は `確定 / Enter` で確定します。`hello` などの単語が英語と判定されたときは、Space で単語と半角スペースが確定します。

確定前に `英 / あ` の下線を確認します。1回押すと打ったままの英字と日本語が切り替わり、もう1回押すと戻ります。切替はその単語にだけ適用され、選び方はお使いの PC に記憶できます。

### ローマ字を使わずにひらがなを打つ（0.1.0より後の機能）

入力中の文字を確定するか取り消してから、英字面の候補欄の右端で「五十音」を押してください。右の「あ」から縦にかなが並びます。入力を終えたら同じ位置の「ABC」で英字面に戻れます。

「がっこう」は「濁音」「が」「小文字」「っ」「こ」「う」の順に押します。「ぱ」は「半濁音」「ぱ」の順です。

1文字打つと元の配列に戻ります。文字を打たずに戻るには、選んだ種類をもう一度押します。

- 「変換」で候補を表示します。変換中に「取消」を押すと読みが戻ります。濁音などを選んでいれば、先にその選択だけを解除します。読みだけが残った状態で「取消」を押すと下書きを消します。
- 「確定」で文字が入ります。下書きが空になると同じキーが「Enter」に変わり、押すとメッセージが送信されることがあります。読みを直すときは「消す」で1文字ずつ消せます。
- 変換の起動中や停止中は、かながそのまま入力欄に入ります。プライベート入力中は「五十音」を隠します。連携先がパスワード欄やASCII限定欄を指定した場合も同じです。

### フリックでかなを選ぶ（0.1.0より後の機能）

「五十音」を選び、未確定の文字がないときに候補欄の左端で「フリック」を押します。キーボードの中央に12個のキーが並びます。

- 「か」を打つには「か」のキーを指し、トリガーを引いてそのまま離します。
- 「き」を打つには「か」のキーでトリガーを引いたまま左に動かし、「き」に色が付いたら離します。上は「く」、右は「け」、下は「こ」です。
- 「×」が出ているときに離すと何も入りません。離す前なら文字を選び直せます。取り消すにはキーボードの外を指してください。

両端のキーは五十音と同じように使えます。入力を確定するか取り消してから「五十音」を押すと元の配列に戻ります。英字に戻るには「ABC」を押してください。

### 和文記号と顔文字（0.1.0より後の機能）

入力中の文字を確定するか取り消してから、**記号**を押し、候補欄の右端にある**和文**を選びます。括弧や句読点、顔文字を選ぶと、表示どおりに入力できます。たとえば `(^_^)` は1回で入り、Enterは押されません。文字の配列に戻るには右下の **ABC** を押します。連携先のパスワード欄とASCII限定欄では「和文」は表示されません。

### 定型文を使う（0.1.0より後の機能）

よく使う挨拶などをお使いのPCの `%LOCALAPPDATA%\trimasel\phrases.txt` に保存できます。入力履歴から自動で追加されることはありません。ファイルを開くと文がそのまま読めるため、秘密の情報は書かないでください。

#### 追加する

「定型文」の画面を閉じてから、エクスプローラーで `%LOCALAPPDATA%\trimasel` を開きます。フォルダーがなければ作成してください。

メモ帳で `phrases.txt` を作成または編集し、1行に1文ずつ入力します。1文は140文字まで、ファイルは64 KiBまでです。UTF-8で保存してメモ帳を閉じます。

タブなどの制御文字は使えません。空行と行の両端の空白は読み飛ばします。

#### 全文を確認して入力する

入力先を選び、入力中の文字を確定するか取り消します。英字面で候補欄の左端にある「定型文」を押し、使いたい文を選んで全文を確認します。

「入力する」を押すと文が1回だけ入ります。Enterは押されません。取り消すには「閉じる」を押します。

プライベート入力中は定型文を表示しません。連携先のパスワード欄やASCII限定欄でも同様です。汎用モードで秘密の文字を打つ前に、プライベート入力をオンにしてください。

「入力する」を押す前に入力先を確かめてください。汎用モードでは複数の欄がWindowsから同じ入力先に見えることがあります。

Edgeの試験ページでは「入力する」を押したまま別の欄に移ると、離したときに移動先の欄に文が入りました。

トリガーを押している間に入力先が変わったら、**押したまま同じ手でキーボードの外を指します**。ボタンの強調表示が消えてからトリガーを離すと、入力を取り消せます。

確認画面が残っていれば「閉じる」を押します。入力先や連携先の欄が変わったときは、入力したい欄に戻って一覧を開き直し、文を選んでください。

#### 1件削除する

全文を表示して「削除…」を押し、「削除する」で確定します。定型文の画面を閉じてメモ帳で行を消すこともできます。

「定型文」を開き直すと編集内容が反映されます。変換の学習を消しても定型文は残ります。

## 4. 秘密の文字を入力する・学習を消す

- 残したい下書きを確定してから、`メニュー` → `パスワードなどを入力する` をオンにします。下書きは破棄され、変換も学習もせずに直接入力します。変換を再開するときはオフにします。起動時は毎回オフです。接続先のアプリがパスワード欄と指定した場合は自動で保護されます。汎用モードではパスワード欄を判別できません。
- 覚えた変換の順番と単語ごとの選び方を消すには、`メニュー` → `変換の学習を消す` → `消す` を選びます。元には戻せません。設定は残ります。一部を消せなかったと表示されたら、日本語変換が動いているときに再度試してください。

## 5. 任意の Zenz モデル

**ダウンロードは省略できます。** モデルを入れたら TRIMASEL を再起動してください。モデルがなくても日本語は入力できます。

1. Mozkey が入った構成で `メニュー` → `文脈から漢字を選ぶ（Zenz）` を開きます。Zenz v3.2 small（Q5_K_M、73,871,936 バイト）の入手元、保存先、帰属表示、CC BY-SA 4.0 の条件を確認します。最終ページまで表示して `ダウンロード` を選んだときだけ取得が始まります。表記は `ライセンス` でも確認できます。
2. オフラインで導入する場合は同意画面の入手元から取得した `ggml-model-Q5_K_M.gguf` を `%LOCALAPPDATA%\trimasel\models\` にコピーし、`ファイルから追加…` を選びます。
3. TRIMASEL がサイズと SHA-256 を照合します。不一致なら指定の版に置き換えます。再起動時に照合したファイルの場所を Mozkey に伝えます。`モデル照合済み` はファイルの確認だけを示します。

## 6. 汎用モードで文字が届かないとき

Windows のメモ帳と標準の入力欄では、絵文字や「𠮷」などの補助平面の文字を含む長文が、20回連続で欠けずに届くことを確認済みです。ほかのアプリや別の版のメモ帳は未検証です。長文を送り直す前に、すでに届いた範囲を確認して重複を防いでください。

再送前に入力先を確かめます。フォーカスが移ると別のウィンドウに届くことがあります。TRIMASEL は入力欄の既存の文章や実際の入力結果を読み取れません。管理者権限のウィンドウと Windows の確認画面は対象外です。ゲームによっては Unicode 入力を無視したり、速い入力の一部が抜けたり、絵文字が崩れたりします。Windows IME が干渉するときは、入力先を直接入力にして試してください。クリップボードによる代替入力はありません。

警告が出たら、届いた範囲を確認して入力欄を選び直します。`もう一度送る` で未送信分を再送し、`この文字を捨てる` で破棄できます。編集キーが届かなかったときは通知を閉じ、必要に応じて押し直します。

Windows の標準入力欄で選択部分を置き換えると文字数の上限を超える場合、選んだ文字はそのまま残ります。入力欄に空きを作ってから `もう一度送る` を押してください。送信済みの行や編集キーは繰り返しません。

## 7. 更新・削除する

本体と保存データが同じフォルダーにある場合や、一方がもう一方の中にある場合は、TRIMASEL を終了して元のフォルダーを残してください。削除すると設定や学習履歴も失うおそれがあります。第1節に従って別の場所に ZIP を展開し直してください。

- **データを残す場合**は TRIMASEL を終了します。更新するには本体専用のフォルダーだけを置き換えます。アンインストールするにはそのフォルダーだけを削除します。
- **設定・定型文・学習履歴・ユーザー辞書・モデルも完全に消す場合**は、本体フォルダーを削除する**前に** `メニュー` → `保存データを消して終了` → `消して終了` を選び、終了を待ってください。
