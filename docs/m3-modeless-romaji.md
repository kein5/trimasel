# M3 no-mode-switch romaji layer: decisions, learning, and evaluation

Status: first M3 work package (Issue #8), 2026-12-01. Authoritative language: English; the Japanese edition follows ([日本語](#日本語)).

## 1. What this package contains

| Path | Role |
|---|---|
| `crates/trimasel-modeless` | OS-independent no-mode-switch layer above `ConversionEngine` (design Section 3.6). Depends only on `trimasel-conversion`; no third-party crates. |
| `src/classify.rs` | Language decision for one token: signals, segmentation into Japanese and English runs, field hints. |
| `src/romaji.rs` | Clean-room reader that decides whether letters read as natural romaji. |
| `src/lexicon.rs`, `data/english.txt` | Compact English lexicon written for TRIMASEL (994 words). |
| `src/syntax.rs` | URL, e-mail, path, mention, tag, identifier, version, number, and contraction detection. |
| `src/store.rs`, `src/json.rs` | Local override store (`overrides.json`) with a small JSON reader. |
| `src/composer.rs` | `ModelessComposer`: the input controller that drives a `ConversionEngine` session. |
| `tests/eval.rs`, `tests/data/mixed_eval.tsv` | Mixed-language evaluation suite with regression thresholds. |
| `tests/composer.rs`, `tests/store.rs` | Scenario tests over a fake engine, and store file tests. |

Nothing in this crate is copied or derived from Meltype or any other copyleft project. The romaji reader, the lexicon, and the evaluation set were written for TRIMASEL.

## 2. How a token's language is decided

A token is the raw key sequence typed since the last commit or `Space`. Signals are checked in this order; the first one that applies decides:

1. **Field hint** `ascii_only`, `url`, or `password`: keys are typed directly (Section 5).
2. **Your earlier choice** for this exact token (local learning, Section 4).
3. **Field hint** `ascii_preferred`: English first; Japanese stays one press away.
4. **Syntax**: URLs (`https://`, `www.`, `host.tld`), e-mail addresses, paths, `@mentions`, `#tags`, `snake_case`, `camelCase`, letters followed by digits (`user123`; plain alphanumeric tokens that also have letters after digits, such as `quest3de`, continue to step 5), versions (`v1.2`, `1.2.3`), number blocks (`123`, `1,000`, `10:30`, `50%`), and contractions (`let's`). A whole or decimal number followed by romaji other than the exact suffix `min` (`3ji`, `100en`, `1.5jikan`) is a Japanese counter. Only the integer part accepts commas in groups of three digits. A time (`10:30kara`, `1:23:45de`, `1:23.45de`) or a ratio (`16:9no`) with one or two colons counts as one number, and so does a percentage (`50%kurai`, `10-20%no`). Two numbers with a `~` between them are a range (`3~4nin`). Romaji may also come before the number (`ashita9jini`, `10ji20pun`, `2-3nin`). The token stays English when no romaji follows the last number (`mario64`, `1on1`, `090-`), when a percentage is followed by an English word that the lexicon lists or that you taught (`100%sure`), or when the letters before a number are a single letter (`e2e`, `i18n`), a lexicon word marked as English, or a word you taught as English (`one2one`). Sentence punctuation next to such Japanese separates the token into parts, and each part is judged by these rules (`3ji,ikou` is Japanese, `ok,3ji` is `ok,` + `3時`). Punctuation between two digits belongs to the number. In two cases the parts are not judged by the number rule: when the token as a whole is a URL, e-mail address, path, mention, tag, version, or contraction (`@neko,3ji`), and when a period or a `~` stands between parts and one of them is not Japanese (`1nen.pdf`, `1234abe~1`), because a period may also start a file extension and a `~` may belong to a Git revision.

   A whole or decimal number followed only by `min` stays in English (`5min`, `1.5min`, `ok,5min`). A learned choice still takes priority.

   This rule excludes standalone `min`, longer readings like `5minami`, words with a prefix like `ato5min`, times and ranges. In `5min,ikou`, only `ikou` reads as Japanese. The period and tilde exceptions above keep all of `5min.ikou` and `5min~ikou` in English.
5. **Segmentation** of the letters into runs, choosing the cheapest explanation:
   - Japanese run: letters that read as natural romaji (`romaji.rs`). Spellings that only reach rare or small kana (`la`, `xtu`, `kwa`, `ca`, `wi`, `va`, `thu`) do not count as natural.
   - English run: a lexicon word, an English word you taught by learning, a known English word followed by digits (`quest3`, `windows11`), or letters that do not read as romaji (unknown English, more expensive). A known English word followed by digits splits before a Japanese run of two or more romaji letters when the token contains only letters, digits, and `,`/`!`/`?` (no `camelCase`, hyphens, `.`, `~`, or other symbols: `quest3de` is `quest3` + `で`, `windows11ni` is `windows11` + `に`), while a single trailing letter stays English (`iphone16e`, `test1a`). Neighbouring runs that together are known words joined by hyphens become one English run (`friend-only`, `check-in`, `face-to-face`). Every word has to be in the lexicon or taught, and at least one has to be marked as English. An ambiguous word at either end has to end in `n` (`in`, `on`). Otherwise the `-` stays a long vowel (`so-cool` is `そーcool`, `ok-yo` is `okーよ`). Only whole runs are joined, so `ok-onegai` is `okーおねがい` although `one` is an English word.
   - Uppercase letters (typed with `Shift`) never belong to a Japanese run.

Rules that keep the decision predictable:

- **A token whose letters all read as natural romaji is never split.** It is Japanese, unless the whole token is a lexicon word marked as English (`game`, `time`), known words joined by hyphens (`game-time`, `one-to-one`), or an ambiguous word right after an English word.
- **Ambiguous words** (`no`, `to`, `me`, `go`, `ai`, `in`, `do`, ...; marked `?` in the lexicon) are English only directly after an English word (across a `Space`). At the start of a message or after Japanese they stay Japanese. Inside a token they never anchor a split, so `githubno` keeps `の` and `Tokyo` stays one word.
- **Loanwords with `wi`**: `wi` counts as natural romaji only inside a few everyday loanwords, which `romaji.rs` lists (`harowin`, `windou`, `wirusu`, `wisuki-`). A token with such a word in it follows the no-split rule above. The list is short by maintainer decision (2026-12-25), so that English words before Japanese still split (`wifiga`, `winshita`). The price is a few rare misreadings: `windoushiyou` reads as `ウィンドウ`, not as `win` + `どうしよう`. In other loanwords the `wi` stays as letters (`suwingu` is `すwingう`).
- **Pronouns** (`ore`, `kore`, `sore`, `are`, `dore`, `dare`, `kare`) at the start of a token keep their `re` when an English word follows: `orequestda` is `おれquestだ`, although `request` is a lexicon word too.
- **Plurals in `-s`**: when both a singular English word and its `-s` plural are known (`friend` and `friends`, `setting` and `settings`), the plural yields its `s` before a Japanese run starting with a vowel or `hi`/`hu`/`ho` (`friendsuru` is `friendする`, `settingshita` is `settingした`, `modshokai` is `modしょかい`). Non-plural words (`https`, `thanks`), plurals before `ha` (`は`), `he`-started Japanese words (`settingshenkou` is `settingsへんこう`), or other particles (`friendsga` is `friendsが`), and plurals alone or in English compounds (`friends`, `friends-only`) keep the `s`.
- **Punctuation only** (`.`, `!`, `~`) follows the previous word's language.
- **Laughter at the end of a word.** After a complete Japanese romaji reading of at least two morae, a final lowercase `w` or a row of them stays as typed. For example, `sugoiwww` shows as `すごいwww`. The Japanese part still converts, and laughter does not make the next word follow English. Keep typing a vowel and the last `w` can still form a syllable (`sugoiwa` gives `すごいわ`). The rule leaves standalone `www`, known English words such as `rainbow`, and your learned choices alone.
- **Emoticons at the end of a word.** If a romaji word reads as Japanese, a final `<3` or `(^o^)` stays as typed. You can include one `~` before the emoticon. For example, `suki<3` reads as `すき<3` and `kawaii~(^o^)` as `かわいい～(^o^)`.

  A single letter followed directly by `<3` stays as typed (`i<3`). A comparison with a longer variable name can still look like Japanese followed by a heart.
- **A tilde** (`~`) counts as sentence punctuation. A Japanese word stays Japanese with it, and the tilde becomes `～` (`sugoi~` is `すごい～`, `e~to` is `え～と`). An English word keeps it as typed (`hello~`). When every part around a tilde reads as romaji, the parts are one Japanese word (`one~chan` is `おね～ちゃん`), unless each of them is an English word (`game~time`). Paths (`~/notes`) stay as typed, and so does a token in which a number follows the tilde and no romaji follows the number (`HEAD~1`, `10~20`).
- Costs: every run costs 6 plus 2 per letter (1 per letter for lexicon words, so the longer English word wins a tie); unknown English costs 16 plus 3 per letter.

Zenz is not used for the language decision. The V3 baseline (Issue #4, 2026-11-30) found that Mozc's romaji table consumes English letters before conversion and that Zenz declines most mixed input through its protection rules, so English has to be split off before conversion. Zenz still corrects the Japanese runs and sees the split-off English text as preceding context.

## 3. Keys and commands in `ModelessComposer`

Every key of the active token is also sent to the engine (letters in lowercase), so Mozc's Japanese reading and candidates stay intact while the token is shown as English. The engine composition is rebuilt from the raw keys (revert and type again) whenever the composer edits the token itself.

| Key / command | English token | Japanese token | Mixed token |
|---|---|---|---|
| Letter | appended | appended; while converting, Mozc commits the conversion and a new token starts | appended; a known English word (listed, learned, hyphenated, or numbered) typed directly before Japanese is split off once the Japanese part has two or more kana and the token, or its part after a hyphen, can no longer become a lexicon word (`githubnowo` -> `github` + `のを`). After hyphenated English with another hyphen (`up-and-`), nothing is split off |
| `Space` | commits the word plus a half-width space | starts conversion, then moves to the next candidate | English runs are kept; Japanese runs before the last one are converted with the engine's first candidate; the last run converts (Japanese) or commits with a space (English) |
| `Enter` | commits as typed | commits what the engine shows | like `Space`, but the last run is committed as shown |
| `Backspace` | removes one character | removes one romaji unit (`sha`); while converting, returns to composition | removes one character; with nothing left, reopens the last split-off English word |
| `英 / あ` | flips to Japanese | flips to English (while converting, returns to the typed word) | flips to "everything as typed"; pressed again, to Japanese |
| Candidate strip | raw ASCII first, then the Japanese reading or Mozc's candidates | Mozc's candidates with the raw ASCII inserted second | the mixed reading (e.g. `githubの、`; see below), the original input (`githubno、`), Mozc's composition |
| `Escape` | discards the composition | while converting, returns to composition; otherwise discards | discards |
| Cursor keys | hand the token to the engine (no learning for that token) | same | same |

Picking the mixed reading commits it as shown, without kanji conversion. The entry shows a last `n` already as `ん`, while the preview keeps the `n` until the next key. It leaves out an English word that was already split off. That word stays in the preview and is committed first.

With nothing composed, `Space` types a half-width space and `Enter`, `Backspace`, `Tab`, and cursor keys are left to the target field (`consumed == false`). When the conversion server is unavailable (`ResilientEngine` in fallback), the active composition is committed as typed and later keys are typed directly, so no key is lost.

The composer appends committed text to the preceding context it sends to the engine (`ComposerConfig::track_context`, 200 characters), so Mozc and Zenz see what was typed earlier in the session. `set_context` replaces it with the field's real context.

In Generic mode the keyboard also reports the keys the focused window received (`key_delivered`), so the next word is not judged by text that is gone:

- `Backspace` takes the last character out of the context.
- `Enter` keeps the earlier text as context for the next line. The next `Backspace` takes back the line break first.
- The arrow keys, `Home`, `End`, and `Tab` clear the context, because other text may stand before the cursor.

Text the window refused stays in the context while the delivery notice waits for your choice. `Send again` keeps it there. When you choose `Discard this text`, the keyboard reports that (`text_discarded`), and the part that never arrived leaves the context. A word you had already started is still judged and converted as the word after that text.

When no text is left in the context, TRIMASEL also opens a new session of the conversion engine as soon as you start a word with nothing being typed. Mozc otherwise goes on converting after the words it committed itself. A `Backspace`, `Enter`, or arrow key that the window refused changes nothing.

## 4. Local learning and "Clear learning history"

- **What is stored**: the token (without edge punctuation, case kept, at most 64 characters) and the language you chose, with a count and a change order. Nothing else, and no time stamps.
- For valid tokens, missing `count` and `seq` fields default to 1 and 0 respectively. When present, each must be an unsigned 64-bit integer. TRIMASEL rejects an invalid value and leaves the file untouched. Counts above the unsigned 32-bit maximum are capped at that maximum.
- If several entries name the same case-sensitive token, TRIMASEL keeps the language and count from the entry with the highest `seq` before applying the size limit. If the numbers tie, the last such entry wins.
- **When it is written**: only when you commit a token whose language you chose yourself (`英 / あ`, or picking the other-language candidate). Choosing the default language again removes the entry. Typing alone never writes.
- **Where**: `StoragePaths::overrides_file`, which is `%LOCALAPPDATA%\trimasel\profile\overrides.json` on Windows. The file is written atomically (temporary file, then rename). The default limit is 2,000 entries. Opening a larger file keeps the most recently changed entries in memory and leaves the file untouched until the next save. A damaged file is reported (`InvalidData`) and left untouched. `trimasel.exe` then keeps the choices of that run in memory only (`OverrideStore::in_memory_instead_of`).
- TRIMASEL reads UTF-8 files with or without a leading byte order mark (BOM) and saves them without a BOM.
- **Effect**: a remembered token wins over every signal except the direct-input field hints. Remembered English words (letters only) also help segmentation, so after you teach `trimasel`, `trimaselde` splits as `trimasel` + `で`. A token that reads as romaji as a whole is still never split.
- **Clear learning history** (`ModelessEngine::clear_learning_history`): deletes every entry and the file, and asks the engine to delete its own learning data (Mozc `CLEAR_USER_HISTORY` and `CLEAR_USER_PREDICTION` in the isolated profile). Since 2026-12-09 it also deletes a file that could not be read at startup; before that date the file stayed on your PC. TRIMASEL tries to remove both `overrides.json` and `overrides.json.tmp` even if one removal fails. The report gives separate results for local choices and Mozc learning data. If the conversion server is down, the Mozc result is `Unavailable`. `trimasel.exe` reaches it from the menu item `変換の学習を消す` through `ConversionEngine::clear_user_history()`, which `ModelessEngine` implements and which returns the first failure. `ModelessComposer::clear_learning_history` does the same two steps through a composer's store and engine; as of 2026-12-09 only the tests call it.

Before saving, TRIMASEL removes any leftover `overrides.json.tmp` and creates a new file exclusively. This keeps a save from overwriting another file linked to the temporary path.

If writing, flushing, or renaming the temporary file fails, TRIMASEL tries to delete `overrides.json.tmp` and returns the original error to the caller. The choices stay in memory and are included in the next successful save. If TRIMASEL cannot save the removal of a learned choice, select the default language for that word again and commit it to retry.

Each JSON object must have unique keys after escape sequences are decoded. If a key occurs twice in one object, TRIMASEL reports a damaged file and leaves it untouched.

File format (version 1):

```json
{
  "format": "trimasel-overrides",
  "version": 1,
  "entries": [
    {"token": "make", "prefer": "english", "count": 1, "seq": 1}
  ]
}
```

## 5. Private mode and direct fields

- **Private mode** (`field_hint: "password"` or `set_private(true)`): every printable key is committed as typed, `Space` types a space, and other keys go to the field. The composer creates no engine session and sends no key, action, or context to the engine, so no keystroke reaches conversion or Zenz rescoring. It shows no candidates and writes nothing to the override store. Field context set while private is not kept.
- **`ascii_only` and `url` fields**: both use direct input. In `ascii_only`, the composer commits only printable ASCII, including spaces. It leaves other characters unhandled. URL fields also accept non-ASCII text such as `例.jp`.
- **`ascii_preferred`**: composition stays on with English as the default for every token.
- Entering private mode or a direct field discards any composition without committing it, so text from a previous field cannot leak into a password field.

The field hints accepted are the design's `chat`, `search`, `multiline`, `ascii_preferred`, `password` (Section 4.5) and Issue #8's `ascii_only` and `url`. Since 2026-12-09 `FieldHint` is the typed enum of `trimasel-conversion`, re-exported by this crate. `FieldHint::from_protocol`, which read an unknown name as `chat`, was removed: the local protocol rejects an unknown name before it reaches this layer (design Section 4.5).

## 6. Changes outside the new crate

- `ConversionEngine::clear_user_history()` (new trait method with a default that returns `Unsupported`): implemented by `MozcIpcBackend` (sends `CLEAR_USER_HISTORY` and `CLEAR_USER_PREDICTION`), `ResilientEngine` (forwards to the primary engine; `Unavailable` while it is down), and `AsciiFallbackEngine` (`Ok`, nothing stored). Since 2026-12-09 `SharedEngine` implements it too: it forwards the call to the engine it holds, and returns `Unavailable` while the conversion server is still starting. Existing implementations compile unchanged because the method has a default. It is a trait method rather than an `EngineAction` because Mozc handles these commands outside any session.
- If Mozc explicitly rejects the history deletion, TRIMASEL still requests prediction deletion. It reports the rejection if that succeeds or the prediction error if it fails. If the first request times out or its reply cannot be decoded, TRIMASEL stops there.
- `StoragePaths::overrides_file` (new field): `<root>/profile/overrides.json`.
- Added on 2026-12-09 to connect this layer to `trimasel.exe`: `ModelessEngine` (`src/engine.rs`), which wraps a `ConversionEngine` and is one itself, so the keyboard and the local protocol server use the composer through the engine boundary. `TransliterateHalfAscii` calls `toggle_language`, `set_field_hint` sets the field kind, and `clear_user_history` deletes the override store and then the engine's learning data. `ModelessControl` is the handle of the private-typing switch and reports which language the word being typed has. `OverrideStore` became a handle that several engines share. `tests/engine.rs` covers this.
- Calling `ModelessEngine::stop` releases all sessions owned by that instance, including their field context. After restarting, create a new session. Old handles return `UnknownSession` on input.
- `ConversionEngine::key_delivered(session, key)` (new trait method, added on 2026-12-24, with a default that does nothing): `ModelessEngine` implements it, and the overlay calls it after the focused window received a key (Section 3).
- `ConversionEngine::text_discarded(session, text)` (added on 2026-12-24 in the same way): the overlay calls it when you discard text the focused window refused (Section 3).

## 7. Evaluation suite

```sh
cargo test -p trimasel-modeless --test eval -- --nocapture
```

The suite has 394 cases in eight categories: Japanese chat words and phrases, Japanese words that look like English (`same`, `make`, `node`, `site`), English words (including social VR and technology terms), ambiguous short words with and without a preceding English word, syntax (URLs, paths, identifiers), uppercase words, numbers, and mixed tokens such as `vrchatdeworldnihairu`, `githubnoprwomiru`, and `okwakatta` from the V3 baseline. Known hard cases are kept with the answer a user wants, so they count as errors.

Results on 2026-12-24 (Linux x86_64, Rust 1.100.1; the classifier is deterministic, so the figures do not depend on the PC):

| Figure | Result | Regression threshold |
|---|---|---|
| Overall accuracy | 99.0% (390/394) | at least 93% |
| Japanese tokens judged non-Japanese (false positives) | 0.0% (0/196) | at most 2% |
| English recall | 98.8% (168/170) | at least 95% |
| Ambiguous short words | 94.7% (36/38) | at least 90% |
| Mixed tokens split exactly | 92.9% (26/28) | at least 85% |

Remaining errors: `hi` at the start of a message (read as `ひ`), `sushi` after an English word (read as `すし`), `youtubedemiru` (reads as natural romaji, so it is not split), and `fortnitede` (`fortnite` is not in the lexicon, so the token stays English).

Limits of these figures: the cases were written for this package by the same work that tuned the classifier, so they show regressions, not general accuracy. The raw V3 traces mentioned in Issue #8 were not available in this work; only the mixed-input examples recorded in Issue #4 and the design's V3 step 4 were used.

### Separate chat evaluation (2026-12-27)

The same command also scores `tests/data/chat_eval.tsv`. The 72 synthetic examples were written for TRIMASEL and committed before scoring the classifier from `b3b9808`. No classifier or lexicon changes were made for this evaluation. The test rejects repeated inputs across the two sets, ignoring ASCII case. It scores one token at a time at the final decision stage, without previous words or learned preferences. Mixed tokens require exact boundaries and languages.

On Linux x86_64 with Rust 1.100.1, 67/72 matched (93.1%). Japanese scored 20/20, English 19/20, mixed 16/20 and syntax 12/12. These counts set the minimum for each group on subsequent runs.

The classifier read `gotcha` and all of `gamesiyouyo` as Japanese. It ended the English part too early in `voicegaokashii`, `screenshottotta` and `offlineninaru`. Four of the five misses involved joining an English word to romaji. This small, deliberately balanced exercise cannot predict accuracy in live conversations. Use new examples for an independent measurement after tuning.

The separate `tests/data/switch_eval.tsv` set tests a change of language after the previous token. We committed 24 synthetic examples before scoring the classifier from `36c2f6e`. None repeats an input in either earlier set ignoring ASCII case. At the final decision stage with no learned preferences, all 12 English tokens after Japanese and all 12 Japanese tokens after English matched. The test preserves both scores. These are isolated tokens with a supplied previous language. They do not test mixed boundaries within a token or errors carried over from an earlier decision.

The paired examples in `tests/data/boundary_eval.tsv` join each of 16 English words to romaji, once with a particle and once with a verb. We committed the inputs and exact boundaries before scoring `65bc694`. No complete input repeats one in the three earlier sets, ignoring ASCII case. Each group scored 11/16, the regression floor. Seven misses involved `voice`, `screenshot`, `offline` or `battery`. Both `game` examples and `chathiraita` were read entirely as Japanese. The set deliberately revisits difficult words and does not estimate their frequency in conversation.

### 7.1 Consecutive commits in one field (2026-12-30)

Run `cargo test -p trimasel-modeless --test composer chat_sequence_evaluation -- --nocapture`. The 16 original lines and their expected text in `tests/data/sequence_eval.tsv` were committed as `cc63603` before scoring the code at `1c2168c`. None of the 64 inputs repeats another input in this set or the four sets above, ignoring ASCII case.

Each line starts with a fresh composer and an empty in-memory store. Spaces in the file mark Enter presses. The test types each part one character at a time and compares all text committed through Enter. It keeps the preceding result even after a miss.

With the test conversion engine on Linux x86_64 and Rust 1.100.1, 62 of 64 commits matched exactly. All four commits matched on 14 of 16 lines. Kana matched 32/32, ASCII 16/16 and mixed text 14/16. Starting each part with a fresh composer in a separate check gave the same 64 results.

`pinkno` and `ticketno` stayed in ASCII instead of becoming `pinkの` and `ticketの`. The test allows those two unchanged inputs or their intended results. A new miss fails even if one of those two improves. The sample measures these specific sequences with a simulated engine. It cannot predict accuracy in everyday conversation or kanji conversion with Mozc.

### 7.2 Laughter, a following vowel and English words ending in w

The 24 inputs in [w_endings.tsv](../crates/trimasel-mozc/tests/data/w_endings.tsv) and their expected results were fixed before the first run. Each example starts with an empty field and no remembered language choices. History learning is off. The tests do not use a Zenz model.

| Input | Checks |
|---|---|
| Eight Japanese stems with one to three trailing `w` characters | Both the preedit and the text committed by selecting the reading retain the exact number of `w` characters. |
| The same stems followed by `wa` | The preedit ends in `w` before typing `a` and in `わ` afterwards. |
| Eight English words ending in `w` | Enter commits the original spelling. Record any differences in the preedit separately. |

On Windows, set `TRIMASEL_TEST_MOZKEY_DIR` and `TRIMASEL_TEST_UPSTREAM_MOZC_DIR` to the respective [conversion bundles](../crates/trimasel-mozc/tests/common/mod.rs). Run the following command from the repository root.

```text
cargo test --locked -p trimasel-mozc --test modeless -- --ignored --nocapture --test-threads=1
```

On Windows 11, Mozkey and upstream Mozc each matched all eight laughter cases, all eight `wa` cases and seven of eight English spellings. For `allow`, both displayed `allおw` and committed `allow`. For `seesaw`, both displayed `せえさw` and committed `背餌w`.

The test counts that last result as a miss. It accepts that specific mismatch or a correct spelling and fails on other commit errors. A separate check selects `英 / あ` to correct `seesaw`, then enters it again with the same in-memory choices. Both attempts committed `seesaw`. These examples do not measure accuracy across everyday conversations.

## 8. English lexicon: provenance and license

`data/english.txt` was written for TRIMASEL by topic (function words, chat, everyday words, social VR, games, technology, services) and is distributed under TRIMASEL's MIT License. It is not copied or derived from any third-party word list, so it needs no separate notice (`NOTICE.md` Section 7 says so) and adds no dependency subject to the 14-day rule. A test (`builtin_lexicon_is_consistent`) checks that every word is lowercase ASCII, appears once, and carries a `+` (English in practice) or `?` (ambiguous) marker exactly when its letters read as natural romaji.

By maintainer decision (Issue #8, 2026-12-02), TRIMASEL keeps this hand-written list and adds words topic by topic as needed; no external word list is adopted (design Section 5.2).

A word is worth adding when it comes out partly in kana although no Japanese word is spelled that way (`unknown` as `うnknown`, `delete` as `でletえ`). Two kinds of words stay out because they get in the way of Japanese:

- Words that common Japanese contains. `suit` would flash up in the middle of `suita` and `suitou`, and `alive` would read `sukinalive` as `すきn` and `alive` instead of `すきな` and `live`.
- Past forms in `d` after a listed word, which would take the first letter of Japanese after them. Most `-s` plurals also stay out when the singular already keeps them English typed alone; existing plurals (`friends`, `settings`, `files`) yield their `s` to Japanese `s`-syllables in the classifier.

## 9. Known limits

- A token that reads entirely as natural romaji is never split, so an English word typed directly before Japanese without a space stays Japanese when the whole reads as romaji (`youtubedemiru`, `gamede`). Press `Space` after the English word, or `英 / あ`.
- An English word that is not in the lexicon, typed directly before Japanese, is not split unless the Japanese part is long (`fortnitede` stays English).
- An English word that is not in the lexicon can come out in kana, in whole or in part, even when typed alone (`episode` as `えぴそで`). `英 / あ` fixes the word and is remembered.
- When Japanese and the English word after it can be divided in two ways, the longer English word usually wins (`kokodesign` is `ここ` and `design`, not `ここで` and `sign`). Press `Space` or `Enter` before the English word to choose the other one.
- A plural English word directly before a Japanese word that starts with a vowel or `hi`/`hu`/`ho` yields its `s` to the Japanese (`friendsaru` becomes `friendさる`, `settingshozon` becomes `settingしょぞん`). Press `Space` after the plural to keep it as typed.
- A hyphen can become `ー` when one of the words is not in the lexicon (`e-mail`), when the first or the last word is ambiguous and ends in a vowel (`no-problem`, `how-to`, `up-to-date`), or when Japanese directly follows a last word that reads as romaji (`check-indesu`). `英 / あ` fixes the token and is remembered.
- An unlisted English term with a number in it, typed directly before Japanese, is not split unless the Japanese part is long (`mp3wo` stays English), and `1on1de` is read as Japanese because all its letters are natural romaji. Press `Space` after the term, or `英 / あ`. Names and terms such as `me2you` and `go2go` are read as Japanese for the same reason; `英 / あ` fixes them and is remembered.
- Other letters after a number can still be read as romaji even in English words (`2page`) or addresses (`00:16:3e`). After a percentage this happens only when the lexicon does not list the word (`100%pure`) or marks it as ambiguous (`50%more`). `英 / あ` fixes them and is remembered.
- Romaji after a date with slashes stays as typed (`12/24ni`). So does a time after a word and a colon (`jikan:10:30kara`). Press `英 / あ` to convert them.
- A Japanese word, a tilde, and a bare number stay as typed (`ashita~3`), because a Git revision looks the same. A name that reads as romaji becomes Japanese next to a tilde (`foo~`, `~neko`), as it does without one. In a range of letters, only the vowels change (`a~z` is `あ～z`). `英 / あ` fixes all of these and is remembered.
- While you type a number inside Japanese, the token is shown as typed until the next letter arrives (`ashita9`, then `あした9j`).
- Ambiguous words at the start of a message are read as Japanese (`hi`, `no`); one press of `英 / あ` fixes the token and is remembered.
- Japanese runs inside a mixed token, other than the last one, are converted with the engine's first candidate when you press `Space` or `Enter`. To keep them in hiragana, pick the mixed reading in the candidate strip.
- `Backspace` in a Japanese token removes a whole romaji unit (`kya`), not one kana.
- Learning is per token and does not depend on the surrounding words.
- In Generic mode TRIMASEL cannot read the focused window. The preceding context does not change when you switch windows, move the cursor with the mouse, or edit with another keyboard. An arrow key clears the context.

## 10. Not verified

- Section 7.2 covers a small set of lowercase inputs on Windows with Mozkey and upstream Mozc. It does not measure the latency of reverting and retyping a word after `Backspace` or a split. It does not exercise `CLEAR_USER_HISTORY`, `CLEAR_USER_PREDICTION` or Zenz callbacks in a mixed token.
- The keyboard overlay (`trimasel.exe`) uses this layer since 2026-12-09 (design Section 4.1). The candidate strip order and the `英 / あ` key have been checked in headless tests and preview images only, not in a headset.

---

# 日本語

状態: M3（Issue #8）の最初の作業単位、2026-12-01。英語版を正本とします。

## 1. この作業単位に含まれるもの

| パス | 役割 |
|---|---|
| `crates/trimasel-modeless` | `ConversionEngine` の上に置く、OS に依存しないモード切替なしの層（設計書 3.6節）。依存は `trimasel-conversion` だけで、サードパーティのクレートは使いません。 |
| `src/classify.rs` | 1語（トークン）の言語判定。手がかりの評価、日本語と英語の区間への分割、入力欄の種類（field hint）を扱います。 |
| `src/romaji.rs` | 文字列が自然なローマ字として読めるかを判定する、クリーンルームで書いた読み取り処理。 |
| `src/lexicon.rs`、`data/english.txt` | TRIMASEL のために書いた小さな英単語リスト（994語）。 |
| `src/syntax.rs` | URL、メールアドレス、パス、メンション、タグ、識別子、版番号、数字、短縮形の検出。 |
| `src/store.rs`、`src/json.rs` | 端末内の上書き記録（`overrides.json`）と、小さな JSON 読み取り処理。 |
| `src/composer.rs` | `ModelessComposer`。`ConversionEngine` のセッションを操作する入力制御。 |
| `tests/eval.rs`、`tests/data/mixed_eval.tsv` | 回帰基準つきの日英混在評価スイート。 |
| `tests/composer.rs`、`tests/store.rs` | 模擬エンジンを使った操作の試験と、記録ファイルの試験。 |

このクレートには、Meltype をはじめとするコピーレフトなプロジェクトのコードやデータを一切取り込んでいません。ローマ字の読み取り処理、英単語リスト、評価データは TRIMASEL のために書いたものです。

## 2. 語の言語の決め方

トークンは、直前の確定または `Space` のあとに打ったキーの並びです。手がかりを次の順に調べ、最初に当てはまったもので決めます。

1. **入力欄の種類** `ascii_only`、`url`、`password`: キーをそのまま入力します（5節）。
2. **そのトークンに対する以前の選択**（端末内学習、4節）。
3. **入力欄の種類** `ascii_preferred`: 英語を優先し、日本語は1回の操作で選べるまま残します。
4. **構文**: URL（`https://`、`www.`、`host.tld`）、メールアドレス、パス、`@メンション`、`#タグ`、`snake_case`、`camelCase`、英字に続く数字（`user123`。`quest3de` のように数字のあとにも英字が続く英数字だけの語は5番の分割へ進みます）、版番号（`v1.2`、`1.2.3`）、数字のかたまり（`123`、`1,000`、`10:30`、`50%`）、短縮形（`let's`）。整数や小数のあとに `min` 以外のローマ字が続くもの（`3ji`、`100en`、`1.5jikan`）は日本語の助数詞として扱います。整数部分は3桁ごとにコンマで区切れます。コロンが2つまでの時刻（`10:30kara`、`1:23:45de`、`1:23.45de`）と比率（`16:9no`）、割合（`50%kurai`、`10-20%no`）も1つの数字として扱います。2つの数字の間に `~` があれば範囲として扱います（`3~4nin`）。数字の前にローマ字があっても同じです（`ashita9jini`、`10ji20pun`、`2-3nin`）。ただし次のものは英語のままです。最後の数字のあとにローマ字がないもの（`mario64`、`1on1`、`090-`）。割合のあとが英単語リストで英語扱いの語か、学習で英語と覚えた語であるもの（`100%sure`）。数字の前が1文字だけのもの（`e2e`、`i18n`）。数字の前が英単語リストで英語扱いの語か、学習で英語と覚えた語であるもの（`one2one`）。数字入りの日本語の隣に文の句読点があるときは、句読点で区切った部分ごとにこの規則で判定します（`3ji,ikou` は日本語、`ok,3ji` は `ok,` と `3時`）。数字と数字の間の句読点は数字の一部として扱います。次の2つの場合は、部分に数字の規則を当てません。トークン全体が URL、メールアドレス、パス、メンション、タグ、版番号、短縮形のどれかである場合（`@neko,3ji`）。部分の間にピリオドか `~` があり、日本語でない部分を含む場合（`1nen.pdf`、`1234abe~1`）。ピリオドはファイルの拡張子の始まりかもしれず、`~` は Git のリビジョンの一部かもしれないためです。

   整数か小数に `min` だけが続くときは英字のまま残します（`5min`、`1.5min`、`ok,5min`）。学習した選択があれば優先します。

   単独の `min` や `5minami` には適用しません。`ato5min` のように前にローマ字が付く場合や時刻と範囲も対象外です。

   `5min,ikou` では `ikou` だけを日本語として読みます。ピリオドとチルダには上記の例外があるため、`5min.ikou` と `5min~ikou` は全体が英字のままです。
5. **分割**: 文字列を区間に分け、費用がもっとも小さい説明を選びます。
   - 日本語の区間: 自然なローマ字として読める文字列（`romaji.rs`）。まれな仮名や小さい仮名にしか使わない綴り（`la`、`xtu`、`kwa`、`ca`、`wi`、`va`、`thu`）は自然な読みに数えません。
   - 英語の区間: 英単語リストの語、学習で英語と覚えた語、知っている英単語に数字が付いた語（`quest3`、`windows11`）、またはローマ字として読めない文字列（未知の英語。費用が高い）。知っている英単語に数字が付いた語はローマ字2文字以上の日本語の前で分かれます（`quest3de` は `quest3` と `で`、`windows11ni` は `windows11` と `に`）。対象は英数字と `,`・`!`・`?` だけで成り立ち、`camelCase`・ハイフン・`.`・`~` や記号がない語に限ります。数字のあとが1文字だけの型番は英語のままです（`iphone16e`、`test1a`）。隣り合う区間をつなぐと、知っている語をハイフンでつないだ形になる場合は、1つの英語の区間にまとめます（`friend-only`、`check-in`、`face-to-face`）。どの語も英単語リストにあるか学習済みで、1つ以上に英語扱いの印が必要です。最初か最後が曖昧な語なら、`n` で終わる語（`in`、`on`）に限ります。それ以外の `-` は長音のままです（`so-cool` は `そーcool`、`ok-yo` は `okーよ`）。まとめるのは区間の全体だけです。このため `one` が英語の語でも `ok-onegai` は `okーおねがい` になります。
   - 大文字（`Shift` で入力）は日本語の区間に入りません。

判定を予測しやすくするための規則:

- **全体が自然なローマ字として読めるトークンは分割しません。** 日本語として扱います。例外は3つです。トークン全体が英語扱いの印つきの語（`game`、`time`）である場合、知っている語をハイフンでつないだもの（`game-time`、`one-to-one`）である場合、英語の直後に打った曖昧な語である場合です。
- **曖昧な語**（`no`、`to`、`me`、`go`、`ai`、`in`、`do` など。英単語リストで `?` の印）は、英語の語の直後（`Space` をはさんだ次の語）でだけ英語になります。文の頭や日本語の後では日本語のままです。トークンの内部では分割の手がかりにしないので、`githubno` の `の` は日本語のままで、`Tokyo` は1語のままです。
- **`wi` を含む外来語**: `wi` を自然なローマ字として読むのは、`romaji.rs` の一覧にある日常の外来語の中だけです（`harowin`、`windou`、`wirusu`、`wisuki-`）。一覧の語を含むトークンには、上の分割しない規則が当たります。英単語の後に続く日本語を分割し続けるために（`wifiga`、`winshita`）、一覧は短く保ちます（2026-12-25、保守担当者の判断）。その代わり、まれに読み違えます。`windoushiyou` は `win` ＋ `どうしよう` ではなく `ウィンドウ` と読みます。ほかの外来語の `wi` は英字のまま残ります（`suwingu` は `すwingう`）。
- **代名詞**（`ore`、`kore`、`sore`、`are`、`dore`、`dare`、`kare`）がトークンの先頭にあり、その後に英単語が続くときは、代名詞の `re` を英単語に渡しません。`request` もリストの語ですが、`orequestda` は `おれquestだ` になります。
- **`-s` の複数形**: 単数形と `-s` の複数形が両方知られている英単語（`friend` と `friends` など）では、母音または `hi`／`hu`／`ho` で始まる日本語の区間の前で末尾の `s` を日本語へ渡します。たとえば `friendsuru` は `friendする`、`settingshita` は `settingした`、`modshokai` は `modしょかい` です。複数形ではない語（`https` と `thanks`）では残します。`ha`（は）や `he` で始まる語（`settingsha` は `settingsは`、`settingshenkou` は `settingsへんこう`）と助詞（`friendsga` は `friendsが`）、単独や英語の複合語（`friends` や `friends-only`）でも `s` を残します。
- **記号だけのトークン**（`.`、`!`、`~`）は直前の語の言語に合わせます。
- **文末の笑いを表す `w`**。ローマ字で2拍以上の日本語を打ち、末尾に小文字の `w` を1つ以上添えると、`w` の数はそのままで直前の日本語を変換できます。`sugoiwww` の表示は「すごいwww」です。次の語も日本語の後として判定します。`sugoiw` に続けて `a` を打てば「すごいわ」になります。単独の `www` や英単語として登録済みの `rainbow` にはこの規則を適用しません。学習した指定があればそちらを優先します。
- **語末の顔文字**。ローマ字を日本語と判定したときは、末尾の `<3` と `(^o^)` を打ったまま残します。顔文字の前に `~` を1つ挟めます。`suki<3` は「すき<3」、`kawaii~(^o^)` は「かわいい～(^o^)」になります。

  `i<3` のように英字1文字の直後に `<3` が続く比較式はそのまま残します。変数名が2文字以上でローマ字として読める場合は、比較式でも日本語にハートを添えた形になることがあります。
- **チルダ**（`~`）は文の句読点として扱います。日本語の語は `~` が付いても日本語のままで、`~` は `～` になります（`sugoi~` は `すごい～`、`e~to` は `え～と`）。英語の語では打ったままです（`hello~`）。`~` で区切った部分がすべてローマ字として読めるなら、全体を1つの日本語の語として扱います（`one~chan` は `おね～ちゃん`）。ただし、どの部分も英語の語であれば英語のままです（`game~time`）。パス（`~/notes`）は打ったままです。`~` のあとに数字が続き、その数字のあとにローマ字がないトークンも打ったままです（`HEAD~1`、`10~20`）。
- 費用: どの区間も 6 に1文字あたり 2 を加えます（英単語リストの語は1文字あたり 1 なので、同点のときは長い英単語が勝ちます）。未知の英語は 16 に1文字あたり 3 を加えます。

言語の判定に Zenz は使いません。V3 の基準測定（Issue #4、2026-11-30）で、Mozc のローマ字表が変換前に英字を取り込むこと、Zenz が保護の規則によって混在入力の多くを補正しないことがわかったため、英語は変換の前に切り分ける必要があります。日本語の区間は引き続き Zenz が補正し、切り分けた英語は前の文脈として Zenz に渡ります。

## 3. `ModelessComposer` のキーと操作

入力中のトークンのキーは、英語として表示している間も変換エンジンへ小文字で送ります。これにより Mozc の日本語の読みと候補が残ります。コンポーザーがトークンを自分で編集したときは、打ったキーから変換エンジン側の入力中文字列を作り直します（取り消してから打ち直します）。

| キー／操作 | 英語のトークン | 日本語のトークン | 混在のトークン |
|---|---|---|---|
| 文字 | 追加 | 追加。変換中は Mozc が変換結果を確定し、新しいトークンが始まります | 追加。日本語の直前に打った知っている英単語（リスト・学習済み・ハイフン複合語・数字付き英単語）は、日本語の部分が2文字以上の仮名になり、かつトークン（ハイフンがあればそのあとの部分）がもう英単語リストの語になりえない時点で切り分けます（`githubnowo` → `github` ＋ `のを`）。ハイフンでつないだ英語のあとにもう1つハイフンがある間（`up-and-`）は切り分けません |
| `Space` | 語と半角スペースを確定 | 変換を始め、続けて押すと次の候補へ | 英語の区間はそのまま残し、最後より前の日本語の区間は変換エンジンの第1候補で変換します。最後の区間は、日本語なら変換、英語ならスペースつきで確定します |
| `Enter` | 打ったとおりに確定 | 変換エンジンの表示どおりに確定 | `Space` と同じですが、最後の区間は表示どおりに確定します |
| `Backspace` | 1文字削除 | ローマ字1単位（`sha`）を削除。変換中は入力中の状態に戻ります | 1文字削除。何も残っていなければ、最後に切り分けた英単語を編集できる状態に戻します |
| `英 / あ` | 日本語に切り替え | 英語に切り替え（変換中は打ったとおりの語に戻ります） | 「すべて打ったとおり」に切り替え、もう一度押すと日本語 |
| 候補バー | 打ったとおりの ASCII が先頭、続いて日本語の読みまたは Mozc の候補 | Mozc の候補の2番目に打ったとおりの ASCII を挿入 | 混在の読み（例 `githubの、`。下の説明を参照）、入力どおりの文字列（`githubno、`）、Mozc の入力中文字列 |
| `Escape` | 入力中の文字列を破棄 | 変換中は入力中の状態に戻り、それ以外は破棄 | 破棄 |
| カーソルキー | トークンを変換エンジンに任せます（そのトークンは学習しません） | 同じ | 同じ |

混在の読みを選ぶと、漢字に変換せず表示どおりに確定します。末尾の `n` は、プレビューでは次のキーまで `n` のままですが、候補では先に `ん` と表示します。すでに切り分けた英単語は候補に含まれません。プレビューには残っており、選んだ読みの前に確定します。

何も入力していないとき、`Space` は半角スペースを入力し、`Enter`、`Backspace`、`Tab`、カーソルキーは入力欄にそのまま任せます（`consumed == false`）。変換サーバーが使えないとき（`ResilientEngine` が代替動作中）は、入力中の文字列を打ったとおりに確定し、以後のキーもそのまま入力するので、キーが失われることはありません。

コンポーザーは確定した文字列を変換エンジンへ渡す前の文脈に追加します（`ComposerConfig::track_context`、200文字）。これにより Mozc と Zenz は、そのセッションで先に打った内容を参照できます。`set_context` を呼ぶと、入力欄の実際の文脈で置き換えます。

汎用モードでは、入力先のウィンドウに届いたキーもキーボードがコンポーザーに伝えます（`key_delivered`）。消えた文字を基準に次の語を判定しないためです。

- `Backspace` は文脈の末尾の1文字を取り除きます。
- `Enter` の後も、それまでの文字は次の行の文脈として残ります。直後の `Backspace` は先に改行を取り消します。
- 矢印キー、`Home`、`End`、`Tab` は文脈を消去します。カーソルの前にある文字が変わった可能性があるためです。

ウィンドウが受け付けなかった文字は、送出の通知で操作を選ぶまで文脈に残ります。`もう一度送る` を選ぶと、そのまま残ります。`この文字を捨てる` を選ぶと、キーボードがそれをコンポーザーに伝え（`text_discarded`）、届かなかった部分を文脈から取り除きます。すでに打ち始めていた語は、捨てた文字に続く語として判定、変換します。

文脈の文字がなくなったときは、変換エンジンのセッションも新しくします。入力中の文字がない状態から次の語を打ち始めたときに切り替わります。そのままにすると、Mozc が自分で確定した語の続きとして変換するためです。ウィンドウが受け付けなかった `Backspace`、`Enter`、矢印キーでは何も変わりません。

## 4. 端末内学習と「学習履歴を消去」

- **保存する内容**: トークン（前後の記号を除き、大文字と小文字は区別、64文字まで）と、利用者が選んだ言語、選んだ回数、変更の順番。それ以外の内容や時刻は保存しません。
- 有効なトークンの記録では、`count` を省略すると 1、`seq` を省略すると 0 を使います。指定する場合はどちらも符号なし64ビット整数で記述します。不正な値があれば読み込みを中止し、ファイルを変更しません。`count` が符号なし32ビット整数の最大値を超える場合は、その最大値を使います。
- 同じトークンの記録が複数ある場合は大文字と小文字を区別し、件数の上限を適用する前に `seq` が最大の記録の言語と回数を残します。最大値が同じなら、ファイル内で最後にある記録を使います。
- **書き込む時機**: 利用者が自分で言語を選んだトークン（`英 / あ`、またはもう一方の言語の候補を選択）を確定したときだけです。既定の言語を選び直すと記録を消します。打っただけでは書き込みません。
- **保存場所**: `StoragePaths::overrides_file`。Windows では `%LOCALAPPDATA%\trimasel\profile\overrides.json` です。一時ファイルに書いてから名前を変える方法で、途中の状態を残さずに書き込みます。記録の上限は既定で 2,000 件です。上限を超えるファイルを開くと、変更の新しい記録から順にメモリーに残し、次の保存までファイルを書き換えません。壊れたファイルは `InvalidData` として報告し、書き換えません。このとき `trimasel.exe` は、その回の起動で選んだ内容をメモリー上だけに保持します（`OverrideStore::in_memory_instead_of`）。
- UTF-8 のファイルは先頭のバイト順マーク（BOM）の有無にかかわらず読み込めます。保存時は BOM を付けません。
- **効果**: 記録したトークンは、直接入力の入力欄の種類を除くすべての手がかりより優先します。英語として覚えた語（英字だけのもの）は分割にも使うので、`trimasel` を英語と教えた後は、`trimaselde` を `trimasel` ＋ `で` に分けます。全体がローマ字として読めるトークンを分割しない点は変わりません。
- **学習履歴を消去**（`ModelessEngine::clear_learning_history`）: すべての記録とファイルを削除し、変換エンジンにも学習データの削除を求めます（隔離したプロファイルに対する Mozc の `CLEAR_USER_HISTORY` と `CLEAR_USER_PREDICTION`）。2026-12-09 以降は、起動時に読み込めなかったファイルも削除します。それまでは、このファイルがお使いの PC に残っていました。`overrides.json` と `overrides.json.tmp` は、一方を削除できなくても、もう一方の削除を試みます。言語選択の記録と Mozc の学習データについて、それぞれ消去の結果を報告します。変換サーバーが止まっている間は、Mozc 側は `Unavailable` を返します。`trimasel.exe` は、メニューの項目 `変換の学習を消す` から `ConversionEngine::clear_user_history()` を通してこの処理を呼びます。このメソッドは `ModelessEngine` が実装しており、最初の失敗を返します。`ModelessComposer::clear_learning_history` は、コンポーザーが持つストアとエンジンに対して同じ2つの処理を行います。2026-12-09 の時点で、これを呼ぶのは試験だけです。

保存時に `overrides.json.tmp` が残っていれば削除し、同名のファイルが存在しない場合だけ新規作成します。これにより、一時ファイルとリンクしている別のファイルへの上書きを防ぎます。

一時ファイルへの書き込み、ディスクへの同期、名前の変更に失敗した場合は、`overrides.json.tmp` の削除を試み、元のエラーを呼び出し元に返します。言語選択の記録はメモリーに残り、次に保存が成功したときに一緒に書き込まれます。

学習した語を既定の言語に戻しても保存できなかった場合は、もう一度その語で既定の言語を選んで確定すると保存を再試行します。

JSON の各オブジェクト内で、エスケープを展開した後のキーが重複してはいけません。同じキーが複数ある場合、TRIMASEL はファイルの破損を報告し、元のファイルをそのまま残します。

ファイルの形式（版 1）は英語版の例のとおりです。

## 5. プライベートモードと直接入力の入力欄

- **プライベートモード**（`field_hint: "password"` または `set_private(true)`）: 印字できるキーは打ったとおりに確定し、`Space` はスペースを入力し、それ以外のキーは入力欄に任せます。コンポーザーは変換エンジンのセッションを作らず、キー、操作、文脈のいずれも変換エンジンへ送りません。そのため、打ったキーはかな漢字変換にも Zenz の補正にも渡りません。候補を表示せず、上書き記録にも書き込みません。プライベート中に渡された入力欄の文脈は保持しません。
- **`ascii_only` と `url` の入力欄**: どちらも直接入力です。`ascii_only` では空白を含む印字可能な ASCII 文字だけを確定し、それ以外の文字は未処理として返します。URL 欄では `例.jp` のように ASCII 以外の文字も入力できます。
- **`ascii_preferred`**: 入力中の表示は保ったまま、どのトークンも英語を既定にします。
- プライベートモードまたは直接入力の入力欄に切り替えると、入力中の文字列は確定せずに破棄します。前の入力欄の文字列がパスワード欄に入ることはありません。

受け付ける入力欄の種類は、設計書の `chat`、`search`、`multiline`、`ascii_preferred`、`password`（4.5節）と、Issue #8 の `ascii_only`、`url` です。2026-12-09 以降、`FieldHint` は `trimasel-conversion` にある型付きの列挙型で、このクレートはそれを再エクスポートしています。知らない名前を `chat` として読んでいた `FieldHint::from_protocol` は削除しました。知らない名前は、この層に届く前にローカルプロトコルが拒否します（設計書 4.5節）。

## 6. 新しいクレート以外の変更

- `ConversionEngine::clear_user_history()`（新しいトレイトメソッド。既定の実装は `Unsupported` を返します）: `MozcIpcBackend`（`CLEAR_USER_HISTORY` と `CLEAR_USER_PREDICTION` を送信）、`ResilientEngine`（主エンジンへ転送。主エンジンが止まっている間は `Unavailable`）、`AsciiFallbackEngine`（保存するものがないので `Ok`）で実装しました。2026-12-09 以降は `SharedEngine` も実装しており、持っているエンジンへ呼び出しを転送し、変換サーバーの起動中は `Unavailable` を返します。既定の実装があるため、既存の実装は変更なしでコンパイルできます。Mozc はこれらのコマンドをセッションの外で扱うため、`EngineAction` ではなくトレイトメソッドにしました。
- Mozc が変換履歴の削除を明示的に拒否した場合も、予測履歴の削除を依頼します。予測履歴を削除できれば変換履歴の拒否を、削除できなければ予測履歴のエラーを返します。最初の依頼がタイムアウトした場合や応答を読み取れない場合は、そこで処理を終了します。
- `StoragePaths::overrides_file`（新しいフィールド）: `<root>/profile/overrides.json`。
- この層を `trimasel.exe` につなぐために 2026-12-09 に追加したもの: `ModelessEngine`（`src/engine.rs`）。`ConversionEngine` を包み、自身も `ConversionEngine` として振る舞うため、キーボードとローカルプロトコルのサーバーはエンジン境界越しにコンポーザーを使えます。`TransliterateHalfAscii` は `toggle_language` を呼び、`set_field_hint` は入力欄の種類を設定し、`clear_user_history` は切替学習ストアを消去してからエンジンの学習データを消去します。`ModelessControl` はプライベート入力のスイッチを操作するハンドルで、入力中の語の言語も返します。`OverrideStore` は、複数のエンジンが共有できるハンドルになりました。試験は `tests/engine.rs` です。
- `ModelessEngine::stop` は、そのインスタンスが持つすべてのセッションを入力欄の文脈とともに解放します。再起動後は新しいセッションを作成してください。古いハンドルで入力すると `UnknownSession` が返ります。
- `ConversionEngine::key_delivered(session, key)`（2026-12-24 に追加したトレイトメソッド。既定の実装は何もしません）: `ModelessEngine` が実装し、入力先のウィンドウにキーが届いた後でオーバーレイが呼びます（3節）。
- `ConversionEngine::text_discarded(session, text)`（同じ形で 2026-12-24 に追加）: 入力先のウィンドウが受け付けなかった文字を捨てたときに、オーバーレイが呼びます（3節）。

## 7. 評価スイート

実行方法は英語版のとおりです（`cargo test -p trimasel-modeless --test eval -- --nocapture`）。

スイートは8区分、394件です。日本語のチャット語句と英語に見える日本語（`same`・`make`・`node`・`site`）、英単語（ソーシャル VR や技術の用語を含む）が入っています。直前の英語の有無を変えた曖昧な短い語、構文（URL・パス・識別子）、大文字の語と数字も対象です。

V3 の基準測定にある混在トークン（`vrchatdeworldnihairu`・`githubnoprwomiru`・`okwakatta` など）も入れています。判定が難しい既知の例も、利用者が望む答えのまま残して誤りとして数えています。

2026-12-24 の結果（Linux x86_64、Rust 1.100.1。判定は決定的なので、PC によって数値は変わりません）:

| 指標 | 結果 | 回帰基準 |
|---|---|---|
| 全体の正解率 | 99.0%（390/394） | 93% 以上 |
| 日本語を日本語以外と判定した率（誤検出） | 0.0%（0/196） | 2% 以下 |
| 英語の再現率 | 98.8%（168/170） | 95% 以上 |
| 曖昧な短い語 | 94.7%（36/38） | 90% 以上 |
| 混在トークンの分割の完全一致 | 92.9%（26/28） | 85% 以上 |

残った誤り: 文の頭の `hi`（`ひ` と読む）、英語の後の `sushi`（`すし` と読む）、`youtubedemiru`（全体が自然なローマ字なので分割しない）、`fortnitede`（`fortnite` が英単語リストにないので英語のまま）。

数値の限界: 評価データは、判定処理を調整したのと同じ作業で書いたものです。そのため、この数値は回帰の検出に使うもので、一般的な正解率を示すものではありません。Issue #8 で触れている V3 の生のトレースはこの作業では参照できず、Issue #4 に記録された混在入力の例と、設計書 V3 の手順4の例だけを使いました。

### 別に用意した会話例の評価（2026-12-27）

同じコマンドで `tests/data/chat_eval.tsv` も採点します。TRIMASEL 用に会話を想定して作った72例をコミットしてから、`b3b9808` の判定処理で採点しました。採点に合わせた判定処理や辞書の変更はありません。

既存の評価例との重複と新しい例どうしの重複は英字の大小を区別せずに検出します。直前の語と学習結果を使わず、1語ずつ確定時の判定を調べます。日英混在の場合は言語と区切りの両方が合えば正解です。

Linux x86_64 と Rust 1.100.1 で72件中67件が正解でした（93.1%）。日本語は20/20、英語は19/20でした。日英混在は16/20で、記号やURLなどは12/12です。以降は各区分でこの正解数を下限とします。

`gotcha` と `gamesiyouyo` は全体が日本語になりました。`voicegaokashii`、`screenshottotta`、`offlineninaru` では英単語の途中から日本語になりました。

誤り5件のうち4件が英単語にローマ字を続けた例です。区分ごとに例数を決めた小規模な評価で、実際の会話での正解率は推定できません。今後の調整後に独立した評価をするには新しい例が必要です。

別の評価用ファイル `tests/data/switch_eval.tsv` で、直前の語から言語が切り替わる場合を調べます。自作の24例をコミットしてから `36c2f6e` の判定処理で採点しました。英字の大小を区別せずに比べても、既存の2組と同じ入力はありません。

学習結果を使わない確定時の判定で、日本語の次の英語と英語の次の日本語は各12例すべて正解でした。以降は両方の正解数を維持します。直前の言語を指定して1語ずつ調べたため、語の途中での切り替えや前の誤判定の影響は評価していません。

`tests/data/boundary_eval.tsv` では英単語16語のそれぞれに、助詞で始まるローマ字と動詞で始まるローマ字をつなぎました。入力と期待する区切りをコミットしてから `65bc694` で採点しました。英字の大小を無視しても入力全体が既存の3組と一致する例はありません。

正解は両組とも16件中11件で、この件数を下限にします。誤りのうち7件は `voice`、`screenshot`、`offline`、`battery` を含みます。`game` の2例と `chathiraita` は全体が日本語になりました。苦手な語を意図的に含めたため、会話中の発生頻度は推定できません。

### 7.1 同じ入力欄で続けて確定する試験（2026-12-30）

`cargo test -p trimasel-modeless --test composer chat_sequence_evaluation -- --nocapture` で実行します。

会話を想定した16文と期待する結果を `tests/data/sequence_eval.tsv` に書きました。`cc63603` で例を固定してから `1c2168c` の処理を採点しました。

英字の大小を区別せずに入力を比べました。64回の中にも上の4組との間にも重複はありません。

1文ごとに新しい入力欄とメモリー上の空の学習履歴を使います。ファイルの空白はEnterを押す位置を表します。

1文字ずつ打ち、Enterを押すまでに確定した全文を比べます。間違っても直さず、そのまま次の部分を打ちます。

Linux x86_64とRust 1.100.1で模擬変換器を使い、64回中62回が完全に一致しました。4回とも一致した文は16文中14文です。

かなは32回中32回、ASCIIは16回中16回、両方を含む入力は16回中14回が一致しました。毎回入力欄を新しくする別の試験でも、64回すべてで同じ結果になりました。

`pinkno` と `ticketno` は末尾が「の」に変わらず、英字のまま確定しました。この2例は入力どおりの結果か、期待する `pinkの` と `ticketの` を認めます。

この2例のどちらかが改善しても、別の入力で誤れば試験は失敗します。模擬変換器で特定の文を調べたため、普段の会話やMozcの漢字変換の正解率は推定できません。

### 7.2 笑いの w、続けて打つ母音、語末が w の英単語

[24例の入力と期待する結果](../crates/trimasel-mozc/tests/data/w_endings.tsv)は初回の試験前に固定しました。各例は空の入力欄で始め、言語の切り替えを記憶したデータは使いません。履歴の学習を切り、Zenzのモデルを使わずに試します。

| 入力 | 確かめること |
|---|---|
| 日本語8語に `w` を1～3個 | 入力中も読みの候補で確定した後も、打った数だけ `w` が残る |
| 同じ8語に `wa` | `a` を打つ前は `w`、打った後は「わ」と表示される |
| 語末が `w` の英単語8語 | Enterで確定したつづりが元の入力と一致する。入力中の表示に差があれば別に記録する |

Windowsで[試験用の変換プログラム](../crates/trimasel-mozc/tests/common/mod.rs)を用意してください。

Mozkeyのフォルダーは `TRIMASEL_TEST_MOZKEY_DIR` に、上流版Mozcのフォルダーは `TRIMASEL_TEST_UPSTREAM_MOZC_DIR` に指定します。

リポジトリの直下で次のコマンドを実行してください。

```text
cargo test --locked -p trimasel-mozc --test modeless -- --ignored --nocapture --test-threads=1
```

Windows 11でMozkeyと上流版Mozcを試しました。どちらも笑いの `w` は8例すべて、`wa` も8例すべてが期待どおりでした。英単語は8語のうち7語が元のつづりで確定しました。

`allow` は「allおw」と表示され、Enterで `allow` に戻りました。`seesaw` は「せえさw」と表示され、Enterで「背餌w」になりました。

「背餌w」は不正解として数えます。試験ではこの表示と確定結果の組み合わせに限って誤りを許容し、ほかの確定結果に誤りがあれば失敗とします。

別の試験では「英 / あ」で `seesaw` に直しました。切り替えを記憶したままもう一度入力し、2回とも `seesaw` で確定しました。この24例から日常の会話全体の正解率は推定できません。

## 8. 英単語リストの出典とライセンス

`data/english.txt` は TRIMASEL のために話題ごと（機能語、チャット、日常語、ソーシャル VR、ゲーム、技術、サービス名）に書いたもので、TRIMASEL の MIT ライセンスで配布します。サードパーティの単語リストを複製も改変もしていないため、個別の表記は不要で（`NOTICE.md` の7節に記載）、14日ルールの対象となる依存も増えません。試験（`builtin_lexicon_is_consistent`）で、すべての語が小文字の ASCII であること、重複がないこと、自然なローマ字として読める語にだけ `+`（実際には英語）または `?`（曖昧）の印があることを確かめます。

保守担当者の判断（Issue #8、2026-12-02）により、この自作のリストを維持し、必要に応じて話題ごとに語を足します。外部の単語リストは採用しません（設計書 5.2節）。

足す価値があるのは、同じつづりの日本語がないのに一部がかなになる語です（`unknown` が `うnknown`、`delete` が `でletえ`）。次の2種類は、日本語の入力を妨げるため入れません。

- よく使う日本語のつづりに含まれる語。`suit` を入れると `suita` や `suitou` を打つ途中で一瞬英語の表示になります。`alive` を入れると `sukinalive` が `すきな` と `live` ではなく `すきn` と `alive` に分かれます。
- リストにある語に `d` が付いた過去形。後に続く日本語の頭文字を取るため入れません。`-s` の複数形も単独で英語のまま残る語は省きます。すでにある複数形（`friends`、`settings`、`files`）は判定処理で `s` を日本語のサ行へ渡します。

## 9. 既知の限界

- 全体が自然なローマ字として読めるトークンは分割しないため、スペースなしで日本語の直前に打った英単語は、全体がローマ字として読める場合は日本語のままです（`youtubedemiru`、`gamede`）。英単語の後で `Space` を押すか、`英 / あ` を押します。
- 英単語リストにない英単語をスペースなしで日本語の直前に打った場合、日本語の部分が長くない限り分割しません（`fortnitede` は英語のまま）。
- 英単語リストにない英単語は、単独で打っても全体または一部がかなになることがあります（`episode` が `えぴそで`）。`英 / あ` を押せば直り、選択は記録されます。
- 日本語とその後の英単語の境目が2通りに読めるときは、たいてい長い英単語が勝ちます（`kokodesign` は `ここで` と `sign` ではなく `ここ` と `design`）。もう一方にしたいときは、英単語の前で `Space` か `Enter` を押します。
- 複数形の英単語の直後に母音や `hi`／`hu`／`ho` で始まる日本語を続けると、末尾の `s` が日本語へ渡ります（`friendsaru` は `friendさる`、`settingshozon` は `settingしょぞん`）。複数形のままにしたいときは、複数形の後で `Space` を押します。
- ハイフンが `ー` になることがあります。つないだ語のどれかが英単語リストにない場合（`e-mail`）、最初か最後が母音で終わる曖昧な語である場合（`no-problem`・`how-to`・`up-to-date`）、ローマ字として読める最後の語に日本語が直接続く場合（`check-indesu`）です。`英 / あ` を押せば直り、選択は記録されます。
- 英単語リストにない語に数字が付いた場合は、日本語の部分が長くない限り分割しません（`mp3wo` は英語のまま）。`1on1de`・`me2you`・`go2go` は英字がすべて自然なローマ字なので日本語になります。語の後で `Space` か `英 / あ` を押すと直り、選択は記録されます。
- ほかの英字は数字のあとに続くと、英単語（`2page`）やアドレスの一部（`00:16:3e`）でもローマ字として読むことがあります。割合のあとでこうなるのは、英単語リストにない語（`100%pure`）と曖昧の印が付いた語（`50%more`）だけです。`英 / あ` を押せば直り、選択は記録されます。
- スラッシュで区切った日付のあとのローマ字は打ったままです（`12/24ni`）。語とコロンのあとに時刻を続けた場合も同じです（`jikan:10:30kara`）。変換するには `英 / あ` を押します。
- 日本語の語と `~` のあとに数字だけを続けると、打ったままになります（`ashita~3`）。Git のリビジョンと見分けられないためです。ローマ字として読める名前は、`~` が付いても付かなくても日本語になります（`foo~`、`~neko`）。英字の範囲では母音だけが変わります（`a~z` は `あ～z`）。どれも `英 / あ` を押せば直り、選択は記録されます。
- 日本語の途中で数字を打っている間は、次の文字を打つまで打ったままの表示になります（`ashita9` の次に `あした9j`）。
- 文の頭の曖昧な語は日本語として読みます（`hi`、`no`）。`英 / あ` を1回押せばそのトークンは直り、選択は記録されます。
- 混在トークンの中で最後以外の日本語の区間は、`Space` または `Enter` を押したときに変換エンジンの第1候補で変換します。ひらがなのまま残すには、候補バーの混在の読みを選びます。
- 日本語のトークンでの `Backspace` は、仮名1文字ではなくローマ字1単位（`kya`）を削除します。
- 学習はトークン単位で、前後の語には依存しません。
- 汎用モードでは、TRIMASEL は入力先のウィンドウの内容を読めません。ウィンドウの切り替え、マウスでのカーソル移動、別のキーボードでの編集をしても、変換の文脈は変わりません。矢印キーを押すと文脈を消去できます。

## 10. 未検証の事項

- 7.2節の試験はWindows上のMozkeyと上流版Mozcで小文字を打つ例に限ります。`Backspace` や入力中の切り分けで語を取り消して打ち直すときの遅延は測りません。`CLEAR_USER_HISTORY` と `CLEAR_USER_PREDICTION` の処理や、日英が混ざる語の入力中にZenzから届く応答も対象外です。
- キーボードオーバーレイ（`trimasel.exe`）は 2026-12-09 からこの層を使っています（設計書 4.1節）。候補バーの並びと `英 / あ` キーの表示は、画面なしの試験とプレビュー画像で確かめただけで、ヘッドセットでは確かめていません。
