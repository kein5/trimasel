//! The `v1` messages of TRIMASEL's local protocol (design Section 4.5) and
//! their JSON encoding.
//!
//! Every frame is one JSON object with `"v": 1` and a `"type"` naming the
//! message. Fields this version does not know are ignored, so a later minor
//! revision can add fields without breaking `v1` peers. Text positions
//! (`cursor_pos`, `selection_end`, `updated_cursor_pos`, `cursor`) count
//! Unicode scalar values (Rust `char`s), the unit the conversion boundary
//! uses for its preedit cursor.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The protocol version every frame carries in `v`.
pub const PROTOCOL_VERSION: u32 = 1;

/// Longest `session_id`, `request_id`, or `client_name`, in characters.
pub const MAX_ID_CHARS: usize = 128;
/// Longest `field_id`, `purpose`, or `client_version`, in characters.
pub const MAX_LABEL_CHARS: usize = 256;

/// Messages a client (ASTAROT's thin receiver or another app) sends.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    Hello(Hello),
    OpenKeyboard(OpenKeyboard),
    CommitAck(CommitAck),
    CloseKeyboard(CloseKeyboard),
    Ping(Ping),
    Pong(Ping),
    Error(ErrorMessage),
}

/// Messages TRIMASEL sends to a client.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    Welcome(Welcome),
    KeyboardOpened(KeyboardOpened),
    CompositionUpdate(CompositionUpdate),
    Commit(Commit),
    KeyboardClosed(KeyboardClosed),
    Ping(Ping),
    Pong(Ping),
    Error(ErrorMessage),
}

/// `hello`: the first message of a connection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub client_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_version: Option<String>,
    /// Optional features the client supports. `v1` defines none; TRIMASEL
    /// ignores unknown entries.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub capabilities: Vec<String>,
}

/// `welcome`: the answer to `hello`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Welcome {
    pub protocol_version: u32,
    pub server_version: String,
    pub engine_status: EngineStatus,
    /// Features of this server: `composition_update`, `edit_mode`,
    /// `submit_field`, and, while Japanese conversion is running,
    /// `kana_kanji` and (Mozkey) `zenz_rescoring`.
    pub capabilities: Vec<String>,
}

/// Readiness of Japanese conversion reported in `welcome`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EngineStatus {
    /// Japanese conversion is available.
    Ready,
    /// The conversion server is still starting; typing works as direct
    /// input meanwhile.
    Starting,
    /// Japanese conversion is unavailable; typing works as direct ASCII
    /// input.
    Degraded,
    /// A status this version does not know.
    #[serde(other)]
    Other,
}

/// What kind of text field the keyboard is opened for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldHint {
    #[default]
    Chat,
    Search,
    /// `Enter` outside a composition inserts a newline instead of
    /// submitting.
    Multiline,
    /// Signal for the no-mode-switch layer to prefer English (M3).
    AsciiPreferred,
    /// Only ASCII is accepted; keys are typed directly without conversion
    /// (Issue #8).
    AsciiOnly,
    /// A URL field; keys are typed directly without conversion (Issue #8).
    Url,
    /// The field text never reaches the conversion engine; keys are
    /// committed as raw ASCII and nothing is learned (design Section 5.4).
    Password,
}

/// The typed field kind handed to the conversion boundary. The match is
/// exhaustive, so a kind added to the protocol cannot be forgotten here.
/// A name this version does not know never gets this far: decoding the
/// message fails and the client receives `invalid_message`.
impl From<FieldHint> for trimasel_conversion::FieldHint {
    fn from(hint: FieldHint) -> Self {
        match hint {
            FieldHint::Chat => Self::Chat,
            FieldHint::Search => Self::Search,
            FieldHint::Multiline => Self::Multiline,
            FieldHint::AsciiPreferred => Self::AsciiPreferred,
            FieldHint::AsciiOnly => Self::AsciiOnly,
            FieldHint::Url => Self::Url,
            FieldHint::Password => Self::Password,
        }
    }
}

/// Where the client would like the keyboard to appear: a pose in SteamVR's
/// standing tracking space (meters; orientation is a unit quaternion
/// `x, y, z, w`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnchorPose {
    pub position: [f64; 3],
    pub orientation: [f64; 4],
}

impl AnchorPose {
    /// `true` when all components are finite and the quaternion's squared
    /// norm exceeds `1e-12`. Clients should send a unit quaternion.
    pub fn is_valid(&self) -> bool {
        let finite = self
            .position
            .iter()
            .chain(self.orientation.iter())
            .all(|x| x.is_finite());
        let norm: f64 = self.orientation.iter().map(|x| x * x).sum();
        finite && norm > 1e-12
    }
}

