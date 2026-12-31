# Compare SteamVR overlay uploads on Windows

The two comparison modes each send 220 different 1600 × 800 RGBA images to a temporary overlay. This test checks whether repeated uploads stop working and whether SteamVR returns the correct pixels.

It uses no keyboard input or field content. It runs outside the TRIMASEL build and leaves the app's upload method unchanged.

[日本語](#日本語)

## Build

Use an x64 Visual Studio developer prompt with the Windows SDK. Put [OpenVR v2.15.6's openvr_capi.h](https://github.com/ValveSoftware/openvr/blob/v2.15.6/headers/openvr_capi.h) in a separate include directory. Its SHA-256 is `3d32d8eb5bcbe2e250610123aee8142c68f0e7d4da823f87513b6a2a333078d7`. This is the [OpenVR version used in M2](../../docs/m2-overlay.md#6-pinned-versions-and-licenses-14-day-rule-checked-on-2026-12-01). No SDK files or DLLs are bundled.

In an empty build directory, substitute your source and header paths.

```bat
set "SRC=C:\src\trimasel\tools\overlay-upload"
set "OVR=C:\src\openvr-2.15.6\headers"
cl /std:c++17 /O2 /W4 /WX /EHsc /MT /external:I"%OVR%" /external:W0 "%SRC%\compare.cpp" /Fe:compare.exe /link d3d11.lib dxgi.lib psapi.lib
```

## Run

Use a test session with SteamVR running and tracking active. Leave the dashboard closed and the headset off your head. The test shows a solid panel. The raw run can use over 1 GiB of memory. The test requires at least 5 GiB of available physical memory at startup and stops if a sampled process working set reaches 1,280 MiB.

Set `VRDLL` to the absolute path of your installed SteamVR library. Run the commands separately so that a failure in one process does not skip the other.

```bat
set "VRDLL=C:\Program Files (x86)\Steam\steamapps\common\SteamVR\bin\win64\openvr_api.dll"
compare.exe raw "%VRDLL%"
compare.exe texture "%VRDLL%"
```

## Read the result

Both comparison modes change the red channel of the first pixel on every update and wait 65 ms after each submission. `raw` uses `SetOverlayRaw`. `texture` uses the adapter selected by SteamVR, updates one Direct3D 11 texture and submits it with `SetOverlayTexture`.

For either comparison mode, a pass requires `PASS completed=220` and exit code 0. The test checks visibility on every update. It compares every byte of the image returned by `GetOverlayImageData` at updates 1, 33, 201, 202 and 220, and once more after hiding and showing the overlay. It then clears the image and destroys the overlay.

Exit code 2 means the arguments or library path need checking. Exit code 1 means the run failed. Read the `FAILED` line first. For example, `interrupted completed=201` followed by `FAILED SetOverlayRaw VROverlayError_RequestFailed` places the failed upload at 202. A visibility or readback failure after an upload has a different meaning.

For a repeat test, alternate the two commands five times. Record the OS and SteamVR versions, GPU and driver, exit codes, and the first failure for each run. Compare `ws` (process working set in bytes) and `handles` at updates 40 and 200 in the same process. Those counters do not identify the cause of a failure or measure total GPU memory. Readback checks the submitted pixels, not the view through a headset.

## Check shorter intervals separately

```bat
compare.exe texture-fast "%VRDLL%"
```

This mode requests 1,100 updates of the same texture with a 12 ms wait after each submission. The first pixel encodes the update number across its color channels. The test reads back updates 1, 33, 201, 202 and every multiple of 100. It checks the last image again after hiding and showing the overlay. A pass requires `PASS completed=1100` and exit code 0.

In every mode a mismatch prints the expected and observed first pixel and the number of differing pixels. Without sending another image, the test waits 16 ms before each of up to four more reads. If the image matches, the test prints `late` and continues, but still exits with code 1. If it never matches, the test stops. A completed upload count alone cannot establish that every read returned the latest image.

## Check whether the whole preceding image remains

```bat
compare.exe texture-full "%VRDLL%"
```

The `texture-fast` mode changes only the first pixel. The `texture-full` mode changes all 1,280,000 pixels. It uses the same waits, readback points and pass criteria. Each pixel stores the update number in the low 4 bits of each RGB channel.

On a mismatch, `current` counts pixels matching the latest image. From the second update onward, `previous` counts pixels matching the preceding image. Every other pixel counts toward `other`.

For example, `current=0 previous=1280000 other=0` means the entire preceding image came back. If both `current` and `previous` are positive, the readback contains pixels from both updates. These counts describe only the first read. They do not tell you which image the headset displayed.

To check the counts without SteamVR, compile and run the standalone C++17 test.

```bat
cl /std:c++17 /O2 /W4 /WX /EHsc /MT "%SRC%\frame-test.cpp" /Fe:frame-test.exe
frame-test.exe
```

Exit code 0 means all 1,100 colors were distinct and the sample counts matched.

---

# 日本語

比較する2つの方式で、試験専用のオーバーレイに1600×800のRGBA画像を各220回送ります。毎回内容を変え、途中で送れなくなるか、SteamVRから同じ画像を読み戻せるかを確認します。

入力欄の内容やキー操作は使いません。TRIMASEL本体とは別に実行するため、本体の画像の送り方は変わりません。

## ビルド

Windows SDKを使えるVisual Studioのx64開発者コマンドプロンプトを開きます。[OpenVR v2.15.6のopenvr_capi.h](https://github.com/ValveSoftware/openvr/blob/v2.15.6/headers/openvr_capi.h)を別のフォルダーに用意します。

ヘッダーのSHA-256は `3d32d8eb5bcbe2e250610123aee8142c68f0e7d4da823f87513b6a2a333078d7` です。

[M2で使用するOpenVR](../../docs/m2-overlay.md#6-pinned-versions-and-licenses-14-day-rule-checked-on-2026-12-01)と同じ版です。SDKのファイルとDLLは同梱していません。

空のフォルダーで、ソースとヘッダーの場所をお使いの環境に合わせて指定してください。

```bat
set "SRC=C:\src\trimasel\tools\overlay-upload"
set "OVR=C:\src\openvr-2.15.6\headers"
cl /std:c++17 /O2 /W4 /WX /EHsc /MT /external:I"%OVR%" /external:W0 "%SRC%\compare.cpp" /Fe:compare.exe /link d3d11.lib dxgi.lib psapi.lib
```

## 実行

試験用の環境でSteamVRを起動し、追跡が始まってからダッシュボードを閉じます。単色のパネルが出るのでヘッドセットは装着しません。

`raw` ではメモリを1 GiB以上使う場合があります。開始時に物理メモリの空きが5 GiB以上必要です。計測時に試験用プロセスの常駐量が1,280 MiBに達すると試験を止めます。

`VRDLL` にはお使いのSteamVRに付属するDLLの絶対パスを指定します。片方が失敗してももう片方を試せるように、コマンドは別々に実行してください。

```bat
set "VRDLL=C:\Program Files (x86)\Steam\steamapps\common\SteamVR\bin\win64\openvr_api.dll"
compare.exe raw "%VRDLL%"
compare.exe texture "%VRDLL%"
```

## 結果の読み方

どちらも先頭の画素の赤成分を毎回変え、送った後に65ミリ秒待ちます。

`raw` は `SetOverlayRaw` で送ります。`texture` はSteamVRが選んだGPUでDirect3D 11のテクスチャを1枚だけ更新し、`SetOverlayTexture` で送ります。

`PASS completed=220` が出て終了コードが0なら成功です。表示の有無は毎回調べます。

初回と33回目に `GetOverlayImageData` で読み戻した画像を全バイト照合します。201回目と202回目、最後の220回目にも照合します。

非表示にしてから再表示した後も同じ照合を行います。照合を終えたら画像を解除し、オーバーレイを破棄します。

終了コードが2なら引数とDLLの場所を確認してください。1なら試験に失敗しています。`FAILED` の行でどの操作に失敗したか確認します。

`interrupted completed=201` に続いて `FAILED SetOverlayRaw VROverlayError_RequestFailed` と出た場合は202回目の送信で失敗しています。画像を送った後の表示や読み戻しで失敗した場合とは区別してください。

繰り返すときは両方式を交互に5回ずつ実行します。OSとSteamVRの版、GPUとドライバーを記録します。各回の終了コードと最初の失敗も記録してください。

同じプロセスの40回目と200回目で、常駐量をバイトで示す `ws` とハンドル数の `handles` を比べます。この値だけでは失敗の原因もGPUメモリの総使用量も分かりません。

画像の照合だけではヘッドセットを通した見え方は確認できません。

## 短い間隔での追加試験

```bat
compare.exe texture-fast "%VRDLL%"
```

この試験では同じテクスチャを1,100回更新し、送るたびに12ミリ秒待ちます。先頭の画素の色で更新番号を表します。

初回と33回目、201回目と202回目に読み戻します。100回ごとにも照合し、最後の画像は非表示にしてから再表示した後も確認します。

`PASS completed=1100` が出て終了コードが0なら成功です。

どの試験でも画像が一致しない場合は先頭画素の期待値と実際の値に加え、異なる画素の数を表示します。画像は再送せずに16ミリ秒ずつ待ち、最大4回読み直します。

途中で一致すれば `late` と表示して試験を続けます。一致しなければそこで止めます。どちらの場合も終了コードは1です。

送信回数だけでは毎回最新の画像を読み戻せたかは分かりません。

## 直前の画像が全体に残るかを調べる

```bat
compare.exe texture-full "%VRDLL%"
```

`texture-fast` で変わるのは先頭の1画素だけです。`texture-full` では128万画素すべてが変わります。待ち時間と照合のタイミング、合格条件は同じです。

更新番号を4ビットずつに分け、赤と緑と青の下位4ビットに入れます。

画像が一致しない場合、最新の画像と一致する画素数が `current` に出ます。2回目の更新からは直前の画像と一致する画素数が `previous` に出ます。残りの画素数が `other` です。

たとえば `current=0 previous=1280000 other=0` なら、直前の画像が丸ごと戻っています。`current` と `previous` がともに0より大きければ、新旧の画素が混ざっています。

この内訳は最初に読み戻したときのものです。ヘッドセットにどの画像が表示されたかは分かりません。

SteamVRを使わずに集計を確かめるには、次のコマンドで C++17 の試験を実行します。

```bat
cl /std:c++17 /O2 /W4 /WX /EHsc /MT "%SRC%\frame-test.cpp" /Fe:frame-test.exe
frame-test.exe
```

終了コードが0なら、1,100回分の色はすべて異なり、試験用の画像の集計も期待どおりです。
