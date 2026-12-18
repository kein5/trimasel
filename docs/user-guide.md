# TRIMASEL user guide

[日本語](#日本語)

This guide covers the Windows x64 portable beta. Windows and SteamVR operation is not verified yet because testing so far used a simulated headset on Linux. The labels below match the default Japanese keyboard.

## 1. Install and open the keyboard

1. Extract the entire ZIP to a folder you can write to. Keep `mozc` beside `trimasel.exe`. You can use Japanese conversion offline without downloading a model or registering a Windows IME.
2. Start SteamVR, turn on both controllers and run `trimasel.exe` as a regular user. Close the SteamVR dashboard and release both triggers. Wait for `日本語変換オン` before typing Japanese. While conversion starts or is unavailable, keys go through as typed.
3. Point either laser at a key, squeeze the trigger and release it to type. Move well away before releasing to cancel. TRIMASEL reads trigger and grip directly. There is no separate SteamVR binding to install.
4. Hold the grip over the top bar to move the keyboard. Choose `正面に戻す` to bring it back in front of you. In Generic mode, `閉じる ×` hides the keyboard and keeps your draft. Aim the opposite controller at the wrist button `あ` (left wrist by default) to reopen it.

## 2. Choose where to type

- **Generic (`汎用`)**. Click the destination text box in Windows first. Try a short word and check where it lands. Only committed text reaches the window. Composition stays on the keyboard. With no composition, editing keys such as Backspace and Enter go to the window. Enter may send a message.
- **ASTAROT**. When a compatible app opens a field, the badge changes to `ASTAROT`. The app can supply surrounding text and receives commits directly over a local connection. Closing the field returns the keyboard to Generic mode. Check the badge before continuing.

## 3. Type Japanese and English together

Type `nihon`, press `Space / 変換` and choose `日本` if offered. Use `▼ 他の候補` for more choices or keys 1–7 for the displayed candidates during conversion. Press `確定 / Enter` to commit a pending composition. For an English word such as `hello`, Space commits the word and a space when the keyboard selects English.

Check the underlined side of `英 / あ` before committing. Press once to switch between the original letters and Japanese, or again to switch back. The choice applies to that word and can be remembered on your PC.

## 4. Protect secrets and clear learning

- Before entering a secret, finish any draft you want to keep. Turn on `メニュー` → `パスワードなどを入力する`. This discards the draft and sends keys directly without conversion or learning. Turn it off to resume conversion. It starts off each time. Fields marked as passwords by a connected app apply this protection automatically. Generic mode cannot detect password fields.
- To erase learned conversion preferences and word choices permanently, choose `メニュー` → `変換の学習を消す` → `消す`. Settings stay intact. If the keyboard reports a partial failure, retry when Japanese conversion is running.

## 5. Optional Zenz model

**You can skip this download.** Restart TRIMASEL after installing the model. Japanese input works without it.

1. With Mozkey installed, open `メニュー` → `文脈から漢字を選ぶ（Zenz）`. Review the source, destination, attribution and CC BY-SA 4.0 terms for Zenz v3.2 small (Q5_K_M, 73,871,936 bytes). Only choosing `ダウンロード` after viewing the last page starts a download. You can review notices under `ライセンス`.
2. For offline setup, copy `ggml-model-Q5_K_M.gguf` from the source shown on the consent screen into `%LOCALAPPDATA%\trimasel\models\` and choose `ファイルから追加…`.
3. TRIMASEL checks the size and SHA-256. If they differ, replace the file with the specified version. On restart, TRIMASEL passes the verified path to Mozkey. `モデル照合済み` confirms the file check only.

## 6. If text is missing in Generic mode

In Notepad, emoji and some kanji can turn into replacement characters (�). Check the saved text before sharing it. In a Windows test, Notepad saved four � characters in place of 😀𠮷.

Check focus before retrying. A change of focus can send text to another window. TRIMASEL cannot read the existing text or confirm what appeared. Administrator windows and Windows confirmation prompts are unsupported. Some games ignore Unicode input, drop fast input or mishandle emoji. If your Windows IME interferes, try direct input in the target window. There is no clipboard fallback.

If a warning appears, check what arrived, focus the intended field and choose `もう一度送る` to retry the unsent text or `この文字を捨てる` to discard it. For a failed editing key, close the notice and press the key again if needed.

## 7. Update or remove TRIMASEL

Quit TRIMASEL and replace the extracted folder to update, or delete it to uninstall. Both keep your data in `%LOCALAPPDATA%\trimasel\`. To permanently erase settings, learning, the user dictionary and models, choose `メニュー` → `保存データを消して終了` → `消して終了` **before** deleting the program folder. Wait for TRIMASEL to quit.

---

# 日本語

Windows x64 向けポータブルベータの利用ガイドです。Linux 上の模擬ヘッドセットで試験しており、Windows と SteamVR での動作は未検証です。以下では初期設定の日本語表示を使います。

## 1. 導入してキーボードを開く

1. 書き込みできるフォルダーに ZIP を丸ごと展開します。`mozc` フォルダーは `trimasel.exe` と同じ階層に置きます。モデルの取得や Windows IME の登録をせずに、オフラインで日本語変換を使えます。
2. SteamVR を起動して両方のコントローラーの電源を入れ、通常の権限で `trimasel.exe` を起動します。SteamVR ダッシュボードを閉じ、両手のトリガーを一度離します。日本語を打つときは `日本語変換オン` の表示を待ちます。変換の起動中や停止中は打ったキーがそのまま入力されます。
3. 左右どちらかのレーザーをキーに合わせ、トリガーを引いて離すと入力できます。離す前にキーから大きく外すと取り消せます。トリガーとグリップを直接読み取るため、SteamVR に専用のバインディングを追加する必要はありません。
4. 上部のバーをグリップでつかんで移動します。`正面に戻す` で目の前に戻せます。汎用モードでは `閉じる ×` で下書きを残してキーボードを隠せます。手首（初期設定は左手）の `あ` を反対の手で選ぶと再び開きます。

## 2. 入力先を選ぶ

- **`汎用`**。先に Windows の入力欄をクリックします。短い単語で入力先を確認してください。変換中の文字はキーボードにだけ表示され、確定すると入力先に届きます。変換中の文字がないときは Backspace や Enter なども入力先に届きます。Enter でメッセージが送信されることがあります。
- **ASTAROT**。対応アプリが入力欄を開くと表示が `ASTAROT` に変わります。アプリは入力欄の前後の文章を渡すことができ、確定した文字をお使いの PC 内で直接受け取ります。入力欄を閉じると汎用モードに戻ります。続けて打つ前に表示を確認してください。

## 3. 日本語と英語を続けて打つ

`nihon` と打ち、`Space / 変換` を押して、候補に `日本` があれば選びます。`▼ 他の候補` でさらに候補を表示できます。変換中は数字キーの 1〜7 でも候補を選べます。未確定の文字は `確定 / Enter` で確定します。`hello` などの単語が英語と判定されたときは、Space で単語と半角スペースが確定します。

確定前に `英 / あ` の下線を確認します。1回押すと打ったままの英字と日本語が切り替わり、もう1回押すと戻ります。切替はその単語にだけ適用され、選び方はお使いの PC に記憶できます。

## 4. 秘密の文字を入力する・学習を消す

- 残したい下書きを確定してから、`メニュー` → `パスワードなどを入力する` をオンにします。下書きは破棄され、変換も学習もせずに直接入力します。変換を再開するときはオフにします。起動時は毎回オフです。接続先のアプリがパスワード欄と指定した場合は自動で保護されます。汎用モードではパスワード欄を判別できません。
- 覚えた変換の順番と単語ごとの選び方を消すには、`メニュー` → `変換の学習を消す` → `消す` を選びます。元には戻せません。設定は残ります。一部を消せなかったと表示されたら、日本語変換が動いているときに再度試してください。

## 5. 任意の Zenz モデル

**ダウンロードは省略できます。** モデルを入れたら TRIMASEL を再起動してください。モデルがなくても日本語は入力できます。

1. Mozkey が入った構成で `メニュー` → `文脈から漢字を選ぶ（Zenz）` を開きます。Zenz v3.2 small（Q5_K_M、73,871,936 バイト）の入手元、保存先、帰属表示、CC BY-SA 4.0 の条件を確認します。最終ページまで表示して `ダウンロード` を選んだときだけ取得が始まります。表記は `ライセンス` でも確認できます。
2. オフラインで導入する場合は同意画面の入手元から取得した `ggml-model-Q5_K_M.gguf` を `%LOCALAPPDATA%\trimasel\models\` にコピーし、`ファイルから追加…` を選びます。
3. TRIMASEL がサイズと SHA-256 を照合します。不一致なら指定の版に置き換えます。再起動時に照合したファイルの場所を Mozkey に伝えます。`モデル照合済み` はファイルの確認だけを示します。

## 6. 汎用モードで文字が届かないとき

メモ帳では絵文字や一部の漢字が「�」に変わることがあります。Windowsで試したところ、「😀𠮷」が「����」と保存されました。共有する前に保存した内容を確認してください。

再送前に入力先を確かめます。フォーカスが移ると別のウィンドウに届くことがあります。TRIMASEL は入力欄の既存の文章や実際の入力結果を読み取れません。管理者権限のウィンドウと Windows の確認画面は対象外です。ゲームによっては Unicode 入力を無視したり、速い入力の一部が抜けたり、絵文字が崩れたりします。Windows IME が干渉するときは、入力先を直接入力にして試してください。クリップボードによる代替入力はありません。

警告が出たら、届いた範囲を確認して入力欄を選び直します。`もう一度送る` で未送信分を再送し、`この文字を捨てる` で破棄できます。編集キーが届かなかったときは通知を閉じ、必要に応じて押し直します。

## 7. 更新・削除する

TRIMASEL を終了し、展開したフォルダーを置き換えると更新、削除するとアンインストールできます。どちらも `%LOCALAPPDATA%\trimasel\` のデータは残ります。設定、学習、ユーザー辞書、モデルも完全に消す場合は、本体フォルダーを削除する**前に** `メニュー` → `保存データを消して終了` → `消して終了` を選び、終了を待ってください。