/// `open_keyboard`: show the keyboard for one text field.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OpenKeyboard {
    /// Chosen by the client; names this keyboard session in later messages.
    pub session_id: String,
    /// Optional correlation id echoed in `keyboard_opened` or `error`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    /// Stable id of the text field. TRIMASEL keeps an uncommitted draft per
    /// client and field (D6).
    pub field_id: String,
    /// Text already in the field.
    #[serde(default)]
    pub initial_text: String,
    /// Cursor position in `initial_text`; the end of the text when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor_pos: Option<u32>,
    /// Other end of a selection that starts at `cursor_pos`. The first
    /// commit replaces the selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection_end: Option<u32>,
    #[serde(default)]
    pub field_hint: FieldHint,
    /// Short label of the field shown with the keyboard; TRIMASEL does not
    /// interpret it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purpose: Option<String>,
    /// Field length limit, shown to the user; the client still enforces it
    /// through `commit_ack`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_length: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_pose: Option<AnchorPose>,
}

/// `keyboard_opened`: the keyboard is shown and bound to the field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyboardOpened {
    pub session_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
}

/// How a composition segment is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SegmentStyle {
    Plain,
    Underline,
    /// The focused conversion segment.
    Highlight,
}

/// One segment of the composition.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Segment {
    pub text: String,
    pub style: SegmentStyle,
}

/// `composition_update`: live preview of the uncommitted composition.
/// Clients that only apply commits may ignore it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompositionUpdate {
    pub session_id: String,
    /// Whole composition text (empty when the composition was cleared).
    pub preedit: String,
    pub segments: Vec<Segment>,
    /// Index of the focused segment, or `null`.
    pub active_segment: Option<u32>,
    /// Cursor inside `preedit`.
    pub cursor: u32,
}

/// How a client applies a `commit`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EditMode {
    /// Insert `text` at the cursor.
    InsertAtCursor,
    /// Replace the selection given in `open_keyboard` with `text`.
    ReplaceSelection,
    /// Replace the whole field with `text` and put the cursor at
    /// `cursor_pos` (used for deletions outside a composition).
    ReplaceAll,
}

/// `commit`: text to apply to the field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Commit {
    pub session_id: String,
    /// Increases by one per commit within a session, starting at 1.
    pub commit_id: u64,
    pub text: String,
    pub edit_mode: EditMode,
    /// `true` when the user pressed the final send key; the client may send
    /// or submit its field.
    pub submit_field: bool,
    /// Cursor after applying a `replace_all` commit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor_pos: Option<u32>,
}

/// `commit_ack`: the client applied (or refused) a commit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitAck {
    pub session_id: String,
    pub commit_id: u64,
    pub accepted: bool,
    /// Field text after the commit; refreshes TRIMASEL's conversion
    /// context. Clients should send it with every acknowledgement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_cursor_pos: Option<u32>,
}

/// Why a client closes the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloseRequestReason {
    FieldClosed,
    AppHidden,
    UserAction,
    /// A reason this version does not know; the keyboard still closes.
    #[serde(other)]
    Other,
}

/// `close_keyboard`: the client dismisses the keyboard.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloseKeyboard {
    pub session_id: String,
    pub reason: CloseRequestReason,
}

/// Why a keyboard session ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloseReason {
    /// The user sent the field (`commit` with `submit_field: true`).
    Submitted,
    /// The user closed the keyboard; the draft is kept.
    UserDismissed,
    /// The user cancelled; the draft is discarded.
    Cancelled,
    /// The client sent `close_keyboard` or disconnected.
    ClientClosed,
    /// Another `open_keyboard` took over the keyboard.
    Superseded,
    /// A reason this version does not know.
    #[serde(other)]
    Other,
}

/// `keyboard_closed`: the keyboard session ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyboardClosed {
    pub session_id: String,
    pub reason: CloseReason,
    /// `true` when TRIMASEL keeps uncommitted text for this field (D6).
    pub has_draft: bool,
}

/// `ping` and `pong`. `pong` echoes the `ts_ms` of the `ping`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ping {
    pub ts_ms: u64,
}

