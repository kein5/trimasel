//! Engine-neutral data types exchanged across the `ConversionEngine` boundary.
//!
//! Nothing in this module refers to Mozc protobuf types, so the UI, the
//! no-mode-switch layer, and the delivery layers never couple to a backend.

use std::fmt;
use std::time::Duration;

/// Opaque handle for one conversion session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SessionHandle(pub u64);

/// Keys that TRIMASEL's keyboard can send to a conversion engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// A printable character, such as a romaji letter, digit, or punctuation.
    Char(char),
    Space,
    Enter,
    Backspace,
    Delete,
    Escape,
    Tab,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
}

/// Modifier state for one key stroke.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

/// One key press from the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct KeyStroke {
    pub key: Key,
    pub modifiers: Modifiers,
}

impl KeyStroke {
    /// A key without modifiers.
    pub const fn plain(key: Key) -> Self {
        Self {
            key,
            modifiers: Modifiers {
                shift: false,
                ctrl: false,
                alt: false,
            },
        }
    }

    /// A key with Shift held.
    pub const fn shifted(key: Key) -> Self {
        Self {
            key,
            modifiers: Modifiers {
                shift: true,
                ctrl: false,
                alt: false,
            },
        }
    }
}

impl From<char> for KeyStroke {
    fn from(c: char) -> Self {
        Self::plain(Key::Char(c))
    }
}

impl From<Key> for KeyStroke {
    fn from(key: Key) -> Self {
        Self::plain(key)
    }
}

/// Stable identifier of a candidate inside the current candidate list.
///
/// Backends give each candidate an id that stays valid until the next state
/// change; it is not an index into the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CandidateId(pub i32);

/// Direction for segment focus moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SegmentDirection {
    Left,
    Right,
}

/// Kind of text field a session types into, as an application reports it
/// over the local protocol (`field_hint`).
///
/// This is the one typed vocabulary below the protocol boundary: the
/// protocol decoder rejects a name it does not know, so no layer ever
/// guesses a field kind from a string. Conversion backends ignore the
/// hint; the no-mode-switch layer uses it to decide between Japanese and
/// English and to keep private fields away from conversion and learning.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FieldHint {
    #[default]
    Chat,
    Search,
    Multiline,
    /// Prefer English; Japanese stays one press away.
    AsciiPreferred,
    /// Only ASCII is accepted: keys are typed directly.
    AsciiOnly,
    /// A URL field: keys are typed directly.
    Url,
    /// A password field: private mode (keys are typed directly, nothing is
    /// sent to conversion or learned).
    Password,
}

impl FieldHint {
    /// Every field kind.
    pub const ALL: [FieldHint; 7] = [
        FieldHint::Chat,
        FieldHint::Search,
        FieldHint::Multiline,
        FieldHint::AsciiPreferred,
        FieldHint::AsciiOnly,
        FieldHint::Url,
        FieldHint::Password,
    ];

    /// The name of this kind in the local protocol.
    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Search => "search",
            Self::Multiline => "multiline",
            Self::AsciiPreferred => "ascii_preferred",
            Self::AsciiOnly => "ascii_only",
            Self::Url => "url",
            Self::Password => "password",
        }
    }

    /// Reads a local protocol `field_hint` name. An unknown name gives
    /// `None`; the caller refuses it instead of treating the field as a
    /// chat field, so a field kind TRIMASEL does not know (which may be a
    /// private one) never reaches conversion or learning.
    pub fn from_wire_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|h| h.wire_name() == name)
    }

    /// `true` when keys bypass composition and are typed directly.
    pub fn is_direct(self) -> bool {
        matches!(self, Self::AsciiOnly | Self::Url | Self::Password)
    }
}

/// Explicit commands beyond plain key strokes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineAction {
    /// Start conversion of the current composition (the `Space` behavior).
    Convert,
    /// Make `CandidateId` the value of the focused segment and close the list.
    SelectCandidate(CandidateId),
    /// Move the focus in the candidate list without closing it.
    HighlightCandidate(CandidateId),
    /// Commit the whole composition.
    Submit,
    /// Cancel conversion and discard the composition.
    Revert,
    /// Move the focus to the neighboring conversion segment.
    MoveSegment(SegmentDirection),
    /// Make the focused segment one character shorter (negative) or longer
    /// (positive).
    ResizeSegment(i32),
    /// Show the composition as half-width ASCII.
    TransliterateHalfAscii,
    /// Show the composition as full-width katakana.
    TransliterateKatakana,
    /// Forget conversion history and the surrounding context of this session.
    ResetContext,
}

/// How a preedit segment is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SegmentStyle {
    /// Plain text (no conversion attribute).
    Plain,
    /// Composing or converted text that is not focused.
    Underline,
    /// The focused conversion segment.
    Highlight,
}

