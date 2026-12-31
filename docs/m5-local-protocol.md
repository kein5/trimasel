# M5 local protocol: ASTAROT mode IPC (`v1`)

Status: first M5 work package (Issue #10), 2026-12-01. Authoritative language: English; the Japanese edition follows ([日本語](#日本語)).

This document is the wire reference for TRIMASEL's local protocol (design Section 4.5, D3). A thin receiver in ASTAROT, or in any other app, implements the client side against it.

## 1. What this package contains

| Path | Role |
|---|---|
| `crates/trimasel-platform` (`ipc.rs`) | New connection-oriented boundary next to M1's `IpcTransport`: `IpcListener` (server endpoint) and `IpcStream` (one connected byte stream that can be cloned and shut down from any thread). New `TransportError` variants: `AddressInUse`, `UntrustedServer`, `Closed`. |
| `crates/trimasel-platform` (`windows/local_pipe.rs`) | Windows adapter: `NamedPipeListener`, `NamedPipeStream`, `local_protocol_endpoint()`, `current_user_sid()`. |
| `crates/trimasel-platform` (`unix.rs`) | Unix adapter: `UnixSocketListener`, `UnixSocketStream`, `local_protocol_endpoint()`. |
| `crates/trimasel-protocol` | OS-independent protocol: `message` (`v1` messages and JSON encoding), `frame` (NDJSON framing), `field` (model of the client's field), `server` (`ProtocolServer`, the session state machine with no I/O), `runtime` (`ServerRuntime`, threads over an `IpcListener`), `client` (`ProtocolClient`), `local` (picks the platform endpoint), `testing` (`EchoEngine`, a composing test engine that records every call). |
| `crates/trimasel-protocol-tools` | `trimasel-protocol-host` (headless host that serves the protocol and takes keys from its console or a script, standing in for the M2 overlay) and `trimasel-protocol-client` (standalone test client). |

`message`, `frame`, `field`, `server`, and `runtime` contain no OS-specific code. Only `local` chooses between the Windows and Unix adapters.

## 2. Transport and framing

**Windows (D3).** The endpoint is the Named Pipe `\\.\pipe\trimasel-ipc-v1-<user-sid>`, where `<user-sid>` is the string SID of the user running TRIMASEL (for example `S-1-5-21-…-1001`).

- Every pipe instance has the security descriptor `O:<user-sid>D:P(A;;GA;;;<user-sid>)`: the current user owns it, and the protected DACL grants access to that user only. Remote clients are rejected (`PIPE_REJECT_REMOTE_CLIENTS`).
- TRIMASEL reserves the case-insensitive endpoint with a mutex in the Windows session. It creates the first pipe with `FILE_FLAG_FIRST_PIPE_INSTANCE`. It normally keeps a waiting instance between clients. If replacement fails, the next accept requires a new first instance to avoid joining another server.
- The pipe is in byte mode. Clients should open it with `SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION` and check that the pipe owner is their own user SID before sending text. `trimasel-protocol-client` does both.

**Linux and other Unix systems.** The endpoint is the socket file `$XDG_RUNTIME_DIR/trimasel/ipc-v1.sock`. The `trimasel` folder is created with mode `0700` and the socket with mode `0600`. A stale socket file left by a crashed process is replaced; a socket that still answers makes the second server fail with `AddressInUse`.

**Framing.** Each frame is one UTF-8 JSON object followed by `\n` (newline-delimited JSON). JSON escapes newlines inside strings, so a frame never contains a raw newline. The Rust functions `write_frame` and `send_frame` return `InvalidInput` before writing if the input contains a raw LF. The frame limit is 1 MiB (1,048,576 bytes), excluding the final `\n` or `\r\n`. A lone CR at the end of the stream counts toward the limit. The reader checks this limit before skipping empty lines and lines containing only ASCII whitespace. A malformed frame affects only itself: TRIMASEL answers with `error` and continues reading at the next newline.

`write_frame` and `send_frame` also return `InvalidInput` before writing an empty string or a line containing only ASCII whitespace. The reader would skip that line. Spaces and tabs around a JSON object are preserved.

The Rust client returns `InvalidInput` before sending a frame larger than 1 MiB through `send` or `send_frame`. It counts UTF-8 bytes, excluding one trailing `\r` that forms a CRLF with the appended newline. The raw `send_bytes` method bypasses this check.

## 3. Messages (`v1`)

Every frame has `"v": 1` and a `"type"`. Fields that a peer does not know are ignored, so a later revision can add optional fields without breaking `v1` peers. A frame with another `v` gets `error` (`unsupported_version`, `recoverable: false`), and TRIMASEL then closes the connection.

**Text positions** (`cursor_pos`, `selection_end`, `updated_cursor_pos`, `cursor`) and the character limits below count Unicode scalar values. JavaScript clients can use `[...text].length` because `text.length` counts UTF-16 code units.

### Client → TRIMASEL

| Type | Fields (`?` = optional) | Meaning |
|---|---|---|
| `hello` | `client_name` (1–128 chars), `client_version?` (0–256 chars), `capabilities?` (string array; `v1` defines none) | After a length error, correct the field and retry `hello` on the same connection. Only `hello`, `ping`, `pong`, and `error` are accepted before a successful handshake. |
| `open_keyboard` | `session_id` (1–128 chars, chosen by the client), `request_id?` (0–128 chars), `field_id` (1–256 chars), `initial_text?` (default `""`), `cursor_pos?` (default: end of text), `selection_end?`, `field_hint?` (`chat` default, `search`, `multiline`, `ascii_preferred`, `ascii_only`, `url`, `password`), `purpose?` (label, 0–256 chars), `max_length?`, `anchor_pose?` | Show the keyboard for one field. `selection_end` marks a selection between it and `cursor_pos`; the first commit replaces it. `anchor_pose` is `{"position":[x,y,z],"orientation":[x,y,z,w]}` in SteamVR's standing tracking space (meters, unit quaternion). An unknown `field_hint` is rejected. |
| `commit_ack` | `session_id`, `commit_id`, `accepted`, `updated_text?`, `updated_cursor_pos?` | Result of applying a `commit`. Send `updated_text` and `updated_cursor_pos` every time; TRIMASEL uses them as the new conversion context and as its model of the field. |
| `close_keyboard` | `session_id`, `reason` (`field_closed`, `app_hidden`, `user_action`; unknown values still close) | The field closed. |
| `ping` / `pong` | `ts_ms` | `pong` echoes the `ts_ms` of the `ping`. Clients must answer TRIMASEL's `ping`. |
| `error` | `code`, `message`, `session_id?`, `request_id?`, `recoverable` | Client-side problem report. TRIMASEL never answers an `error` with an `error`. |

**Anchor pose.** Send a unit quaternion for `anchor_pose.orientation`. The v1 server checks that all position and orientation components are finite and that `x² + y² + z² + w² > 1e-12`. It returns `invalid_field` if either check fails. It forwards accepted values to the host unchanged, so normalize the orientation before sending it.

### TRIMASEL → client

| Type | Fields | Meaning |
|---|---|---|
| `welcome` | `protocol_version` (1), `server_version`, `engine_status` (`ready`, `starting`, `degraded`), `capabilities` | Reply to `hello`. `capabilities` lists `composition_update`, `edit_mode`, `submit_field`, and, while Japanese conversion runs, `kana_kanji` and `zenz_rescoring`. `degraded` means typing works as direct ASCII input. |
| `keyboard_opened` | `session_id`, `request_id?` | The keyboard is bound to the field. |
| `composition_update` | `session_id`, `preedit`, `segments` (`[{"text", "style": "plain"\|"underline"\|"highlight"}]`), `active_segment` (index or `null`), `cursor` | Live preview of the uncommitted composition. Sent only when it changes; an empty `preedit` clears it. Clients that only apply commits may ignore it. Never sent for `password`, `ascii_only`, or `url` fields. |
| `commit` | `session_id`, `commit_id` (1, 2, … per session), `text`, `edit_mode` (`insert_at_cursor`, `replace_selection`, `replace_all`), `submit_field`, `cursor_pos?` | Apply `text` to the field, then send `commit_ack`. `replace_all` replaces the whole field and moves the cursor to `cursor_pos`. `submit_field: true` (with empty `text`) means the user pressed the final send key. |
| `keyboard_closed` | `session_id`, `reason` (`submitted`, `user_dismissed`, `cancelled`, `client_closed`, `superseded`), `has_draft` | The session ended. `has_draft` is `true` when TRIMASEL keeps uncommitted text for this field. |
| `ping` / `pong` | `ts_ms` | TRIMASEL pings a client that has been silent for 10 s. |
| `error` | `code`, `message`, `session_id?`, `request_id?`, `recoverable` | See the codes below. |

### Error codes

| Code | When | Connection |
|---|---|---|
| `unsupported_version` | `v` is not 1 | closed |
| `busy` | 8 connections are already open | closed |
| `invalid_field` | `open_keyboard` reuses a session ID on this connection, has an empty `session_id` or `field_id`, an ID or `purpose` over its limit, a cursor or selection beyond the text, or an invalid `anchor_pose` | kept |
| `engine_unavailable` | No conversion session could be created | kept |
| `invalid_message` | Not JSON, not an object, missing `v` or `type`, unknown `type`, missing or mistyped field, invalid UTF-8, empty `client_name`, oversized `client_name` or `client_version`, repeated `hello` after `welcome` | kept |
| `handshake_required` | Another message came before `hello` | kept |
| `unknown_session` | `close_keyboard` or `commit_ack` names no session of this connection | kept |
| `unknown_commit` | `commit_ack` names no commit waiting for acknowledgement | kept |
| `frame_too_large` | A frame exceeds 1 MiB | kept |

`error` echoes `session_id` and `request_id` when it can read them from the rejected frame, including on `handshake_required` for `open_keyboard` before `hello`. If the encoded error would exceed 1 MiB, the server shortens the message and omits any ID longer than 128 characters. Send `hello`, wait for `welcome`, then retry the request on the same connection.

### Example

```text
-> {"v":1,"type":"hello","client_name":"astarot","client_version":"1.4.0"}
<- {"v":1,"type":"welcome","protocol_version":1,"server_version":"0.1.0","engine_status":"ready","capabilities":["composition_update","edit_mode","submit_field","kana_kanji"]}
-> {"v":1,"type":"open_keyboard","session_id":"s1","field_id":"chatbox","initial_text":"今日は","field_hint":"chat"}
<- {"v":1,"type":"keyboard_opened","session_id":"s1"}
<- {"v":1,"type":"composition_update","session_id":"s1","preedit":"はれ","segments":[{"text":"はれ","style":"underline"}],"active_segment":null,"cursor":2}
<- {"v":1,"type":"commit","session_id":"s1","commit_id":1,"text":"晴れ","edit_mode":"insert_at_cursor","submit_field":false}
-> {"v":1,"type":"commit_ack","session_id":"s1","commit_id":1,"accepted":true,"updated_text":"今日は晴れ","updated_cursor_pos":5}
-> {"v":1,"type":"close_keyboard","session_id":"s1","reason":"field_closed"}
<- {"v":1,"type":"keyboard_closed","session_id":"s1","reason":"client_closed","has_draft":false}
```

## 4. Session rules

1. **One session at a time.** Choose a fresh `session_id` for each `open_keyboard` on a connection. Once a field opens, its ID stays reserved until disconnect, even after the field closes.

   Reuse returns a recoverable `invalid_field` and leaves the current session intact. A failed open does not reserve a new ID.

   A valid request from any connection ends the current session. Its client gets `keyboard_closed` (`superseded`) before the new client gets `keyboard_opened`.
2. **Disconnects.** When a client disconnects or stays silent for 30 s (no frame, including no `pong` to TRIMASEL's `ping`), TRIMASEL ends its session (`client_closed`) and keeps serving everyone else. Nothing is sent to the gone client. When TRIMASEL closes a connection itself, the client has 2 s to read the last frames before the stream is shut down; a client that stops reading cannot hold the connection open.
3. **Field context.** For every field except `password`, `ascii_only`, and `url` (fields without a conversion session), the text before the cursor (or selection) goes to `ConversionEngine::set_context` as `preceding_text`, and the text after it as `following_text`, each trimmed to 256 characters next to the cursor. TRIMASEL refreshes the context after each commit. TRIMASEL ignores field reports older than the latest `commit_id` that supplied `updated_text` or a refusal. When newer `insert_at_cursor` commits are still awaiting acknowledgement, TRIMASEL replays them on top of the snapshot; a snapshot does not overwrite a newer `replace_all` or `replace_selection` that is still awaiting acknowledgement. Older acknowledgements still settle delivery of their own commits.

   If the client accepts an edit without returning the field text and an older snapshot arrives later, TRIMASEL ignores that snapshot. It hides the preview context and suspends whole-field replacements by `Backspace` and `Delete` until it can apply a snapshot newer than the accepted edit.

4. **Password fields.** TRIMASEL creates no conversion session for a `password` field. `initial_text` and the typed keys never reach the conversion engine, nothing is learned, and no `composition_update` is sent. Printable ASCII keys are committed one by one; other characters are not committed. A password field never keeps a draft, and opening a field as `password` discards any draft it had before.
   **Manual private mode** (`ConversionEngine::is_private`) protects non-`password` fields in the same way while the switch is on: `preceding_text` and `set_context` are suppressed for the rest of a session that opened or committed in private mode, compositions are not restored or parked, and commits sent while the switch is on are never kept as undelivered text or drafts. Earlier non-private undelivered text for that field stays parked until the field opens non-privately.
   **`ascii_only` and `url` fields** (Issue #8) are typed directly in the same way: no conversion session, nothing sent to the engine, nothing learned, no `composition_update`. `ascii_only` commits printable ASCII only; `url` commits any printable character. These fields are not secret, so their preceding text is shown and refused commits are kept as drafts.
5. **Keys outside a composition.** `Enter` submits (`commit` with `submit_field: true`), or inserts `\n` in a `multiline` field. `Backspace` and `Delete` edit TRIMASEL's model of the field and send a `replace_all` commit with the new text and `cursor_pos`. When a commit was refused without `updated_text`, the model may be wrong, so these keys are not sent until an acknowledgement with a higher `commit_id` supplies `updated_text`. Arrow keys, `Home`, `End`, and `Tab` are not sent to the client in `v1`.
6. **Submit.** After `submit_field: true`, TRIMASEL ends the session with `keyboard_closed` (`submitted`). `ServerConfig::close_on_submit` turns this off.
7. **Drafts (D6).** While the server is running, TRIMASEL keeps drafts for sessions that end without `cancelled`.

   It stores, in memory and per client name and `field_id`, a non-empty composition (with its conversion session) and the texts of commits that the client refused or had not acknowledged.

   The retry notice and the next resend keep restored text first. While the field stays open, newly refused commits follow in typing order even if replies arrive out of order.

   Opening the same field again restores the composition, and the overlay can send the kept texts again. Drafts survive reconnection. A late `commit_ack` (`accepted: true`) removes the matching text only when it arrives on the connection that received the commit.

   The server keeps drafts for up to 16 fields by default and drops the least recently used draft first. With `max_drafts` set to zero, it discards drafts and reports `has_draft: false` on close.

   Drafts never leave memory. On shutdown the server discards all drafts, releases their conversion sessions and reports `has_draft: false` for the open field.
8. **Late messages.** `close_keyboard` and `commit_ack` for one of the last 16 sessions a connection had are accepted silently, so a client and TRIMASEL closing at the same moment cause no error.
9. **What the overlay needs from the server (added 2026-12-09; updated 2026-12-26; the wire format is unchanged).** `ProtocolServer::on_open` passes the field kind to the engine with `ConversionEngine::set_field_hint`.

   The server assigns a fresh identity to `SessionInfo::opening` each time a field opens. The overlay cancels held keys when the field changes. The runtime executes commands sent through `HostHandle::send_for_field` only if the identity still matches at processing time.

   `HostEvent::Committed` carries `preceding_text`, the field text before the cursor after the commit (empty for a `password` field), so the keyboard can show what was typed. When a `commit_ack` changes that preceding text (for example through `updated_text` or private mode), `HostEvent::ContextUpdated` sends the new `preceding_text` to the overlay as well.

   Retry and discard apply only to the field and the exact retry list at the time the notice appeared. If either changes before the action takes effect, TRIMASEL cancels the action. Check the updated notice and press again if any text remains.

   If the client refuses a commit without returning `updated_text`, the preview hides the text before the cursor. The composition and retry notice remain visible. A successful retry alone does not restore the preview context. TRIMASEL restores it when it can apply a newer field snapshot.

   The overlay sends `HostCommand::AnswerNotice` with the retry revision from `SessionInfo`, `CommitRefused` or `RestoredCommitAccepted`. The runtime checks the revision before acting and reports `RetryListCleared` when it clears the list. The host script commands `{resend}` and `{discard}` still act directly on the current list. Discard keeps the composition and the session.

   If the client refuses the same text again after a retry, the new notice may look identical. An action on the previous notice cannot resend or discard that text. The `transport` test queues opposite choices for the old and new notices. It checks the commits, the number of times the notice clears and the draft when the field reopens.

## 5. Differences from design Section 4.5

Issue #10 (2026-11-29) is newer than Section 4.5 (last changed 2026-11-28) and lists different fields for some messages. Where they conflict, this package follows Issue #10. Where the issue adds nothing, it keeps the Section 4.5 field.

Design Section 4.5 was updated to match this package on 2026-12-02. The table keeps the earlier values of Section 4.5 as a record of what changed.

| Item | Design Section 4.5 before 2026-12-02 | Implemented `v1` | Source of the choice |
|---|---|---|---|
| Session id | TRIMASEL assigns `session_id` in `keyboard_opened`; client sends `request_id` | Client chooses `session_id` in `open_keyboard`; `request_id` stays optional and is echoed | Issue #10 |
| Placement | `placement_hint` | `anchor_pose` (optional pose) | Issue #10 |
| `open_keyboard` label | none | `purpose` (optional label) | Issue #10 |
| `welcome` | `v`, `server_version`, `engine_status`, `capabilities` | adds `protocol_version` | Issue #10, plus Section 4.5 |
| `composition_update` | `preedit_text`, `highlighted_range` | `preedit`, `segments`, `active_segment`, plus `cursor` | Issue #10 (`cursor` added) |
| `commit` | no cursor field | optional `cursor_pos` for `replace_all` | added so deletions keep the cursor |
| Error codes | `unsupported_version`, `busy`, `invalid_field`, `engine_unavailable` | adds `invalid_message`, `handshake_required`, `unknown_session`, `unknown_commit`, `frame_too_large` | added for malformed-frame handling |
| Supersede | "from the same client" | from any client | Issue #10 |
| `field_hint` values | `chat`, `search`, `multiline`, `ascii_preferred`, `password` | adds `ascii_only` and `url`; other unknown values are rejected (`invalid_message`) | Issue #8. Until 2026-12-09 the M3 code (`trimasel-modeless`) read unknown values as `chat`; that reading was removed, and rejecting is the only rule (design Section 4.5) |
| Framing | length prefix or NDJSON | NDJSON | choice within Section 4.5 (scripts can use it, a bad frame does not break the stream) |
| Text positions | not specified | Unicode scalar values | matches `Preedit::cursor` in the conversion boundary |

## 6. Tools and tests

Run the headless host and the test client in two consoles (default endpoint for your user):

```text
cargo run -p trimasel-protocol-tools --bin trimasel-protocol-host
cargo run -p trimasel-protocol-tools --bin trimasel-protocol-client -- demo --text "今日は" --close-after 1
```

Type in the host console: characters are typed one by one, `{space}` converts, `{enter}` commits, and `{enter}` again submits. `--type "<keys>"` types a script each time a keyboard opens. The default `echo` engine does no kana-kanji conversion (it upper-cases on `{space}`). On Windows, `--engine mozkey --bundle <folder>` (or `upstream`) uses the M1 conversion bundle. To enable Zenz, use `--zenz` with `--engine mozkey` and a verified Zenz model. `trimasel-protocol-client ping` checks the connection, and `repl` sends JSON lines typed by hand. Both tools print `--help`.

```text
cargo test --workspace
```

| Acceptance item (Issue #10) | Test |
|---|---|
| All `v1` messages, malformed frames, `superseded`, abrupt disconnect | `crates/trimasel-protocol/tests/protocol.rs` (server, no I/O), `crates/trimasel-protocol/tests/transport.rs` (threads and a real endpoint) |
| Context flows to the engine; password blocks it | `text_before_the_cursor_reaches_the_engine`, `long_context_is_trimmed_to_the_configured_length`, `password_fields_never_reach_the_engine` in `protocol.rs` |
| Test client runs a full session | `crates/trimasel-protocol-tools/tests/demo.rs` (two processes: hello → open_keyboard → composition_update → commit/commit_ack → close_keyboard → keyboard_closed) |
| Named Pipe and DACL | `crates/trimasel-platform/src/windows/local_pipe.rs` tests (Windows only) |

### Native Windows pipe checks (2026-12-28)

The following command passed under a local account on Windows 11 build 26320.9877 with Rust 1.100.1 (x86_64 MSVC). The Windows GNU build had also passed the pipe and transport tests under Wine 11.23.

```text
cargo test --offline --locked -p trimasel-platform -p trimasel-protocol -p trimasel-protocol-tools
```

The pipe belonged to the current user. Its DACL contained exactly one entry allowing that user. A second listener could not claim the same name. After shutdown, a read returned no bytes and a write failed. A zero-byte write completed successfully and the next message arrived intact. The client also read data written just before the server closed.

The test `accept_recovers_when_windows_refuses_a_spare_pipe` limited a single test endpoint to one pipe instance. Once a client connected, Windows refused a spare instance with `ERROR_PIPE_BUSY`. The first connection still carried data. After both ends closed, the listener retained its name reservation and accepted a new client that sent data successfully. The public listener still uses `PIPE_UNLIMITED_INSTANCES`.

In a separate two-process test, the headless host received `前の文。` as context. After the client acknowledged the commit and closed the keyboard, the field contained `前の文。HELLO`. This test used the echo engine and the test client.

### Mozkey through the Windows host

In an interactive Windows session, run the host and client in separate terminals. Use the same private pipe name for both. Point the host at the folder containing the Mozc launcher and use a fresh profile for each run. Repeat with `--refuse` on the client.

```text
trimasel-protocol-host --endpoint <pipe> --engine mozkey --bundle <bundle> --profile <profile> --type "nihongo{space}{enter}" --once
trimasel-protocol-client demo --endpoint <pipe> --text "前の文。後ろ" --cursor 4 --close-after 1 --timeout 12
```

Check that `welcome.engine_status` is `ready`. When started directly over SSH, the host reported `degraded` and committed ASCII one character at a time. The cause is unknown.

With the tools from `4f90c24` and the test bundle from `fdd4370`, both interactive runs received `前の文。` as context. The preedit changed from `にほんご` to `日本語`. Each session produced one insert commit for `日本語` and a matching acknowledgement.

| Client response | Field after acknowledgement | Cursor | `has_draft` on close |
|---|---|---|---|
| Accept | 前の文。日本語後ろ | 7 | false |
| Refuse | 前の文。後ろ | 4 | true |

### Context and Zenz on Windows

Use the interactive setup above with the tools from `c50d133` and the same test bundle. Place the verified Zenz v3.2 small Q5_K_M model in the test bundle's `models` directory. Replace the host script with `--type "atsui{wait:8000}{enter}"`. The pause allows asynchronous updates before Enter. The script never presses Space.

Use the following client arguments in place of the sample text and cursor. Accept one commit per connection.

| Client arguments | Fresh host without `--zenz` | Fresh host with `--zenz` |
|---|---|---|
| `--text "淹れたてのお茶が" --cursor 8` | あつい | 暑い |
| `--text "今日は気温が高くて" --cursor 9` | あつい | 暑い |

For a second pass, start a fresh host with `--zenz` and omit `--once`. Use a new client for each connection. Try the tea example twice, then the weather example, then tea again. The commits were `暑い`, `熱い`, `暑い`, and `熱い`. On the second and fourth connections, the client received a preedit change from `暑い` to `熱い` before the commit. The scorer and llama-server processes were present after each connection.

Across all eight connections the host received the expected context and each client acknowledged exactly one insertion. The first tea conversion missed the expected `熱い` even though the host reported `ready`. This status alone cannot confirm a correction. The test did not establish the cause of the first result.

The test host prints two flags on each `composition` line. `async_pending=true` means the engine still has an asynchronous update pending. `zenz_applied=true` means the engine attributes the current preedit to Zenz correction. Inspect the lines before `commit`, since the composition clears on commit. These flags stay in the host console and do not change protocol v1.

In a repeat of the four connections on one host, the last preedit before each commit had `async_pending=false`. Only the second and fourth connections reported `zenz_applied=true`. Both changed from `暑い` to `熱い`. The first tea example and the weather example both committed `暑い` without a reported correction. The flags do not explain why the first tea example received no correction.

#### Waiting before the first connection

With the tools from `ff8bbf0`, repeat the Windows test above with `--zenz` and `--type "atsui{wait:8000}{enter}"`. Use a fresh host and profile for each row. Connect a separate client for each entry in the row, keeping the host running.

| Before the first connection | First commit | Second commit |
|---|---|---|
| Wait 15 seconds after `listening`, then check processes | Tea → 暑い | Tea → 熱い |
| Connect without an intentional delay | Weather → 暑い | Tea → 熱い |

After the wait and before the first connection, Windows listed `mozc_server.exe` but neither `mozc_zenz_scorer.exe` nor `llama-server.exe`. All three appeared after the first commit. Waiting before connecting did not prevent the initial miss in this run.

Both second connections reported `zenz_applied=true` before committing `熱い`. The weather-first run shows that the tea context did not need to repeat, although both inputs used the same reading. The process checks cannot tell when the model became ready or whether a request timed out.

#### Clearing a different reading before entering `atsui`

With the tools from `bbdd7e6`, use the tea context on both connections. Start a fresh host with `--zenz` and a new profile for each row. Both scripts clear the composition without closing the field. Use a test field with no pending text because `{clear}` also discards undelivered commits. Only the first script types `nihongo` before the wait.

| Host script (`--type`) | First commit | Second commit |
|---|---|---|
| `nihongo{wait:8000}{clear}atsui{wait:8000}{enter}` | 熱い | 熱い |
| `{wait:8000}{clear}atsui{wait:8000}{enter}` | 熱い | 熱い |

On both connections with `nihongo`, the client displayed `日本語` and then an empty preedit. It never received a commit for `日本語`. On all four connections, the preedit changed from `暑い` to `熱い` with `zenz_applied=true`. The client acknowledged one insertion per connection. These runs show that correction can occur without a previous commit or a second connection.

For comparison, run each of the following scripts once with a fresh profile, `--zenz` and `--once`. Both omit `{clear}`.

- `atsui{wait:8000}{enter}`
- `{wait:15000}atsui{wait:8000}{enter}`

Both committed `暑い` with `zenz_applied=false`. Waiting after opening the field did not prevent the miss in this sample. The comparison does not establish whether clearing the composition caused the correction.

To keep both waits and the host lifetime the same, use the tools from `878a1eb` with `--zenz --once`. Start a new host with a fresh profile for each of four runs. Use the tea context each time. The field has no pending text and the composition is empty before `atsui`.

| Runs | Host script (`--type`) | Commit on both runs |
|---|---|---|
| 1 and 4 | `{wait:8000}atsui{wait:8000}{enter}` | 暑い |
| 2 and 3 | `{wait:8000}{clear}atsui{wait:8000}{enter}` | 暑い |

Only runs 2 and 3 logged an empty composition before the first key. All four runs ended with `async_pending=false` and `zenz_applied=false` immediately before the commit. The same clear script produced `熱い` in the two-connection test above. Clearing an empty composition did not reliably prevent the first miss.

### ASTAROT receiver module (2026-12-30)

The test connected TRIMASEL `e0a1bf9` to the [keyboard receiver in ASTAROT](https://github.com/kein5/astarot/blob/0d86ef4cba3707ddfb4886a2d41c7c9832248db0/native/ui/src/message_box/keyboard.rs) at `0d86ef4cb`. The receiver, wire module and tests matched ASTAROT 0.12.0. A separate test program called the receiver with synthetic fields. It used the receiver's own `trimasel-platform` revision (`30fe6db`). The test program had no chat sender. No ASTAROT code is part of TRIMASEL.

#### Field edits and acknowledgements

With the headless host and the echo engine, all six cases passed in six runs on Linux and two on Windows 11 build 26320.9877. The checks covered the field value, cursor in Unicode scalar values, selection, acknowledgement and reason for closing the session. Each run started a new host for each row.

| Action | Expected result |
|---|---|
| Insert `ab` after the emoji in `前😀後` | `前😀ab後`, cursor 4 |
| Select from position 3 back to 1 in `前😀𠮷後` and type `x` | `前x後`, cursor 2 |
| Refuse an `a` after `試😀`, then request a retry | `試😀` on refusal, then `試😀a` exactly once |
| Type `b` after `試` and press Enter twice | The first press commits `b`. Only the second asks to submit `試b`. |
| Append `x` to a test password | The host sees no preceding text. The field gains one character. |
| Insert `c` after `欄`, then close from the client | `欄c`, cursor 2, no draft |

#### Context on the Windows named pipe

Use the Mozkey and Zenz setup above with a new profile per column. Keep the same host running across the four connections in each column. In a separate program, call the receiver's `Keyboard::open` with a chat field and the cursor at the end. Call `step` until closed. Accept each edit locally. Pass `--type "atsui{wait:8000}{enter}{wait:500}{dismiss}"` to the host.

| Connection | Starting field | Without Zenz | With Zenz |
|---|---|---|---|
| 1 | 淹れたてのお茶が | あつい | 暑い |
| 2 | 淹れたてのお茶が | あつい | 熱い |
| 3 | 今日は気温が高くて | あつい | 暑い |
| 4 | 淹れたてのお茶が | あつい | 熱い |

The receiver appended the text in the table once per connection. The last nonempty preedit had `async_pending=false` on all eight connections. Only connections 2 and 4 with Zenz reported `zenz_applied=true`. The first tea example kept `暑い` even after the eight-second wait. The test did not establish why.

#### Typing through SteamVR

Run TRIMASEL with the local model enabled on Windows 11 build 26320.9877. Connect the same test receiver to the keyboard in place of the headless host. With SteamVR build 27305959, a virtual headset and two virtual controllers, alternate hands on every press. For each field, type `atsui`, wait eight seconds and press Enter once. Use the close button before opening the next field.

1. Start with `😀𠮷。` and select from position 2 back to 0. Insert the saved phrase `淹れたてのお茶が` to replace the selection. After conversion, both runs ended with `淹れたてのお茶が熱い。` and cursor 10.
2. Start with `今日は気温が高くて。` at position 9. After conversion, try inserting `abc😀𠮷`. Refuse this edit once. The field stayed at `今日は気温が高くて暑い。` and cursor 11. Retry from the keyboard. Both runs ended with `今日は気温が高くて暑いabc😀𠮷。` and cursor 16.

Each run used 21 presses, starting on the left in one run and on the right in the other. Neither run requested chat submission or left a draft. The clipboard sequence number stayed unchanged. These results show what reached the test fields. They do not establish which conversions the model changed.

## 7. Pinned versions and licenses (14-day rule, checked on 2026-12-01)

Release dates come from crates.io; licenses come from the `license` field and the license files in each published package.

| Component | Version | Released | License | Use |
|---|---|---|---|---|
| `serde`, `serde_core`, `serde_derive` | 1.0.229 | 2026-07-18 | MIT OR Apache-2.0 | runtime / derive |
| `serde_json` | 1.0.154 | 2026-10-11 | MIT OR Apache-2.0 | runtime |
| `itoa` | 1.0.19 | 2026-11-09 | MIT OR Apache-2.0 | runtime (via `serde_json`) |
| `memchr` | 2.8.3 | 2026-07-08 | Unlicense OR MIT | runtime (via `serde_json`) |
| `zmij` | 1.0.23 | 2026-07-13 | MIT | runtime (via `serde_json`) |
| `syn` | 3.0.10 | 2026-11-09 | MIT OR Apache-2.0 | build (via `serde_derive`) |

`proc-macro2`, `quote`, and `unicode-ident` are shared with M1 at the versions recorded in [m1-conversion-core.md](m1-conversion-core.md). Every license above permits redistribution with TRIMASEL's MIT application; their texts go into `NOTICE.md` before binaries are distributed (M6).

## 8. Not verified yet

- **Entra ID.** Repeat the pipe checks in Section 6 under an Entra ID account whose SID starts with `S-1-12-1-`. The native run covered a local account only.
- **Resource exhaustion.** The per-pipe limit test does not cover system-wide memory or handle exhaustion.
- **The VR field in ASTAROT.** Section 6 covers the receiver in a test program. Opening the keyboard from a real ASTAROT VR field, using that field's context for Zenz and applying the commit to the visible field remain unverified. The test program cannot verify how ASTAROT updates its UI.

---

# 日本語

状態: M5（Issue #10）の最初の作業単位、2026-12-01。英語版を正本とします。

この文書は TRIMASEL のローカルプロトコル（設計書 4.5節、D3）の通信仕様です。ASTAROT などのアプリの薄い受信側は、この仕様に沿ってクライアント側を実装します。

## 1. この作業単位に含まれるもの

| パス | 役割 |
|---|---|
| `crates/trimasel-platform`（`ipc.rs`） | M1 の `IpcTransport` の隣に、接続型の境界を追加: `IpcListener`（サーバーの待ち受け口）と `IpcStream`（接続済みのバイト列。複製でき、どのスレッドからでも終了できる）。`TransportError` に `AddressInUse`、`UntrustedServer`、`Closed` を追加。 |
| `crates/trimasel-platform`（`windows/local_pipe.rs`） | Windows 実装: `NamedPipeListener`、`NamedPipeStream`、`local_protocol_endpoint()`、`current_user_sid()`。 |
| `crates/trimasel-platform`（`unix.rs`） | Unix 実装: `UnixSocketListener`、`UnixSocketStream`、`local_protocol_endpoint()`。 |
| `crates/trimasel-protocol` | OS に依存しないプロトコル本体: `message`（`v1` のメッセージと JSON 符号化）、`frame`（NDJSON のフレーミング）、`field`（クライアントの入力欄のモデル）、`server`（入出力を持たないセッション状態機械 `ProtocolServer`）、`runtime`（`IpcListener` の上でスレッドを動かす `ServerRuntime`）、`client`（`ProtocolClient`）、`local`（プラットフォームの待ち受け口を選ぶ）、`testing`（呼び出しをすべて記録する、組み立て中の文字列を持つ試験用エンジン `EchoEngine`）。 |
| `crates/trimasel-protocol-tools` | `trimasel-protocol-host`（M2 のオーバーレイの代わりに、コンソールかスクリプトからキーを受けてプロトコルを提供する画面なしのホスト）と `trimasel-protocol-client`（単体のテストクライアント）。 |

`message`、`frame`、`field`、`server`、`runtime` には OS 固有のコードがありません。Windows と Unix の実装を選ぶのは `local` だけです。

## 2. 通信路とフレーミング

**Windows（D3）。** 待ち受け口は名前付きパイプ `\\.\pipe\trimasel-ipc-v1-<user-sid>` です。`<user-sid>` は TRIMASEL を動かしている利用者の SID の文字列（例: `S-1-5-21-…-1001`）です。

- パイプの各インスタンスはセキュリティ記述子 `O:<user-sid>D:P(A;;GA;;;<user-sid>)` を持ちます。所有者は現在の利用者で、継承を受けない DACL はその利用者だけに接続を許します。リモートからの接続は拒否します（`PIPE_REJECT_REMOTE_CLIENTS`）。
- TRIMASEL は Windows セッション内のミューテックスで大文字小文字を区別せずに名前を確保し、最初のパイプを `FILE_FLAG_FIRST_PIPE_INSTANCE` 付きで作ります。通常は接続の合間も待機用のパイプを保ちます。補充できなかったときは、別のサーバーと共有しないよう次の受け付けで再び最初のインスタンスを要求します。
- パイプはバイトモードです。クライアントは `SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION` で開き、文字を送る前にパイプの所有者が自分の SID であることを確かめてください。`trimasel-protocol-client` は両方を行います。

**Linux などの Unix。** 待ち受け口はソケットファイル `$XDG_RUNTIME_DIR/trimasel/ipc-v1.sock` です。`trimasel` フォルダーはモード `0700`、ソケットはモード `0600` で作ります。異常終了したプロセスが残した古いソケットファイルは置き換えます。応答するソケットがすでにある場合、2つ目のサーバーは `AddressInUse` で失敗します。

**フレーミング。** 1フレームは UTF-8 の JSON オブジェクト1つと、その後ろの `\n` です（改行区切り JSON）。JSON は文字列内の改行をエスケープするため、フレームに生の改行は入りません。Rust の `write_frame` と `send_frame` は、入力に生の LF が含まれていると書き込み前に `InvalidInput` を返します。1フレームの上限は末尾の `\n` または `\r\n` を除いて 1 MiB（1,048,576 バイト）です。ストリームの末尾で CR の後に LF が続かなければ、CR もサイズに含めます。上限を確認してから、空行と ASCII の空白文字だけの行を読み飛ばします。不正なフレームはそのフレームだけに影響します。TRIMASEL は `error` を返し、次の改行から読み直します。

`write_frame` と `send_frame` は、空文字列や ASCII の空白文字だけの行を渡した場合も、書き込み前に `InvalidInput` を返します。受信側がこうした行を読み飛ばすためです。JSON オブジェクトの前後のスペースやタブはそのまま送ります。

Rust クライアントの `send` と `send_frame` は、1 MiB を超えるフレームを送信する前に `InvalidInput` を返します。長さは UTF-8 のバイト数で数え、追加する改行と組み合わせて CRLF になる末尾の `\r` 1つは除きます。バイト列を直接送る `send_bytes` ではこの確認を行いません。

## 3. メッセージ（`v1`）

どのフレームも `"v": 1` と `"type"` を持ちます。受け手が知らない項目は無視するため、後の改訂で任意の項目を足しても `v1` の相手は動き続けます。`v` が 1 以外のフレームには `error`（`unsupported_version`、`recoverable: false`）を返し、TRIMASEL は接続を閉じます。

**文字位置**（`cursor_pos`、`selection_end`、`updated_cursor_pos`、`cursor`）と以下の文字数制限は Unicode のスカラー値で数えます。JavaScript の `text.length` は UTF-16 のコード単位を数えるため、`[...text].length` を使います。

### クライアント → TRIMASEL

| 種別 | 項目（`?` は任意） | 意味 |
|---|---|---|
| `hello` | `client_name`（1〜128文字）、`client_version?`（0〜256文字）、`capabilities?`（文字列の配列。`v1` では定義なし） | 文字数のエラーは修正して同じ接続で `hello` を再送できる。接続の確立手続きが済むまで受け付けるのは `hello`、`ping`、`pong`、`error` だけ。 |
| `open_keyboard` | `session_id`（1〜128文字、クライアントが決める）、`request_id?`（0〜128文字）、`field_id`（1〜256文字）、`initial_text?`（既定は `""`）、`cursor_pos?`（既定は文末）、`selection_end?`、`field_hint?`（既定の `chat`、`search`、`multiline`、`ascii_preferred`、`ascii_only`、`url`、`password`）、`purpose?`（表示用の名前、0〜256文字）、`max_length?`、`anchor_pose?` | 1つの入力欄に対してキーボードを表示する。`selection_end` は `cursor_pos` との間の選択範囲を表し、最初の確定で置き換わる。`anchor_pose` は SteamVR の立位トラッキング空間での姿勢 `{"position":[x,y,z],"orientation":[x,y,z,w]}`（メートル、単位四元数）。知らない `field_hint` は拒否する。 |
| `commit_ack` | `session_id`、`commit_id`、`accepted`、`updated_text?`、`updated_cursor_pos?` | `commit` を反映した結果。`updated_text` と `updated_cursor_pos` は毎回送ること。TRIMASEL はこれを新しい変換文脈と入力欄のモデルに使う。 |
| `close_keyboard` | `session_id`、`reason`（`field_closed`、`app_hidden`、`user_action`。知らない値でも閉じる） | 入力欄が閉じた。 |
| `ping` / `pong` | `ts_ms` | `pong` は `ping` の `ts_ms` をそのまま返す。クライアントは TRIMASEL の `ping` に必ず応答する。 |
| `error` | `code`、`message`、`session_id?`、`request_id?`、`recoverable` | クライアント側の問題の報告。TRIMASEL は `error` に `error` で応答しない。 |

**アンカーの姿勢。** `anchor_pose.orientation` には単位四元数を指定します。v1 サーバーは位置と向きの全成分が有限で、かつ `x² + y² + z² + w² > 1e-12` を満たすことを確認します。どちらかの条件を満たさない場合は `invalid_field` を返します。受け付けた値はそのままホストに渡すため、送信前に四元数を正規化してください。

### TRIMASEL → クライアント

| 種別 | 項目 | 意味 |
|---|---|---|
| `welcome` | `protocol_version`（1）、`server_version`、`engine_status`（`ready`、`starting`、`degraded`）、`capabilities` | `hello` への応答。`capabilities` には `composition_update`、`edit_mode`、`submit_field` と、日本語変換が動いている間は `kana_kanji` と `zenz_rescoring` が入る。`degraded` は ASCII の直接入力で打てる状態を表す。 |
| `keyboard_opened` | `session_id`、`request_id?` | キーボードが入力欄に結び付いた。 |
| `composition_update` | `session_id`、`preedit`、`segments`（`[{"text", "style": "plain"\|"underline"\|"highlight"}]`）、`active_segment`（番号か `null`）、`cursor` | 未確定の文字列の表示用の情報。変化したときだけ送り、`preedit` が空なら表示を消す。確定だけを扱うクライアントは無視してよい。`password`、`ascii_only`、`url` の欄では送らない。 |
| `commit` | `session_id`、`commit_id`（セッションごとに 1, 2, …）、`text`、`edit_mode`（`insert_at_cursor`、`replace_selection`、`replace_all`）、`submit_field`、`cursor_pos?` | `text` を入力欄に反映し、`commit_ack` を返す。`replace_all` は入力欄全体を置き換えてカーソルを `cursor_pos` に移す。`submit_field: true`（`text` は空）は利用者が最後の送信キーを押したことを表す。 |
| `keyboard_closed` | `session_id`、`reason`（`submitted`、`user_dismissed`、`cancelled`、`client_closed`、`superseded`）、`has_draft` | セッションが終わった。`has_draft` が `true` のとき、TRIMASEL はこの入力欄の未確定の文字を保持している。 |
| `ping` / `pong` | `ts_ms` | TRIMASEL は10秒間何も送ってこないクライアントに `ping` を送る。 |
| `error` | `code`、`message`、`session_id?`、`request_id?`、`recoverable` | 下の表を参照。 |

### エラーコード

| コード | 条件 | 接続 |
|---|---|---|
| `unsupported_version` | `v` が 1 でない | 閉じる |
| `busy` | すでに8本の接続がある | 閉じる |
| `invalid_field` | `open_keyboard` の `session_id` か `field_id` が空。同じ接続でセッション ID を再利用。いずれかの ID または `purpose` が上限超過。カーソルや選択範囲が文字列の外。`anchor_pose` が不正 | 保つ |
| `engine_unavailable` | 変換セッションを作れなかった | 保つ |
| `invalid_message` | JSON でない、オブジェクトでない、`v` か `type` がない、知らない `type`、項目の欠落や型の誤り、UTF-8 として不正、空の `client_name`、`client_name` か `client_version` が上限超過、`welcome` 後の `hello` の再送 | 保つ |
| `handshake_required` | `hello` より前に他のメッセージが来た | 保つ |
| `unknown_session` | `close_keyboard` や `commit_ack` がこの接続のセッションを指していない | 保つ |
| `unknown_commit` | `commit_ack` が確認待ちの確定を指していない | 保つ |
| `frame_too_large` | フレームが 1 MiB を超えた | 保つ |

`error` は、拒否したフレームから読み取れた `session_id` と `request_id` を返します。`hello` より前に `open_keyboard` を送った場合の `handshake_required` も同様です。エラー応答がエンコード後に 1 MiB を超える場合は、説明を短くし、128文字を超える ID を省きます。同じ接続で `hello` を送り、`welcome` を受け取ってから要求を再送してください。

### 例

```text
-> {"v":1,"type":"hello","client_name":"astarot","client_version":"1.4.0"}
<- {"v":1,"type":"welcome","protocol_version":1,"server_version":"0.1.0","engine_status":"ready","capabilities":["composition_update","edit_mode","submit_field","kana_kanji"]}
-> {"v":1,"type":"open_keyboard","session_id":"s1","field_id":"chatbox","initial_text":"今日は","field_hint":"chat"}
<- {"v":1,"type":"keyboard_opened","session_id":"s1"}
<- {"v":1,"type":"composition_update","session_id":"s1","preedit":"はれ","segments":[{"text":"はれ","style":"underline"}],"active_segment":null,"cursor":2}
<- {"v":1,"type":"commit","session_id":"s1","commit_id":1,"text":"晴れ","edit_mode":"insert_at_cursor","submit_field":false}
-> {"v":1,"type":"commit_ack","session_id":"s1","commit_id":1,"accepted":true,"updated_text":"今日は晴れ","updated_cursor_pos":5}
-> {"v":1,"type":"close_keyboard","session_id":"s1","reason":"field_closed"}
<- {"v":1,"type":"keyboard_closed","session_id":"s1","reason":"client_closed","has_draft":false}
```

## 4. セッションの規則

1. **同時に1セッション。** 同じ接続では `open_keyboard` ごとに新しい `session_id` を指定します。入力欄を閉じても切断するまでその ID は使えません。

   再利用すると TRIMASEL は現在のセッションを保ったまま、再試行できる `invalid_field` を返します。新しい ID で開けなかった場合は同じ ID で再試行できます。

   どの接続からでも有効な要求を受けると今のセッションは終わります。前のクライアントに `keyboard_closed`（`superseded`）を送ってから、新しいクライアントに `keyboard_opened` を送ります。
2. **切断。** クライアントが切断したとき、または30秒間何も送ってこないとき（TRIMASEL の `ping` への `pong` がない場合を含む）、TRIMASEL はそのセッションを終えて（`client_closed`）、ほかの接続への提供を続けます。切断したクライアントには何も送りません。TRIMASEL の側から接続を閉じるときは、クライアントが最後のフレームを読むために2秒待ってから通信路を閉じます。読むのをやめたクライアントが接続を開いたままにすることはできません。
3. **入力欄の文脈。** `password`、`ascii_only`、`url` 以外の入力欄（変換セッションを作る入力欄）では、カーソル（または選択範囲）より前の文字を `preceding_text`、後ろの文字を `following_text` として `ConversionEngine::set_context` に渡します。どちらもカーソルに近い側の256文字までに切り詰めます。確定のたびに文脈を更新します。`updated_text` を含む応答と拒否のうち、最大の `commit_id` より古い本文は採用しません。より新しい `insert_at_cursor` が応答待ちの間は、その挿入を応答の文字列に重ねて反映します。より新しい `replace_all` か `replace_selection` が応答待ちの間は、応答に含まれる文字列で入力欄を上書きしません。古い応答も、その確定内容の配信結果には反映します。

   アプリが本文を返さずに編集を承認したあとで、その編集より古い本文が届いても採用しません。プレビューの文脈を隠し、`Backspace` と `Delete` による全置換を止めます。承認済みの編集より新しい本文を反映できた時点で表示と全置換を再開します。

4. **パスワード欄。** `password` の入力欄には変換セッションを作りません。`initial_text` も打ったキーも変換エンジンには届かず、何も学習せず、`composition_update` も送りません。印字可能な ASCII のキーを1文字ずつ確定し、それ以外の文字は確定しません。パスワード欄は下書きを持たず、`password` として開いた入力欄に以前の下書きがあれば捨てます。
   **手動のプライベート入力**（`ConversionEngine::is_private`）がオンの間は、`password` 以外の入力欄でも同様に保護します。オンの間に開いたセッションやオンの間に確定したセッションでは、その後オフに戻しても `preceding_text` の表示と `set_context` への送信を止めます。未確定文字列の復元や保存は行わず、オンの間に送った確定は未送信や下書きに残しません。その入力欄に以前あった非プライベートの未送信文字列は、プライベートがオフの状態で開き直すまで保持します。
   **`ascii_only` と `url` の入力欄**（Issue #8）も同じようにキーをそのまま確定します。変換セッションを作らず、エンジンには何も送らず、何も学習せず、`composition_update` も送りません。`ascii_only` は印字可能な ASCII だけを、`url` は印字可能な文字すべてを確定します。秘密の欄ではないため、カーソルより前の文字を表示し、拒否された確定は下書きとして残します。
5. **未確定の文字がないときのキー。** `Enter` は送信（`submit_field: true` の `commit`）になり、`multiline` の入力欄では `\n` を挿入します。`Backspace` と `Delete` は TRIMASEL の入力欄モデルを編集し、新しい文字列と `cursor_pos` を `replace_all` の確定で送ります。`updated_text` なしで確定が拒否された後はモデルがずれている可能性があるため、より大きな `commit_id` の応答で `updated_text` が届くまでこれらのキーは送りません。矢印キー、`Home`、`End`、`Tab` は `v1` ではクライアントへ送りません。
6. **送信。** `submit_field: true` を送った後、TRIMASEL は `keyboard_closed`（`submitted`）でセッションを終えます。`ServerConfig::close_on_submit` で無効にできます。
7. **下書き（D6）。** セッションが `cancelled` 以外の理由で終わると、TRIMASEL はクライアント名と `field_id` ごとに下書きをメモリーに残します。

   未確定の文字があれば変換セッションごと残します。クライアントが拒否した確定や応答がなかった確定の文字も残します。

   再送の通知と実際の再送では、下書きから戻った文字が先頭に来ます。入力欄を開いたまま複数の確定が拒否された場合は、応答が前後しても入力順にその後ろに並びます。

   同じ入力欄をもう一度開くと未確定の文字が戻り、オーバーレイは保持した文字を送り直せます。再接続しても下書きは戻ります。遅れて届く `commit_ack`（`accepted: true`）で下書きの文字を消せるのは、確定を受け取った接続だけです。

   既定では最大16個の入力欄の下書きを保持し、最も長く使われていないものから捨てます。`max_drafts` が0の場合は下書きを破棄し、閉じるときに `has_draft: false` を通知します。

   下書きはメモリーの外に出ません。サーバーは終了時にすべての下書きを破棄し、変換セッションを解放します。開いている入力欄には `has_draft: false` を通知します。
8. **遅れて届くメッセージ。** 接続ごとに直近16個のセッションについては、終了後に届いた `close_keyboard` と `commit_ack` を黙って受け付けます。クライアントと TRIMASEL が同時に閉じてもエラーになりません。
9. **オーバーレイがサーバーから受け取るもの（2026-12-09 追加・2026-12-26 更新。通信の形式は変わりません）。** `ProtocolServer::on_open` は入力欄の種類を `ConversionEngine::set_field_hint` でエンジンに渡します。

   `SessionInfo::opening` は入力欄を開くたびに変わる識別子です。オーバーレイは欄が変わると押したままのキー操作を取り消します。`HostHandle::send_for_field` で送った操作は処理時に識別子が一致する場合だけ実行します。

   `HostEvent::Committed` は確定後のカーソルより前の `preceding_text`（`password` 欄では空）を持ちます。`commit_ack` でその文字列が変わったとき（`updated_text` の反映やプライベート入力など）は、`HostEvent::ContextUpdated` でも新しい `preceding_text` を送ります。

   再送と破棄は通知を表示したときの入力欄と一覧にだけ適用します。操作が反映される前に欄が切り替わるか一覧が変わると、TRIMASEL は操作を取り消します。再送待ちの文字が残っていれば最新の通知を確認して押し直してください。

   アプリが確定を拒否して `updated_text` を返さなかった場合は、プレビューでカーソルより前の文字を隠します。未確定の文字と再送の通知は隠しません。再送の成否にかかわらず、新しい応答の本文を入力欄に反映できた時点で表示を戻します。

   オーバーレイは `SessionInfo`、`CommitRefused` または `RestoredCommitAccepted` から得た一覧の識別子を `HostCommand::AnswerNotice` に添えます。サーバーは操作の直前に識別子を照合し、一覧を空にしたら `RetryListCleared` を通知します。

   再送した文をアプリがもう一度拒否すると、新しい通知が前と同じに見えることがあります。前の通知への操作でその文を再送したり、破棄したりすることはできません。

   `transport` 試験では新旧の通知に逆の操作を指定します。確定した文と通知を消す回数に加え、同じ欄を開き直したときの下書きも確認します。

   ホストのスクリプトの `{resend}` と `{discard}` は引き続き現在の一覧を直接操作します。破棄しても変換中の文字とセッションは残ります。

## 5. 設計書 4.5節との違い

Issue #10（2026-11-29）は 4.5節（最終変更 2026-11-28）より新しく、一部のメッセージで異なる項目を挙げています。食い違う箇所は Issue #10 に従い、Issue に記載がない箇所は 4.5節の項目を残しました。

設計書 4.5節は 2026-12-02 にこの作業単位に合わせて更新しました。下の表には、変更の記録として以前の 4.5節の値を残しています。

| 項目 | 2026-12-02 より前の設計書 4.5節 | 実装した `v1` | 根拠 |
|---|---|---|---|
| セッション id | TRIMASEL が `keyboard_opened` で `session_id` を割り当て、クライアントは `request_id` を送る | クライアントが `open_keyboard` で `session_id` を決める。`request_id` は任意で、そのまま返す | Issue #10 |
| 配置 | `placement_hint` | `anchor_pose`（任意の姿勢） | Issue #10 |
| `open_keyboard` の表示名 | なし | `purpose`（任意） | Issue #10 |
| `welcome` | `v`、`server_version`、`engine_status`、`capabilities` | `protocol_version` を追加 | Issue #10 と 4.5節 |
| `composition_update` | `preedit_text`、`highlighted_range` | `preedit`、`segments`、`active_segment` と `cursor` | Issue #10（`cursor` は追加） |
| `commit` | カーソルの項目なし | `replace_all` 用に任意の `cursor_pos` | 削除後もカーソル位置を保つために追加 |
| エラーコード | `unsupported_version`、`busy`、`invalid_field`、`engine_unavailable` | `invalid_message`、`handshake_required`、`unknown_session`、`unknown_commit`、`frame_too_large` を追加 | 不正フレームの扱いのために追加 |
| 引き継ぎ | 「同じクライアントから」 | どのクライアントからでも | Issue #10 |
| `field_hint` の値 | `chat`、`search`、`multiline`、`ascii_preferred`、`password` | `ascii_only` と `url` を追加。それ以外の知らない値は拒否（`invalid_message`） | Issue #8。2026-12-09 までは M3 のコード（`trimasel-modeless`）が知らない値を `chat` として読んでいました。この読み方を削除し、規則は拒否だけになりました（設計書 4.5節） |
| フレーミング | 長さ接頭辞か NDJSON | NDJSON | 4.5節の選択肢から選択（スクリプトから扱いやすく、不正なフレームで通信路が壊れない） |
| 文字位置 | 定めなし | Unicode のスカラー値 | 変換境界の `Preedit::cursor` と同じ単位 |

## 6. ツールと試験

画面なしのホストとテストクライアントを2つのコンソールで動かします（待ち受け口はお使いの利用者の既定のもの）。

```text
cargo run -p trimasel-protocol-tools --bin trimasel-protocol-host
cargo run -p trimasel-protocol-tools --bin trimasel-protocol-client -- demo --text "今日は" --close-after 1
```

ホストのコンソールに入力すると1文字ずつ打たれます。`{space}` で変換、`{enter}` で確定、もう一度 `{enter}` で送信です。`--type "<キー>"` を付けると、キーボードが開くたびにそのキー列を打ちます。既定の `echo` エンジンはかな漢字変換をしません（`{space}` で大文字にするだけです）。Windows では `--engine mozkey --bundle <フォルダー>`（または `upstream`）で M1 の変換バンドルを使います。Zenz を有効にするには、検証済みの Zenz モデルを用意し、`--engine mozkey` と `--zenz` を指定します。`trimasel-protocol-client ping` は接続を確かめ、`repl` は手で打った JSON の行を送ります。どちらのツールも `--help` で使い方を表示します。

```text
cargo test --workspace
```

| 受け入れ条件（Issue #10） | 試験 |
|---|---|
| `v1` の全メッセージ、不正フレーム、`superseded`、突然の切断 | `crates/trimasel-protocol/tests/protocol.rs`（入出力なしのサーバー）、`crates/trimasel-protocol/tests/transport.rs`（スレッドと実際の待ち受け口） |
| 文脈がエンジンに届き、パスワード欄では届かない | `protocol.rs` の `text_before_the_cursor_reaches_the_engine`、`long_context_is_trimmed_to_the_configured_length`、`password_fields_never_reach_the_engine` |
| テストクライアントで一連のセッション | `crates/trimasel-protocol-tools/tests/demo.rs`（2プロセス: hello → open_keyboard → composition_update → commit/commit_ack → close_keyboard → keyboard_closed） |
| 名前付きパイプと DACL | `crates/trimasel-platform/src/windows/local_pipe.rs` の試験（Windows のみ） |

### Windows実機での名前付きパイプの確認（2026-12-28）

Windows 11 ビルド26320.9877のローカルアカウントで、Rust 1.100.1（x86_64 MSVC）を使って次の試験を実行し、すべて合格しました。Windows GNU版もWine 11.23でパイプと通信の試験を通過しています。

```text
cargo test --offline --locked -p trimasel-platform -p trimasel-protocol -p trimasel-protocol-tools
```

パイプの所有者は実行中の利用者で、DACLにはその利用者を許可する項目が1つだけありました。同じ名前で2つ目の待ち受け口を作る操作は拒否されました。通信を停止すると読み取りは0バイトを返し、書き込みは失敗しました。0バイトの書き込みは正常に完了し、次のメッセージも欠けずに届きました。サーバーが閉じる直前に書いたデータもクライアントから読めました。

`accept_recovers_when_windows_refuses_a_spare_pipe`では、試験用の接続先に限ってパイプの上限を1本にしました。クライアントが接続すると、Windowsは待機用パイプの追加を拒否し、`ERROR_PIPE_BUSY`を返しました。最初の接続では引き続きデータが届きました。両端を閉じた後も名前の予約は保たれ、同じ待ち受け口が次のクライアントを受け付けてデータを受信できました。公開APIでは引き続き`PIPE_UNLIMITED_INSTANCES`を使います。

別の2プロセス試験では、画面のないホストが「前の文。」を文脈として受け取りました。クライアントが確定に応答してキーボードを閉じた後、欄の本文は「前の文。HELLO」でした。変換にはechoエンジンを使い、接続にはテストクライアントを使いました。

### Windowsのホスト経由でのMozkeyの確認

Windowsの対話セッションで端末を2つ開き、ホストとクライアントに同じ試験専用のパイプ名を指定します。ホストにはMozcのランチャーがあるフォルダーと、試験ごとに用意した新しいプロファイルを指定してください。2回目はクライアントに`--refuse`を追加します。

```text
trimasel-protocol-host --endpoint <pipe> --engine mozkey --bundle <bundle> --profile <profile> --type "nihongo{space}{enter}" --once
trimasel-protocol-client demo --endpoint <pipe> --text "前の文。後ろ" --cursor 4 --close-after 1 --timeout 12
```

`welcome.engine_status`が`ready`であることを確認してください。SSHから直接起動したときは`degraded`となり、英字が1文字ずつ確定しました。原因は未特定です。

`4f90c24`のツールと`fdd4370`の試験用バンドルを使いました。対話セッションでは2回ともホストに文脈として「前の文。」が届き、変換中の表示が「にほんご」から「日本語」に変わりました。どちらも「日本語」の挿入要求は1回で、応答の確定IDも一致しました。

| クライアントの応答 | 応答後の本文 | カーソル位置 | 終了時の`has_draft` |
|---|---|---|---|
| 受け入れ | 前の文。日本語後ろ | 7 | false |
| 拒否 | 前の文。後ろ | 4 | true |

### Windowsでの文脈とZenzの確認

上記と同じ試験用バンドルと`c50d133`のツールを使い、Windowsの対話セッションで試します。照合済みのZenz v3.2 small Q5_K_Mモデルを試験用バンドルの`models`フォルダーに置きます。ホストの入力指定は`--type "atsui{wait:8000}{enter}"`に変更してください。スペースは押さず、非同期の更新を待ってからEnterを押します。

クライアントの本文とカーソル位置を次の表のとおりに変更し、接続ごとに1回だけ確定を受け入れます。

| クライアントの引数 | 起動直後（`--zenz`なし） | 起動直後（`--zenz`あり） |
|---|---|---|
| `--text "淹れたてのお茶が" --cursor 8` | あつい | 暑い |
| `--text "今日は気温が高くて" --cursor 9` | あつい | 暑い |

次に、新しいホストに`--zenz`を指定し、`--once`を外して起動します。お茶、お茶、気温、お茶の順にクライアントを毎回つなぎ直すと、「暑い」「熱い」「暑い」「熱い」の順で確定しました。2回目と4回目は確定前にクライアントの変換中の表示が「暑い」から「熱い」に変わりました。各接続の終了後にスコアラーとllama-serverのプロセスを確認しました。

全8接続で指定した文脈がホストに届き、各クライアントが1回ずつ挿入に応答しました。初回のお茶はホストが`ready`を返しても「熱い」になりませんでした。この状態だけでは補正の有無を判定できません。初回の結果が異なる原因は未特定です。

試験用ホストの`composition`行には2つの値を表示します。`async_pending=true`は変換エンジンが非同期の更新を待っている状態です。`zenz_applied=true`は、現在の変換中の文字列にZenzの補正を適用したとエンジンが報告したことを示します。確定すると変換中の文字列が消えるため、`commit`より前の行を確認してください。この2つの値はホストの端末にだけ表示し、プロトコルv1では送信しません。

同じホストへの4回の接続を再試験すると、どの接続でも確定直前の表示は`async_pending=false`でした。`zenz_applied=true`になったのは2回目と4回目だけで、いずれも「暑い」から「熱い」に変わりました。初回のお茶と気温の例では補正の報告がなく、「暑い」が確定しました。初回のお茶に補正が適用されなかった原因は、この2つの値だけでは分かりません。

#### 初回の接続前に待った場合

`ff8bbf0`のツールで、上記のWindows試験と同じく`--zenz`と`--type "atsui{wait:8000}{enter}"`を指定します。表の行ごとに新しいプロファイルでホストを起動します。同じ行の2回の接続ではホストを起動したまま、クライアントだけを起動し直します。

| 初回の接続前の操作 | 1回目の確定 | 2回目の確定 |
|---|---|---|
| `listening`の表示から15秒待ってプロセスを確認 | お茶 → 暑い | お茶 → 熱い |
| 待ち時間を設けずに接続 | 気温 → 暑い | お茶 → 熱い |

15秒待って初回の接続前にWindowsのプロセス一覧を調べると、`mozc_server.exe`だけが見つかりました。`mozc_zenz_scorer.exe`と`llama-server.exe`も含めた3つを確認できたのは初回の確定後です。この試験では接続前に待っても初回のお茶は「暑い」になりました。

どちらの試験でも2回目は`zenz_applied=true`となり、「熱い」が確定しました。気温の文を先に試した場合も、お茶の文を繰り返さずに補正が働きました。読みはどちらも「あつい」です。プロセスの一覧だけではモデルの準備が完了した時点や、要求が時間切れになったかどうかは分かりません。

| ホストの入力指定（`--type`） | 1回目の確定 | 2回目の確定 |
|---|---|---|
| `nihongo{wait:8000}{clear}atsui{wait:8000}{enter}` | 熱い | 熱い |
| `{wait:8000}{clear}atsui{wait:8000}{enter}` | 熱い | 熱い |

`nihongo`を打った2回とも、クライアントの変換中の表示は「日本語」から空になり、「日本語」の確定要求は届きませんでした。全4回で「暑い」から「熱い」に変わり、`zenz_applied=true`になりました。挿入への応答は接続ごとに1回でした。先に別の文字列を確定したり、接続し直したりしなくても補正が働く例です。

比較のため、消去操作を省いた次の2通りをそれぞれ新しいプロファイルで1回ずつ試します。ホストには`--zenz`と`--once`を指定します。

- `atsui{wait:8000}{enter}`
- `{wait:15000}atsui{wait:8000}{enter}`

どちらも`zenz_applied=false`のまま「暑い」が確定しました。この試験では欄を開いてから待っても初回の誤変換は防げませんでした。消去操作が補正の原因だったかは、この比較だけでは分かりません。

待ち時間とホストの終了条件を揃えるため、`878a1eb`のツールで`--zenz --once`を指定します。4回とも新しいプロファイルでホストを起動し、お茶の文を使います。再送待ちの文はなく、`atsui`を打つ前の変換欄は空です。

| 試行順 | ホストの入力指定（`--type`） | 2回とも確定した文字列 |
|---|---|---|
| 1回目と4回目 | `{wait:8000}atsui{wait:8000}{enter}` | 暑い |
| 2回目と3回目 | `{wait:8000}{clear}atsui{wait:8000}{enter}` | 暑い |

最初のキー入力前にホストが空の変換状態を記録したのは2回目と3回目だけでした。全4回とも確定直前は`async_pending=false`、`zenz_applied=false`でした。上記の2回接続する試験では同じ消去操作を含むキー列で「熱い」が確定しました。空の変換欄を消去しても初回の誤変換を確実には防げません。

### ASTAROTの受信モジュールとの接続試験（2026-12-30）

TRIMASELの`e0a1bf9`にASTAROTの`0d86ef4cb`のキーボード受信モジュールを接続しました。受信処理と通信処理、付属テストはASTAROT 0.12.0のものと一致します。

試験用のプログラムに入力欄を用意し、受信モジュールを呼び出しました。受信側の指定どおり`trimasel-platform`は`30fe6db`を使いました。

試験用プログラムにチャットの送信機能はありません。TRIMASELにもASTAROTのコードは入れていません。

#### 入力欄の編集と応答

画面を使わない試験用ホストを起動し、変換しない`echo`で6通りを試しました。Linuxで6回、Windows 11のビルド26320.9877で2回試し、すべて下の結果と一致しました。

表の各行でホストを起動し直しました。本文とカーソル位置、選択範囲のほかに確定への応答と終了理由を照合しました。カーソル位置の単位はUnicodeスカラー値です。

| 操作 | 期待する結果 |
|---|---|
| `前😀後`の絵文字の後に`ab`を挿入 | `前😀ab後`になりカーソル位置は4 |
| `前😀𠮷後`で位置3から1まで逆向きに選んで`x`を入力 | `前x後`になりカーソル位置は2 |
| `試😀`の末尾への`a`の追加を拒否してから再送 | 拒否したときは`試😀`のまま。再送で1回だけ加わり`試😀a`になる |
| `試`の後に`b`を入力し、Enterを2回押す | 1回目で`b`が確定する。2回目だけが`試b`の送信を求める |
| 試験用のパスワードに`x`を追加 | ホストに渡る先行文は空。欄には1文字だけ加わる |
| `欄`の後に`c`を入れて受信側から閉じる | `欄c`になりカーソル位置は2。下書きは残らない |

#### Windowsの名前付きパイプで渡した確定済みの文

上のMozkeyとZenzの試験環境を使います。Zenzの有無ごとに新しいプロファイルを用意し、同じホストに4回ずつ接続します。

別のプログラムから受信モジュールの`Keyboard::open`を呼び、カーソルを末尾に置いたチャット欄を開きます。欄を閉じるまで`step`を呼び、変更を試験欄に反映します。

ホストには`--type "atsui{wait:8000}{enter}{wait:500}{dismiss}"`を指定します。

| 接続順 | 初めの本文 | Zenzなし | Zenzあり |
|---|---|---|---|
| 1 | 淹れたてのお茶が | あつい | 暑い |
| 2 | 淹れたてのお茶が | あつい | 熱い |
| 3 | 今日は気温が高くて | あつい | 暑い |
| 4 | 淹れたてのお茶が | あつい | 熱い |

各欄の末尾には表の文字が1回だけ入りました。8回とも確定直前の空でない変換結果は`async_pending=false`でした。

`zenz_applied=true`を確認したのはZenzを使った2回目と4回目です。1回目のお茶の例は8秒待っても「暑い」のままでした。原因は特定できていません。

#### SteamVRで入力した結果

Windows 11のビルド26320.9877で端末内のモデルを有効にし、TRIMASELを起動しました。上と同じ受信モジュールを使う試験用プログラムからキーボードに接続しました。

SteamVRのビルド27305959で仮想ヘッドセットと左右の仮想コントローラーを使いました。各欄で`atsui`と打ち、8秒待ってからEnterを1回押します。次の欄を開く前に「閉じる」を押します。

1. 初めの欄は`😀𠮷。`です。位置2から0までを逆向きに選択し、定型文の「淹れたてのお茶が」で置き換えます。

   変換後は2回とも「淹れたてのお茶が熱い。」になり、カーソル位置は10でした。

2. 次の欄は「今日は気温が高くて。」です。位置9から入力します。

   変換後に`abc😀𠮷`を追加しようとしたときだけ、受信側で1回拒否します。本文は「今日は気温が高くて暑い。」のままで、カーソル位置は11でした。

   キーボードの「もう一度送る」を押すと、2回とも`今日は気温が高くて暑いabc😀𠮷。`になりました。カーソル位置は16です。

1回目は左手から、2回目は右手から始めて左右交互に21回ずつ操作しました。どちらもチャットの送信要求はなく、下書きも残りませんでした。クリップボードの更新番号も変わりませんでした。

この試験で確認できるのは入力欄に届いた結果です。各変換でモデルが候補を並べ替えたかどうかは判別できません。

## 7. 固定した版とライセンス（14日ルール、2026-12-01 に確認）

公開日は crates.io、ライセンスは各パッケージの `license` 項目と同梱のライセンスファイルで確認しました。

| 部品 | 版 | 公開日 | ライセンス | 用途 |
|---|---|---|---|---|
| `serde`、`serde_core`、`serde_derive` | 1.0.229 | 2026-07-18 | MIT OR Apache-2.0 | 実行時／derive |
| `serde_json` | 1.0.154 | 2026-10-11 | MIT OR Apache-2.0 | 実行時 |
| `itoa` | 1.0.19 | 2026-11-09 | MIT OR Apache-2.0 | 実行時（`serde_json` 経由） |
| `memchr` | 2.8.3 | 2026-07-08 | Unlicense OR MIT | 実行時（`serde_json` 経由） |
| `zmij` | 1.0.23 | 2026-07-13 | MIT | 実行時（`serde_json` 経由） |
| `syn` | 3.0.10 | 2026-11-09 | MIT OR Apache-2.0 | ビルド（`serde_derive` 経由） |

`proc-macro2`、`quote`、`unicode-ident` は M1 と共通で、版は [m1-conversion-core.md](m1-conversion-core.md) に記録しています。表のライセンスはいずれも TRIMASEL の MIT のアプリとともに再配布できます。バイナリを配布する前（M6）に本文を `NOTICE.md` に載せます。

## 8. 未検証の事項

- **Entra ID。** 実機で確認したのはローカルアカウントだけです。SIDが`S-1-12-1-`で始まるEntra IDアカウントで6章のパイプ試験を再実行してください。
- **資源不足。** パイプの本数を制限した試験では、システム全体のメモリやハンドルが不足した場合の復帰は未検証です。
- **ASTAROTのVR入力欄。** 6節で確認したのは試験用プログラムから呼び出した受信モジュールです。実際のVR入力欄からキーボードを開き、カーソルより前の文を使ってZenzが候補を並べ替え、確定した文字が元の欄に反映されるかは未検証です。試験用プログラムではASTAROTの画面の更新を確認できません。