/// Error codes of the `error` message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// `v` is not 1. The connection is closed.
    UnsupportedVersion,
    /// TRIMASEL serves its maximum number of connections.
    Busy,
    /// `open_keyboard` describes the field inconsistently.
    InvalidField,
    /// Japanese conversion could not create a session.
    EngineUnavailable,
    /// The frame is not a valid message.
    InvalidMessage,
    /// A message other than `hello`, `ping`, `pong`, or `error` came before
    /// `hello`.
    HandshakeRequired,
    /// The `session_id` names no session of this connection.
    UnknownSession,
    /// The `commit_id` names no commit waiting for acknowledgement.
    UnknownCommit,
    /// The frame exceeds the size limit.
    FrameTooLarge,
    /// A code this version does not know.
    #[serde(other)]
    Other,
}

/// `error`: structured error report. Peers never answer an `error` with an
/// `error`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorMessage {
    pub code: ErrorCode,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    /// `false` when the sender closes the connection after this error.
    pub recoverable: bool,
}

/// Why a frame could not be decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DecodeErrorKind {
    /// Not JSON, not an object, no `type`, an unknown `type`, or a field
    /// with a missing or wrong value.
    InvalidMessage,
    /// `v` is present but not 1.
    UnsupportedVersion,
}

/// A frame that could not be decoded, with whatever ids could be read from
/// it so the error reply can name them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodeError {
    pub kind: DecodeErrorKind,
    pub detail: String,
    /// The `type` field, when it is a string.
    pub message_type: Option<String>,
    pub session_id: Option<String>,
    pub request_id: Option<String>,
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.detail)
    }
}

impl std::error::Error for DecodeError {}

/// Encoding and decoding of one direction's messages.
pub trait WireMessage: Serialize + DeserializeOwned + Sized {
    /// One JSON object with `"v": 1` first, without a trailing newline.
    fn encode(&self) -> String {
        #[derive(Serialize)]
        struct Envelope<'a, M> {
            v: u32,
            #[serde(flatten)]
            message: &'a M,
        }
        serde_json::to_string(&Envelope {
            v: PROTOCOL_VERSION,
            message: self,
        })
        .expect("protocol messages always serialize")
    }

    /// Decodes one frame (one JSON object).
    fn decode(frame: &str) -> Result<Self, DecodeError> {
        let value: Value = serde_json::from_str(frame).map_err(|e| DecodeError {
            kind: DecodeErrorKind::InvalidMessage,
            detail: format!("not JSON: {e}"),
            message_type: None,
            session_id: None,
            request_id: None,
        })?;
        let Value::Object(map) = &value else {
            return Err(DecodeError {
                kind: DecodeErrorKind::InvalidMessage,
                detail: "frame is not a JSON object".to_owned(),
                message_type: None,
                session_id: None,
                request_id: None,
            });
        };
        let text = |key: &str| map.get(key).and_then(Value::as_str).map(str::to_owned);
        let fail = |kind, detail: String| DecodeError {
            kind,
            detail,
            message_type: text("type"),
            session_id: text("session_id"),
            request_id: text("request_id"),
        };
        match map.get("v") {
            None => {
                return Err(fail(
                    DecodeErrorKind::InvalidMessage,
                    "missing field `v`".to_owned(),
                ));
            }
            Some(v) if v.as_u64() == Some(u64::from(PROTOCOL_VERSION)) => {}
            Some(v) if v.is_number() => {
                return Err(fail(
                    DecodeErrorKind::UnsupportedVersion,
                    format!("protocol version {v} is not supported; this server speaks v1"),
                ));
            }
            Some(_) => {
                return Err(fail(
                    DecodeErrorKind::InvalidMessage,
                    "field `v` is not a number".to_owned(),
                ));
            }
        }
        if text("type").is_none() {
            return Err(fail(
                DecodeErrorKind::InvalidMessage,
                "missing string field `type`".to_owned(),
            ));
        }
        serde_json::from_value(value.clone())
            .map_err(|e| fail(DecodeErrorKind::InvalidMessage, e.to_string()))
    }
}

impl WireMessage for ClientMessage {}
impl WireMessage for ServerMessage {}

impl ClientMessage {
    /// The wire name of the message (`hello`, `open_keyboard`, ...).
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Hello(_) => "hello",
            Self::OpenKeyboard(_) => "open_keyboard",
            Self::CommitAck(_) => "commit_ack",
            Self::CloseKeyboard(_) => "close_keyboard",
            Self::Ping(_) => "ping",
            Self::Pong(_) => "pong",
            Self::Error(_) => "error",
        }
    }
}