/// One segment of the composition shown in the preview bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreeditSegment {
    pub text: String,
    /// Reading of the segment, when the backend reports it.
    pub reading: Option<String>,
    pub style: SegmentStyle,
}

/// The composition (preedit) text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Preedit {
    pub segments: Vec<PreeditSegment>,
    /// Cursor position in characters (Unicode scalar values).
    pub cursor: usize,
}

impl Preedit {
    /// Concatenated text of all segments.
    pub fn text(&self) -> String {
        self.segments.iter().map(|s| s.text.as_str()).collect()
    }

    /// Index of the focused (highlighted) segment, if any.
    pub fn focused_segment(&self) -> Option<usize> {
        self.segments
            .iter()
            .position(|s| s.style == SegmentStyle::Highlight)
    }
}

/// One conversion candidate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub id: CandidateId,
    pub text: String,
    /// Short note such as "[全]" or "half-width", when the backend has one.
    pub annotation: Option<String>,
}

/// The candidate list for the focused segment (one page).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CandidateList {
    pub candidates: Vec<Candidate>,
    /// Index into `candidates` of the focused candidate, if any.
    pub focused: Option<usize>,
    /// Total number of candidates across all pages.
    pub total: usize,
}

/// Normalized engine output after a key stroke or action.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConversionState {
    /// Text committed by this step; deliver it to the target field.
    pub committed: Option<String>,
    pub preedit: Preedit,
    pub candidates: Option<CandidateList>,
    /// `false` when the engine did not use the key; the caller then handles
    /// the key itself (for example, `Enter` with no composition sends a
    /// newline or submit to the target field).
    pub consumed: bool,
    /// `true` while an asynchronous update (such as Zenz rescoring) is
    /// pending; poll with [`crate::ConversionEngine::poll_async`].
    pub async_pending: bool,
    /// `true` when the current composition comes from Zenz context
    /// correction.
    pub zenz_applied: bool,
}

impl ConversionState {
    /// `true` when there is neither a composition nor a candidate list.
    pub fn is_idle(&self) -> bool {
        self.preedit.segments.is_empty() && self.candidates.is_none()
    }
}

/// What the engine can do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EngineCapabilities {
    /// Zenz neural context correction is available (Mozkey only).
    pub zenz_rescoring: bool,
    /// Live conversion while typing is available.
    pub live_conversion: bool,
    /// Kana-kanji conversion is available at all. `false` for the ASCII
    /// fallback.
    pub kana_kanji: bool,
}

/// Health reported to the UI status indicator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineHealth {
    /// The backend has not started yet.
    Stopped,
    /// The backend is starting.
    Starting,
    /// Japanese conversion is available.
    Ready,
    /// Japanese conversion is not available; typing falls back to direct
    /// ASCII input.
    Degraded { reason: String },
}

/// Which local conversion server family a backend talks to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EngineFlavor {
    /// `koyasi777/mozkey` with TRIMASEL's patches (Zenz available).
    Mozkey,
    /// Upstream `google/mozc` (D14 fallback; no Zenz).
    UpstreamMozc,
    /// No conversion; direct ASCII input.
    AsciiFallback,
}

/// Errors returned across the `ConversionEngine` boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineError {
    /// The backend is not running or could not be reached.
    Unavailable(String),
    /// The backend did not answer within the time limit.
    Timeout,
    /// The backend answered with something TRIMASEL cannot read.
    Protocol(String),
    /// The backend rejected the request (for example, an unknown session).
    Rejected(String),
    /// The session handle does not belong to this engine.
    UnknownSession(SessionHandle),
    /// The engine does not support this operation.
    Unsupported(&'static str),
}

impl EngineError {
    /// `true` when the error means the backend process is gone or hung, so a
    /// supervisor should restart it.
    pub fn is_backend_failure(&self) -> bool {
        matches!(self, Self::Unavailable(_) | Self::Timeout)
    }
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(m) => write!(f, "conversion backend unavailable: {m}"),
            Self::Timeout => f.write_str("conversion backend timed out"),
            Self::Protocol(m) => write!(f, "conversion protocol error: {m}"),
            Self::Rejected(m) => write!(f, "conversion request rejected: {m}"),
            Self::UnknownSession(h) => write!(f, "unknown conversion session {}", h.0),
            Self::Unsupported(op) => write!(f, "operation not supported: {op}"),
        }
    }
}

impl std::error::Error for EngineError {}

/// Convenience alias.
pub type EngineResult<T> = Result<T, EngineError>;

/// Time until the next asynchronous update should be polled.
pub type AsyncDelay = Duration;