impl ServerMessage {
    /// The wire name of the message (`welcome`, `commit`, ...).
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Welcome(_) => "welcome",
            Self::KeyboardOpened(_) => "keyboard_opened",
            Self::CompositionUpdate(_) => "composition_update",
            Self::Commit(_) => "commit",
            Self::KeyboardClosed(_) => "keyboard_closed",
            Self::Ping(_) => "ping",
            Self::Pong(_) => "pong",
            Self::Error(_) => "error",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_puts_version_and_type_first() {
        let m = ServerMessage::Pong(Ping { ts_ms: 7 });
        assert_eq!(m.encode(), r#"{"v":1,"type":"pong","ts_ms":7}"#);
    }

    #[test]
    fn open_keyboard_defaults_and_round_trip() {
        let m = ClientMessage::decode(
            r#"{"v":1,"type":"open_keyboard","session_id":"s1","field_id":"chat"}"#,
        )
        .unwrap();
        let ClientMessage::OpenKeyboard(open) = &m else {
            panic!("{m:?}");
        };
        assert_eq!(open.initial_text, "");
        assert_eq!(open.cursor_pos, None);
        assert_eq!(open.field_hint, FieldHint::Chat);
        assert_eq!(ClientMessage::decode(&m.encode()).unwrap(), m);
    }

    #[test]
    fn unknown_fields_are_ignored() {
        let m = ClientMessage::decode(r#"{"v":1,"type":"ping","ts_ms":1,"later":true}"#);
        assert_eq!(m.unwrap(), ClientMessage::Ping(Ping { ts_ms: 1 }));
    }

    #[test]
    fn unknown_reason_and_code_are_tolerated() {
        let m = ClientMessage::decode(
            r#"{"v":1,"type":"close_keyboard","session_id":"s","reason":"later"}"#,
        )
        .unwrap();
        assert_eq!(
            m,
            ClientMessage::CloseKeyboard(CloseKeyboard {
                session_id: "s".into(),
                reason: CloseRequestReason::Other,
            })
        );
        let e = ServerMessage::decode(
            r#"{"v":1,"type":"error","code":"later","message":"m","recoverable":true}"#,
        )
        .unwrap();
        assert!(matches!(
            e,
            ServerMessage::Error(ErrorMessage {
                code: ErrorCode::Other,
                ..
            })
        ));
    }

    #[test]
    fn field_hints_from_issue_8_are_accepted() {
        for (wire, hint) in [
            ("ascii_only", FieldHint::AsciiOnly),
            ("url", FieldHint::Url),
        ] {
            let frame = format!(
                r#"{{"v":1,"type":"open_keyboard","session_id":"s","field_id":"f","field_hint":"{wire}"}}"#
            );
            let ClientMessage::OpenKeyboard(o) = ClientMessage::decode(&frame).unwrap() else {
                panic!()
            };
            assert_eq!(o.field_hint, hint);
        }
    }

    #[test]
    fn field_hints_use_the_same_names_as_the_conversion_boundary() {
        use trimasel_conversion::FieldHint as Engine;
        for hint in Engine::ALL {
            let frame = format!(
                r#"{{"v":1,"type":"open_keyboard","session_id":"s","field_id":"f","field_hint":"{}"}}"#,
                hint.wire_name()
            );
            let ClientMessage::OpenKeyboard(o) = ClientMessage::decode(&frame).unwrap() else {
                panic!()
            };
            assert_eq!(Engine::from(o.field_hint), hint, "{}", hint.wire_name());
            // Both sides agree on which fields are typed directly.
            assert_eq!(
                matches!(
                    o.field_hint,
                    FieldHint::Password | FieldHint::AsciiOnly | FieldHint::Url
                ),
                hint.is_direct()
            );
        }
        // A name neither side knows is refused by both, never read as chat.
        assert_eq!(Engine::from_wire_name("secret"), None);
    }

    #[test]
    fn unknown_field_hint_is_rejected() {
        let e = ClientMessage::decode(
            r#"{"v":1,"type":"open_keyboard","session_id":"s","field_id":"f","field_hint":"secret"}"#,
        )
        .unwrap_err();
        assert_eq!(e.kind, DecodeErrorKind::InvalidMessage);
        assert_eq!(e.session_id.as_deref(), Some("s"));
    }

    #[test]
    fn malformed_frames_are_classified() {
        let cases = [
            ("not json", DecodeErrorKind::InvalidMessage),
            ("[1,2]", DecodeErrorKind::InvalidMessage),
            (
                r#"{"type":"ping","ts_ms":1}"#,
                DecodeErrorKind::InvalidMessage,
            ),
            (
                r#"{"v":"1","type":"ping","ts_ms":1}"#,
                DecodeErrorKind::InvalidMessage,
            ),
            (
                r#"{"v":2,"type":"hello","client_name":"x"}"#,
                DecodeErrorKind::UnsupportedVersion,
            ),
            (r#"{"v":1,"ts_ms":1}"#, DecodeErrorKind::InvalidMessage),
            (
                r#"{"v":1,"type":"teleport"}"#,
                DecodeErrorKind::InvalidMessage,
            ),
            (r#"{"v":1,"type":"ping"}"#, DecodeErrorKind::InvalidMessage),
            (
                r#"{"v":1,"type":"commit_ack","session_id":"s","commit_id":-1,"accepted":true}"#,
                DecodeErrorKind::InvalidMessage,
            ),
            (
                r#"{"v":1,"type":"welcome","protocol_version":1}"#,
                DecodeErrorKind::InvalidMessage,
            ),
        ];
        for (frame, kind) in cases {
            assert_eq!(
                ClientMessage::decode(frame).unwrap_err().kind,
                kind,
                "{frame}"
            );
        }
    }

    #[test]
    fn anchor_pose_validation() {
        let ok = AnchorPose {
            position: [0.0, 1.2, -0.5],
            orientation: [0.0, 0.0, 0.0, 1.0],
        };
        assert!(ok.is_valid());
        assert!(
            !AnchorPose {
                orientation: [0.0; 4],
                ..ok
            }
            .is_valid()
        );
        assert!(
            !AnchorPose {
                position: [f64::NAN, 0.0, 0.0],
                ..ok
            }
            .is_valid()
        );
    }

    #[test]
    fn commit_and_ack_preserve_large_ids_and_escaped_text() {
        let text = "一行目\n\"二行目\"\\🦀";
        for (mode, name, cursor) in [
            (EditMode::InsertAtCursor, "insert_at_cursor", None),
            (EditMode::ReplaceSelection, "replace_selection", None),
            (EditMode::ReplaceAll, "replace_all", Some(0)),
        ] {
            let message = ServerMessage::Commit(Commit {
                session_id: "入力".into(),
                commit_id: u64::MAX,
                text: text.into(),
                edit_mode: mode,
                submit_field: false,
                cursor_pos: cursor,
            });
            let frame = message.encode();
            assert!(!frame.contains('\n'));
            let json: Value = serde_json::from_str(&frame).unwrap();
            assert_eq!(json["type"], "commit");
            assert_eq!(json["edit_mode"], name);
            assert_eq!(json["commit_id"].as_u64(), Some(u64::MAX));
            assert_eq!(json.get("cursor_pos").is_some(), cursor.is_some());
            assert_eq!(ServerMessage::decode(&frame).unwrap(), message);
        }

        let ack = ClientMessage::CommitAck(CommitAck {
            session_id: "入力".into(),
            commit_id: u64::MAX,
            accepted: true,
            updated_text: Some(text.into()),
            updated_cursor_pos: Some(0),
        });
        assert_eq!(ClientMessage::decode(&ack.encode()).unwrap(), ack);
        assert!(ServerMessage::decode(&ack.encode()).is_err());
    }

    #[test]
    fn composition_round_trip_keeps_segment_order_and_scalar_cursor() {
        let frame = r#"{"v":1,"type":"composition_update","session_id":"s","preedit":"🦀かな","segments":[{"text":"🦀","style":"plain"},{"text":"かな","style":"highlight"}],"active_segment":1,"cursor":3}"#;
        let message = ServerMessage::decode(frame).unwrap();
        let ServerMessage::CompositionUpdate(update) = &message else {
            panic!("expected composition")
        };
        assert_eq!(update.segments[1].style, SegmentStyle::Highlight);
        assert_eq!(update.active_segment, Some(1));
        assert_eq!(update.cursor as usize, update.preedit.chars().count());
        assert_eq!(
            serde_json::from_str::<Value>(&message.encode()).unwrap(),
            serde_json::from_str::<Value>(frame).unwrap()
        );
    }

    #[test]
    fn invalid_commit_ids_keep_error_correlation_fields() {
        for id in ["-1", "18446744073709551616", "1.5", "null", r#""1""#] {
            let frame = format!(
                r#"{{"v":1,"type":"commit_ack","session_id":"s","request_id":"r","commit_id":{id},"accepted":true}}"#
            );
            let err = ClientMessage::decode(&frame).unwrap_err();
            assert_eq!(err.kind, DecodeErrorKind::InvalidMessage);
            assert_eq!(err.message_type.as_deref(), Some("commit_ack"));
            assert_eq!(err.session_id.as_deref(), Some("s"));
            assert_eq!(err.request_id.as_deref(), Some("r"));
        }
    }
}
