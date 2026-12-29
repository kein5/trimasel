//! The session server: the OS-independent state machine of TRIMASEL's local
//! protocol (design Section 4.5).
//!
//! [`ProtocolServer`] performs no I/O. The caller feeds it connection
//! events, received frames, overlay input, and the current time, and gets
//! back an [`Output`]: frames to send, connections to close, and events for
//! the keyboard overlay. [`crate::runtime`] drives it over a platform
//! [`trimasel_platform::IpcListener`]; tests drive it directly.
//!
//! Rules it enforces:
//!
//! - One keyboard session at a time. A new `open_keyboard` from any client
//!   ends the current session with `keyboard_closed` (`superseded`).
//! - A client that disconnects loses its session (`client_closed`); the
//!   server and the other connections keep running.
//! - Field context: the text before the cursor (and after it) goes to
//!   [`ConversionEngine::set_context`]. A `password` field gets no conversion
//!   session at all: its text never reaches the engine, nothing is learned,
//!   and keys are committed as raw ASCII. `ascii_only` and `url` fields are
//!   typed directly in the same way (Issue #8), but are not secret.
//! - Drafts (D6): when a session ends, a non-empty composition and commits
//!   the client refused or did not acknowledge stay in memory for the same
//!   client and `field_id`, and come back when that field opens again.
//!   Password fields never keep a draft.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use trimasel_conversion::{
    ConversionEngine, ConversionState, EngineAction, EngineHealth, Key, KeyStroke, SessionHandle,
};

use crate::field::FieldText;
use crate::frame::{FrameError, MAX_FRAME_BYTES};
use crate::message::{
    AnchorPose, ClientMessage, CloseKeyboard, CloseReason, Commit, CommitAck, CompositionUpdate,
    DecodeErrorKind, EditMode, EngineStatus, ErrorCode, ErrorMessage, FieldHint, Hello,
    KeyboardClosed, KeyboardOpened, MAX_ID_CHARS, MAX_LABEL_CHARS, OpenKeyboard, PROTOCOL_VERSION,
    Ping, Segment, SegmentStyle, ServerMessage, Welcome, WireMessage,
};

/// Identifies one client connection.
pub type ConnId = u64;

/// Settings of the session server.
#[derive(Clone, Debug)]
pub struct ServerConfig {
    /// Reported in `welcome`.
    pub server_version: String,
    /// TRIMASEL sends `ping` after a client has been silent this long.
    pub ping_interval: Duration,
    /// A client silent this long is disconnected as dead.
    pub peer_timeout: Duration,
    /// Further connections get `error` (`busy`) and are closed.
    pub max_connections: usize,
    /// End the session (`submitted`) after a `commit` with `submit_field`.
    pub close_on_submit: bool,
    /// Fields whose drafts are kept; the least recently used is dropped.
    pub max_drafts: usize,
    /// Characters of field text passed as context on each side of the
    /// cursor.
    pub context_chars: usize,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            server_version: env!("CARGO_PKG_VERSION").to_owned(),
            ping_interval: Duration::from_secs(10),
            peer_timeout: Duration::from_secs(30),
            max_connections: 8,
            close_on_submit: true,
            max_drafts: 16,
            context_chars: 256,
        }
    }
}

/// Identity of one retry list in one open field. Clones refer to the same
/// list even when another field or a later refusal has identical text.
#[derive(Clone, Debug, Default, Eq)]
pub struct RetryRevision(Arc<()>);

impl PartialEq for RetryRevision {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// One opening of a field, independent of client-supplied IDs and retry changes.
#[derive(Clone, Debug, Default, Eq)]
pub struct FieldOpening(Arc<()>);

impl PartialEq for FieldOpening {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// What the keyboard overlay needs to show for the open field.
#[derive(Clone, Debug, PartialEq)]
pub struct SessionInfo {
    pub opening: FieldOpening,
    pub session_id: String,
    pub field_id: String,
    pub client_name: String,
    pub field_hint: FieldHint,
    pub purpose: Option<String>,
    pub max_length: Option<u32>,
    pub anchor_pose: Option<AnchorPose>,
    /// Field text before the cursor, for the muted preview (design Section
    /// 3.4). Empty for private or stale fields.
    pub preceding_text: String,
    /// Commit texts the client refused or never acknowledged, kept for this
    /// field (D6). [`ProtocolServer::resend_undelivered`] sends them again.
    pub undelivered: Vec<String>,
    pub retry_revision: RetryRevision,
}

/// What the overlay reacts to.
#[derive(Clone, Debug, PartialEq)]
pub enum HostEvent {
    /// Show the keyboard for this field.
    Opened(SessionInfo),
    /// The composition or the candidate list changed.
    State(ConversionState),
    /// Text was sent to the client field.
    Committed {
        text: String,
        submit_field: bool,
        /// Field text before the cursor after this commit, for the muted
        /// preview. Empty for private or stale fields.
        preceding_text: String,
    },
    /// A `commit_ack` changed the visible preview context. Empty when the
    /// field is private or its contents are no longer known.
    ContextUpdated { preceding_text: String },
    /// Insert the refused text at this index in the retry list.
    CommitRefused {
        index: usize,
        text: String,
        revision: RetryRevision,
    },
    /// Remove the accepted entry at this index in the restored retry list.
    RestoredCommitAccepted {
        index: usize,
        revision: RetryRevision,
    },
    /// The runtime processed a retry, discard or clear for this list.
    RetryListCleared,
    /// Hide the keyboard.
    Closed {
        session_id: String,
        reason: CloseReason,
        has_draft: bool,
    },
    /// An overlay key the server did not use: no session is open, or the
    /// key has no meaning for this field (for example arrows outside a
    /// composition).
    KeyUnhandled(KeyStroke),
}

/// Result of one server step.
#[derive(Debug, Default)]
pub struct Output {
    /// Frames to send, in order.
    pub messages: Vec<(ConnId, ServerMessage)>,
    /// Connections to close after their queued frames are written. The
    /// server has already forgotten them.
    pub disconnect: Vec<ConnId>,
    pub events: Vec<HostEvent>,
}

impl Output {
    fn send(&mut self, conn: ConnId, message: ServerMessage) {
        self.messages.push((conn, message));
    }

    fn error(
        &mut self,
        conn: ConnId,
        code: ErrorCode,
        message: impl Into<String>,
        session_id: Option<String>,
        request_id: Option<String>,
        recoverable: bool,
    ) {
        let mut reply = ServerMessage::Error(ErrorMessage {
            code,
            message: message.into(),
            session_id,
            request_id,
            recoverable,
        });
        if reply.encode().len() > MAX_FRAME_BYTES
            && let ServerMessage::Error(error) = &mut reply
        {
            error.message = "Request rejected".into();
            for id in [&mut error.session_id, &mut error.request_id] {
                if id
                    .as_ref()
                    .is_some_and(|s| s.chars().count() > MAX_ID_CHARS)
                {
                    *id = None;
                }
            }
        }
        self.send(conn, reply);
    }
}

/// Sessions remembered per connection so a late `close_keyboard` or
/// `commit_ack` for a session TRIMASEL already ended is not an error.
const RECENTLY_CLOSED: usize = 16;

#[derive(Debug)]
struct Conn {
    /// Set by `hello`.
    client_name: Option<String>,
    last_seen: Instant,
    ping_sent: bool,
    /// Each successful open owns a distinct allocation. Drafts retain that
    /// identity even if a later connection reuses both ConnId and session_id.
    used_session_ids: HashSet<Arc<str>>,
    recently_closed: VecDeque<String>,
}

impl Conn {
    fn remember_closed(&mut self, session_id: String) {
        if self.recently_closed.len() == RECENTLY_CLOSED {
            self.recently_closed.pop_front();
        }
        self.recently_closed.push_back(session_id);
    }
}

#[derive(Clone, Debug)]
struct Pending {
    commit_id: u64,
    text: String,
    mode: EditMode,
    /// Sent while password or manual private mode was active; never kept as
    /// undelivered text or parked in a draft.
    private: bool,
}

#[derive(Clone, Debug)]
struct Undelivered {
    origin: Arc<str>,
    commit_id: u64,
    text: String,
    restored: bool,
    /// `true` once the client refused it; otherwise it was not acknowledged
    /// before the session ended and a late acceptance removes it.
    refused: bool,
}

fn resolve_late_ack(
    undelivered: &mut Vec<Undelivered>,
    origin: &Arc<str>,
    ack: &CommitAck,
) -> Option<usize> {
    let index = undelivered.iter().position(|u| {
        Arc::ptr_eq(&u.origin, origin) && u.commit_id == ack.commit_id && !u.refused
    })?;
    if ack.accepted {
        undelivered.remove(index);
    } else {
        undelivered[index].refused = true;
    }
    Some(index)
}

#[derive(Debug)]
struct Active {
    conn: ConnId,
    origin: Arc<str>,
    info: SessionInfo,
    field: FieldText,
    /// An acknowledgement left the field contents uncertain. Hide the
    /// preview context and block whole-field edits until a usable snapshot.
    field_stale: bool,
    last_field_ack: u64,
    /// An accepted edit leaves `pending` and cannot be replayed over an older snapshot.
    last_textless_edit: u64,
    /// `None` for password fields.
    engine: Option<SessionHandle>,
    /// `true` once this session was opened or committed in manual private
    /// mode (or is a password field). Suppresses `preceding_text` and
    /// `set_context` for the rest of the session so secrets never leak if
    /// private mode is turned off later.
    private_used: bool,
    state: ConversionState,
    sent: CompositionUpdate,
    next_commit: u64,
    pending: Vec<Pending>,
    undelivered: Vec<Undelivered>,
}

impl Active {
    fn is_password(&self) -> bool {
        self.info.field_hint == FieldHint::Password
    }

    fn suppresses_context(&self, private_now: bool) -> bool {
        self.is_password() || self.private_used || private_now
    }

    /// Keys are typed as they are and nothing reaches the engine.
    fn is_direct(&self) -> bool {
        self.engine.is_none()
    }

    fn sync_preceding_text(&mut self, n: usize, private_now: bool) {
        if self.field_stale || self.suppresses_context(private_now) {
            self.info.preceding_text.clear();
        } else {
            self.info.preceding_text = self.field.preceding(n);
        }
    }

    /// Hiding an uncertain preview does not change the conversion context.
    fn engine_preceding(&self, n: usize) -> std::borrow::Cow<'_, str> {
        if self.field_stale {
            self.field.preceding(n).into()
        } else {
            self.info.preceding_text.as_str().into()
        }
    }

    fn sync_undelivered(&mut self) {
        self.info.retry_revision = RetryRevision::default();
        self.info.undelivered = self.undelivered.iter().map(|u| u.text.clone()).collect();
    }
}

#[derive(Debug)]
struct Draft {
    /// Conversion session that still holds the composition.
    engine: Option<SessionHandle>,
    state: ConversionState,
    undelivered: Vec<Undelivered>,
    last_used: u64,
}

impl Draft {
    fn is_empty(&self) -> bool {
        self.engine.is_none() && self.undelivered.is_empty()
    }
}

/// Draft key: client name and field id.
type DraftKey = (String, String);

/// The local protocol session server over a conversion engine.
#[derive(Debug)]
pub struct ProtocolServer<E: ConversionEngine> {
    engine: E,
    config: ServerConfig,
    epoch: Instant,
    conns: HashMap<ConnId, Conn>,
    active: Option<Active>,
    drafts: HashMap<DraftKey, Draft>,
    draft_clock: u64,
}

impl<E: ConversionEngine> ProtocolServer<E> {
    /// A server over `engine`. Start the engine before or after; typing
    /// works through whatever the engine provides.
    pub fn new(engine: E, config: ServerConfig, now: Instant) -> Self {
        Self {
            engine,
            config,
            epoch: now,
            conns: HashMap::new(),
            active: None,
            drafts: HashMap::new(),
            draft_clock: 0,
        }
    }

    pub fn config(&self) -> &ServerConfig {
        &self.config
    }

    pub fn engine(&self) -> &E {
        &self.engine
    }

    /// The engine, for overlay actions outside the protocol (for example a
    /// manual restart). Do not delete sessions through it.
    pub fn engine_mut(&mut self) -> &mut E {
        &mut self.engine
    }

    /// The open keyboard session, if any.
    pub fn active_session(&self) -> Option<&SessionInfo> {
        self.active.as_ref().map(|a| &a.info)
    }

    /// Current conversion state of the open session.
    pub fn active_state(&self) -> Option<&ConversionState> {
        self.active.as_ref().map(|a| &a.state)
    }

    pub fn connection_count(&self) -> usize {
        self.conns.len()
    }

    /// Number of fields with a kept draft.
    pub fn draft_count(&self) -> usize {
        self.drafts.len()
    }

    // ----- connections -------------------------------------------------

    /// A client connected.
    pub fn connect(&mut self, conn: ConnId, now: Instant) -> Output {
        let mut out = Output::default();
        if self.conns.len() >= self.config.max_connections {
            out.error(
                conn,
                ErrorCode::Busy,
                "TRIMASEL serves its maximum number of connections",
                None,
                None,
                false,
            );
            out.disconnect.push(conn);
            return out;
        }
        self.conns.insert(
            conn,
            Conn {
                client_name: None,
                last_seen: now,
                ping_sent: false,
                used_session_ids: HashSet::new(),
                recently_closed: VecDeque::new(),
            },
        );
        out
    }

    /// The client's stream ended (closed, broken, or shut down).
    pub fn disconnect(&mut self, conn: ConnId) -> Output {
        let mut out = Output::default();
        self.forget_conn(conn, &mut out);
        out
    }

    /// One frame arrived from `conn`.
    pub fn receive(
        &mut self,
        conn: ConnId,
        frame: Result<&str, &FrameError>,
        now: Instant,
    ) -> Output {
        let mut out = Output::default();
        let Some(c) = self.conns.get_mut(&conn) else {
            return out;
        };
        c.last_seen = now;
        c.ping_sent = false;
        let line = match frame {
            Ok(line) => line,
            Err(FrameError::TooLarge) => {
                out.error(
                    conn,
                    ErrorCode::FrameTooLarge,
                    FrameError::TooLarge.to_string(),
                    None,
                    None,
                    true,
                );
                return out;
            }
            Err(e) => {
                out.error(
                    conn,
                    ErrorCode::InvalidMessage,
                    e.to_string(),
                    None,
                    None,
                    true,
                );
                return out;
            }
        };
        match ClientMessage::decode(line) {
            Ok(message) => self.dispatch(conn, message, &mut out),
            // Never answer an `error` with an `error`.
            Err(e) if e.message_type.as_deref() == Some("error") => {}
            Err(e) if e.kind == DecodeErrorKind::UnsupportedVersion => {
                out.error(
                    conn,
                    ErrorCode::UnsupportedVersion,
                    e.detail,
                    e.session_id,
                    e.request_id,
                    false,
                );
                self.forget_conn(conn, &mut out);
                out.disconnect.push(conn);
            }
            Err(e) => out.error(
                conn,
                ErrorCode::InvalidMessage,
                e.detail,
                e.session_id,
                e.request_id,
                true,
            ),
        }
        out
    }

    /// Sends pings, drops silent clients, and runs pending asynchronous
    /// conversion updates (Zenz). Call it at [`Self::next_wakeup`].
    pub fn poll(&mut self, now: Instant) -> Output {
        let mut out = Output::default();
        let ts_ms = now.saturating_duration_since(self.epoch).as_millis() as u64;
        let mut ids: Vec<ConnId> = self.conns.keys().copied().collect();
        ids.sort_unstable();
        for id in ids {
            let Some(c) = self.conns.get_mut(&id) else {
                continue;
            };
            let silent = now.saturating_duration_since(c.last_seen);
            if silent >= self.config.peer_timeout {
                self.forget_conn(id, &mut out);
                out.disconnect.push(id);
            } else if silent >= self.config.ping_interval && !c.ping_sent {
                c.ping_sent = true;
                out.send(id, ServerMessage::Ping(Ping { ts_ms }));
            }
        }
        if let Some(h) = self.active.as_ref().and_then(|a| a.engine)
            && self.engine.next_async_delay(h).is_some()
            && let Ok(Some(state)) = self.engine.poll_async(h)
        {
            self.apply_state(state, &mut out);
        }
        out
    }

    /// Returns the earliest deadline for [`Self::poll`], skipping peer and
    /// engine deadlines beyond the range of [`Instant`]. Returns `None` if
    /// no representable deadline remains.
    pub fn next_wakeup(&self, now: Instant) -> Option<Instant> {
        let conns = self.conns.values().filter_map(|c| {
            let delay = if c.ping_sent {
                self.config.peer_timeout
            } else {
                self.config.ping_interval.min(self.config.peer_timeout)
            };
            c.last_seen.checked_add(delay)
        });
        let engine = self
            .active
            .as_ref()
            .and_then(|a| a.engine)
            .and_then(|h| self.engine.next_async_delay(h))
            .and_then(|d| now.checked_add(d));
        conns.chain(engine).min()
    }

    /// Releases the active session and all drafts, then disconnects every client.
    pub fn shutdown(&mut self) -> Output {
        let mut out = Output::default();
        self.finish_session(CloseReason::UserDismissed, true, false, &mut out);
        for draft in std::mem::take(&mut self.drafts).into_values() {
            self.discard_engine_session(draft.engine);
        }
        let mut ids: Vec<ConnId> = self.conns.keys().copied().collect();
        ids.sort_unstable();
        for id in ids {
            self.forget_conn(id, &mut out);
            out.disconnect.push(id);
        }
        out
    }

    fn forget_conn(&mut self, conn: ConnId, out: &mut Output) {
        if self.conns.remove(&conn).is_none() {
            return;
        }
        if self.active.as_ref().is_some_and(|a| a.conn == conn) {
            self.end_session(CloseReason::ClientClosed, false, out);
        }
    }

    // ----- client messages ---------------------------------------------

    fn dispatch(&mut self, conn: ConnId, message: ClientMessage, out: &mut Output) {
        let handshaken = self
            .conns
            .get(&conn)
            .is_some_and(|c| c.client_name.is_some());
        match message {
            ClientMessage::Ping(p) => out.send(conn, ServerMessage::Pong(p)),
            ClientMessage::Pong(_) | ClientMessage::Error(_) => {}
            ClientMessage::Hello(h) => self.on_hello(conn, h, out),
            other if !handshaken => {
                let message_type = other.type_name();
                let (session_id, request_id) = match other {
                    ClientMessage::OpenKeyboard(o) => (Some(o.session_id), o.request_id),
                    ClientMessage::CommitAck(a) => (Some(a.session_id), None),
                    ClientMessage::CloseKeyboard(c) => (Some(c.session_id), None),
                    _ => (None, None),
                };
                out.error(
                    conn,
                    ErrorCode::HandshakeRequired,
                    format!("send hello before {message_type}"),
                    session_id,
                    request_id,
                    true,
                );
            }
            ClientMessage::OpenKeyboard(o) => self.on_open(conn, o, out),
            ClientMessage::CommitAck(a) => self.on_ack(conn, a, out),
            ClientMessage::CloseKeyboard(c) => self.on_close(conn, c, out),
        }
    }

    fn on_hello(&mut self, conn: ConnId, hello: Hello, out: &mut Output) {
        let invalid = |out: &mut Output, m: &str| {
            out.error(conn, ErrorCode::InvalidMessage, m, None, None, true);
        };
        let Some(c) = self.conns.get_mut(&conn) else {
            return;
        };
        if c.client_name.is_some() {
            return invalid(out, "hello was already received on this connection");
        }
        if hello.client_name.is_empty() || hello.client_name.chars().count() > MAX_ID_CHARS {
            return invalid(out, "client_name must have 1 to 128 characters");
        }
        if hello
            .client_version
            .as_ref()
            .is_some_and(|v| v.chars().count() > MAX_LABEL_CHARS)
        {
            return invalid(out, "client_version is longer than 256 characters");
        }
        c.client_name = Some(hello.client_name);
        let caps = self.engine.capabilities();
        let mut capabilities: Vec<String> = ["composition_update", "edit_mode", "submit_field"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        if caps.kana_kanji {
            capabilities.push("kana_kanji".to_owned());
        }
        if caps.zenz_rescoring {
            capabilities.push("zenz_rescoring".to_owned());
        }
        let engine_status = match self.engine.health() {
            EngineHealth::Ready => EngineStatus::Ready,
            EngineHealth::Stopped | EngineHealth::Starting => EngineStatus::Starting,
            EngineHealth::Degraded { .. } => EngineStatus::Degraded,
        };
        out.send(
            conn,
            ServerMessage::Welcome(Welcome {
                protocol_version: PROTOCOL_VERSION,
                server_version: self.config.server_version.clone(),
                engine_status,
                capabilities,
            }),
        );
    }

    fn on_open(&mut self, conn: ConnId, open: OpenKeyboard, out: &mut Output) {
        let session_id = open.session_id.clone();
        let request_id = open.request_id.clone();
        let reject = |out: &mut Output, m: String| {
            out.error(
                conn,
                ErrorCode::InvalidField,
                m,
                Some(session_id.clone()),
                request_id.clone(),
                true,
            );
        };
        if open.session_id.is_empty() || open.session_id.chars().count() > MAX_ID_CHARS {
            return reject(out, "session_id must have 1 to 128 characters".into());
        }
        if open
            .request_id
            .as_ref()
            .is_some_and(|r| r.chars().count() > MAX_ID_CHARS)
        {
            return reject(out, "request_id is longer than 128 characters".into());
        }
        if open.field_id.is_empty() || open.field_id.chars().count() > MAX_LABEL_CHARS {
            return reject(out, "field_id must have 1 to 256 characters".into());
        }
        if open
            .purpose
            .as_ref()
            .is_some_and(|p| p.chars().count() > MAX_LABEL_CHARS)
        {
            return reject(out, "purpose is longer than 256 characters".into());
        }
        if open.anchor_pose.is_some_and(|p| !p.is_valid()) {
            return reject(
                out,
                "anchor_pose requires finite components and a quaternion squared norm above 1e-12"
                    .into(),
            );
        }
        let field = match FieldText::new(&open.initial_text, open.cursor_pos, open.selection_end) {
            Ok(f) => f,
            Err(e) => return reject(out, e.to_string()),
        };
        let Some(client_name) = self.conns.get(&conn).and_then(|c| c.client_name.clone()) else {
            return;
        };

        if self.conns[&conn]
            .used_session_ids
            .contains(open.session_id.as_str())
        {
            return reject(out, "session_id already used on this connection".into());
        }
        self.end_session(CloseReason::Superseded, true, out);

        let password = open.field_hint == FieldHint::Password;
        let private = password || self.engine.is_private();
        let direct = is_direct(open.field_hint);
        let key = (client_name.clone(), open.field_id.clone());
        let draft = if password {
            // A password field never keeps a draft; drop one left from
            // before the field became a password field.
            if let Some(d) = self.drafts.remove(&key) {
                self.discard_engine_session(d.engine);
            }
            None
        } else if private {
            // Manual private mode never restores a composition or shows
            // waiting text. Drop any composition; keep earlier non-private
            // undelivered text parked until the field opens non-privately.
            if let Some(mut d) = self.drafts.remove(&key) {
                self.discard_engine_session(d.engine.take());
                d.state = ConversionState::default();
                if !d.is_empty() {
                    self.park(key.clone(), d);
                }
            }
            None
        } else if direct {
            // A direct field has no composition; keep only the
            // undelivered texts of an older draft.
            self.drafts.remove(&key).map(|mut d| {
                self.discard_engine_session(d.engine.take());
                d.state = ConversionState::default();
                d
            })
        } else {
            self.drafts.remove(&key)
        };
        let (draft_engine, state, undelivered) = match draft {
            Some(d) => (d.engine, d.state, d.undelivered),
            None => (None, ConversionState::default(), Vec::new()),
        };
        let engine = if direct {
            None
        } else if let Some(h) = draft_engine {
            Some(h)
        } else {
            match self.engine.create_session() {
                Ok(h) => Some(h),
                Err(e) => {
                    if !undelivered.is_empty() {
                        self.park(
                            key,
                            Draft {
                                engine: None,
                                state: ConversionState::default(),
                                undelivered,
                                last_used: 0,
                            },
                        );
                    }
                    out.error(
                        conn,
                        ErrorCode::EngineUnavailable,
                        format!("conversion session could not be created: {e}"),
                        Some(open.session_id),
                        open.request_id,
                        true,
                    );
                    return;
                }
            }
        };
        let n = self.config.context_chars;
        let preceding_text = if private {
            String::new()
        } else {
            field.preceding(n)
        };
        if let Some(h) = engine {
            // Only fields with conversion (never password, ascii_only, or
            // url) reach this point. The field kind goes to the layer above
            // the conversion backend (`ascii_preferred` prefers English).
            let _ = self.engine.set_field_hint(h, open.field_hint.into());
            if !private {
                let _ = self
                    .engine
                    .set_context(h, &preceding_text, &field.following(n));
            }
        }
        let info = SessionInfo {
            opening: FieldOpening::default(),
            session_id: open.session_id.clone(),
            field_id: open.field_id,
            client_name,
            field_hint: open.field_hint,
            purpose: open.purpose,
            max_length: open.max_length,
            anchor_pose: open.anchor_pose,
            preceding_text,
            retry_revision: RetryRevision::default(),
            undelivered: undelivered.iter().map(|u| u.text.clone()).collect(),
        };
        let restored = !state.is_idle();
        let origin: Arc<str> = Arc::from(open.session_id.as_str());
        self.conns
            .get_mut(&conn)
            .expect("connected client")
            .used_session_ids
            .insert(origin.clone());
        self.active = Some(Active {
            conn,
            origin,
            info: info.clone(),
            field,
            field_stale: false,
            last_field_ack: 0,
            last_textless_edit: 0,
            engine,
            private_used: private,
            state: state.clone(),
            sent: empty_composition(&open.session_id),
            next_commit: 1,
            pending: Vec::new(),
            undelivered,
        });
        out.send(
            conn,
            ServerMessage::KeyboardOpened(KeyboardOpened {
                session_id: open.session_id,
                request_id: open.request_id,
            }),
        );
        out.events.push(HostEvent::Opened(info));
        if restored {
            self.send_composition_if_changed(out);
            out.events.push(HostEvent::State(state));
        }
    }

    fn on_ack(&mut self, conn: ConnId, ack: CommitAck, out: &mut Output) {
        let n = self.config.context_chars;
        let private_now = self.engine.is_private();
        if let Some(a) = self.active.as_mut()
            && a.conn == conn
            && a.info.session_id == ack.session_id
        {
            let Some(pos) = a.pending.iter().position(|p| p.commit_id == ack.commit_id) else {
                out.error(
                    conn,
                    ErrorCode::UnknownCommit,
                    format!(
                        "commit {} is not waiting for acknowledgement",
                        ack.commit_id
                    ),
                    Some(ack.session_id),
                    None,
                    true,
                );
                return;
            };
            let p = a.pending.remove(pos);
            let before = a.info.preceding_text.clone();
            if private_now {
                a.info.preceding_text.clear();
            }
            // Submitting a field sends an empty insertion. An empty replacement
            // still edits the field (for example deleting its last character).
            if ack.accepted
                && ack.updated_text.is_none()
                && (p.mode != EditMode::InsertAtCursor || !p.text.is_empty())
            {
                a.last_textless_edit = a.last_textless_edit.max(ack.commit_id);
            }
            if ack.commit_id > a.last_field_ack && (ack.updated_text.is_some() || !ack.accepted) {
                a.last_field_ack = ack.commit_id;
                let later_commits = &a.pending[pos..];
                let snapshot = ack
                    .updated_text
                    .as_ref()
                    .filter(|_| ack.commit_id > a.last_textless_edit);
                match snapshot {
                    None => {
                        a.field_stale = true;
                        a.info.preceding_text.clear();
                    }
                    Some(text)
                        if later_commits
                            .iter()
                            .all(|later| later.mode == EditMode::InsertAtCursor) =>
                    {
                        a.field.replace(text, ack.updated_cursor_pos);
                        for later in later_commits {
                            a.field.insert(&later.text);
                        }
                        a.field_stale = false;
                        a.sync_preceding_text(n, private_now);
                    }
                    // A pending replacement supersedes this snapshot.
                    Some(_) => {}
                }
            }
            if a.info.preceding_text != before {
                out.events.push(HostEvent::ContextUpdated {
                    preceding_text: a.info.preceding_text.clone(),
                });
            }
            if !ack.accepted
                && !a.is_password()
                && !p.private
                && p.mode != EditMode::ReplaceAll
                && !p.text.is_empty()
            {
                // Restored entries belong to earlier sessions. Commit IDs restart at one.
                let index = a
                    .undelivered
                    .partition_point(|u| u.restored || u.commit_id < p.commit_id);
                a.undelivered.insert(
                    index,
                    Undelivered {
                        origin: a.origin.clone(),
                        commit_id: p.commit_id,
                        text: p.text.clone(),
                        restored: false,
                        refused: true,
                    },
                );
                a.sync_undelivered();
                out.events.push(HostEvent::CommitRefused {
                    revision: a.info.retry_revision.clone(),
                    index,
                    text: p.text,
                });
            }
            if !a.suppresses_context(private_now)
                && let Some(h) = a.engine
            {
                let _ = self
                    .engine
                    .set_context(h, &a.engine_preceding(n), &a.field.following(n));
            }
            return;
        }

        // A commit of a session that already ended, kept in a draft.
        if let Some(connection) = self.conns.get(&conn)
            && let Some(client) = &connection.client_name
            && let Some(origin) = connection.used_session_ids.get(ack.session_id.as_str())
        {
            if let Some(a) = self.active.as_mut()
                && &a.info.client_name == client
                && let Some(index) = resolve_late_ack(&mut a.undelivered, origin, &ack)
            {
                if ack.accepted {
                    a.sync_undelivered();
                    out.events.push(HostEvent::RestoredCommitAccepted {
                        index,
                        revision: a.info.retry_revision.clone(),
                    });
                }
                return;
            }
            let mut found: Option<DraftKey> = None;
            for (key, draft) in self.drafts.iter_mut().filter(|(k, _)| &k.0 == client) {
                if resolve_late_ack(&mut draft.undelivered, origin, &ack).is_some() {
                    found = Some(key.clone());
                    break;
                }
            }
            if let Some(key) = found {
                if self.drafts.get(&key).is_some_and(Draft::is_empty) {
                    self.drafts.remove(&key);
                }
                return;
            }
        }
        if self.recently_closed(conn, &ack.session_id) {
            return;
        }
        out.error(
            conn,
            ErrorCode::UnknownSession,
            format!("session {} is not open on this connection", ack.session_id),
            Some(ack.session_id),
            None,
            true,
        );
    }

    fn on_close(&mut self, conn: ConnId, close: CloseKeyboard, out: &mut Output) {
        if self
            .active
            .as_ref()
            .is_some_and(|a| a.conn == conn && a.info.session_id == close.session_id)
        {
            self.end_session(CloseReason::ClientClosed, true, out);
        } else if !self.recently_closed(conn, &close.session_id) {
            out.error(
                conn,
                ErrorCode::UnknownSession,
                format!(
                    "session {} is not open on this connection",
                    close.session_id
                ),
                Some(close.session_id),
                None,
                true,
            );
        }
    }

    fn recently_closed(&self, conn: ConnId, session_id: &str) -> bool {
        self.conns
            .get(&conn)
            .is_some_and(|c| c.recently_closed.iter().any(|s| s == session_id))
    }

    // ----- overlay input -----------------------------------------------

    pub(crate) fn insert_literal(&mut self, text: &str) -> Output {
        let mut out = Output::default();
        // A preceding key can reach the server before its composition reaches the overlay.
        if self.active.as_ref().is_some_and(|a| {
            a.state.is_idle()
                && a.info.undelivered.is_empty()
                && !matches!(
                    a.info.field_hint,
                    FieldHint::Password | FieldHint::AsciiOnly
                )
        }) && !text.is_empty()
            && !text
                .chars()
                .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        {
            self.commit_text(text, &mut out);
        }
        out
    }

    /// One key pressed on the keyboard overlay.
    pub fn key(&mut self, key: KeyStroke) -> Output {
        let mut out = Output::default();
        let Some(a) = self.active.as_ref() else {
            out.events.push(HostEvent::KeyUnhandled(key));
            return out;
        };
        let Some(h) = a.engine else {
            self.direct_key(key, &mut out);
            return out;
        };
        match self.engine.send_key(h, key) {
            Ok(state) => {
                let consumed = state.consumed;
                self.apply_state(state, &mut out);
                if !consumed {
                    self.unconsumed_key(key, &mut out);
                }
            }
            Err(_) => out.events.push(HostEvent::KeyUnhandled(key)),
        }
        out
    }

    /// An explicit conversion action from the overlay (candidate selection,
    /// segment moves, ...). Ignored in password fields.
    pub fn action(&mut self, action: EngineAction) -> Output {
        let mut out = Output::default();
        if let Some(h) = self.active.as_ref().and_then(|a| a.engine)
            && let Ok(state) = self.engine.send_action(h, action)
        {
            self.apply_state(state, &mut out);
        }
        out
    }

    /// The overlay's send key submits the field only after any pending
    /// composition has been fully committed.
    pub fn submit(&mut self) -> Output {
        let mut out = Output::default();
        let Some(a) = self.active.as_ref() else {
            return out;
        };
        if let Some(h) = a.engine
            && !a.state.is_idle()
        {
            let Ok(state) = self.engine.send_action(h, EngineAction::Submit) else {
                return out;
            };
            if state.committed.as_ref().is_none_or(String::is_empty) {
                return out;
            }
            let complete = state.is_idle();
            self.apply_state(state, &mut out);
            if !complete {
                return out;
            }
        }
        self.submit_field(&mut out);
        out
    }

    /// The overlay's close button: the session ends (`user_dismissed`) and
    /// the draft is kept.
    pub fn dismiss(&mut self) -> Output {
        let mut out = Output::default();
        self.end_session(CloseReason::UserDismissed, true, &mut out);
        out
    }

    /// The overlay's cancel action: the session ends (`cancelled`) and the
    /// draft is discarded.
    pub fn cancel(&mut self) -> Output {
        let mut out = Output::default();
        self.end_session(CloseReason::Cancelled, true, &mut out);
        out
    }

    /// The overlay's `Clear` action: discards the composition and the
    /// undelivered texts; the session stays open.
    pub fn clear(&mut self) -> Output {
        let mut out = Output::default();
        let Some(a) = self.active.as_mut() else {
            return out;
        };
        a.undelivered.clear();
        a.sync_undelivered();
        if let Some(h) = a.engine
            && let Ok(state) = self.engine.revert(h)
        {
            self.apply_state(state, &mut out);
        }
        out
    }

    /// Sends the undelivered texts of the open field again, as new commits.
    pub fn resend_undelivered(&mut self) -> Output {
        let mut out = Output::default();
        let Some(a) = self.active.as_mut() else {
            return out;
        };
        let texts: Vec<String> = a.undelivered.drain(..).map(|u| u.text).collect();
        a.sync_undelivered();
        for text in texts {
            self.commit_text(&text, &mut out);
        }
        out
    }

    /// Discards the undelivered texts of the open field. The composition
    /// and the session stay.
    pub fn discard_undelivered(&mut self) -> Output {
        if let Some(a) = self.active.as_mut() {
            a.undelivered.clear();
            a.sync_undelivered();
        }
        Output::default()
    }

    /// A key in a direct field (`password`, `ascii_only`, `url`): typed as
    /// it is, without the conversion engine. Password and `ascii_only`
    /// fields take printable ASCII only.
    fn direct_key(&mut self, key: KeyStroke, out: &mut Output) {
        if key.modifiers.ctrl || key.modifiers.alt {
            out.events.push(HostEvent::KeyUnhandled(key));
            return;
        }
        let any_char = self
            .active
            .as_ref()
            .is_some_and(|a| a.info.field_hint == FieldHint::Url);
        match key.key {
            Key::Char(c) if c.is_ascii_graphic() || c == ' ' || (any_char && !c.is_control()) => {
                self.commit_text(c.encode_utf8(&mut [0u8; 4]), out);
            }
            Key::Space => self.commit_text(" ", out),
            Key::Enter => self.submit_field(out),
            Key::Backspace => self.delete(false, key, out),
            Key::Delete => self.delete(true, key, out),
            _ => out.events.push(HostEvent::KeyUnhandled(key)),
        }
    }

    /// A key the conversion engine left unused (no composition).
    fn unconsumed_key(&mut self, key: KeyStroke, out: &mut Output) {
        if key.modifiers.ctrl || key.modifiers.alt {
            out.events.push(HostEvent::KeyUnhandled(key));
            return;
        }
        let multiline = self
            .active
            .as_ref()
            .is_some_and(|a| a.info.field_hint == FieldHint::Multiline);
        match key.key {
            Key::Enter if multiline => self.commit_text("\n", out),
            Key::Enter => self.submit_field(out),
            Key::Backspace => self.delete(false, key, out),
            Key::Delete => self.delete(true, key, out),
            Key::Space => self.commit_text(" ", out),
            // Never drop a printable key the engine did not take.
            Key::Char(c) if !c.is_control() => {
                self.commit_text(c.encode_utf8(&mut [0u8; 4]), out);
            }
            _ => out.events.push(HostEvent::KeyUnhandled(key)),
        }
    }

    fn delete(&mut self, forward: bool, key: KeyStroke, out: &mut Output) {
        let Some(a) = self.active.as_mut() else {
            return;
        };
        if a.field_stale {
            out.events.push(HostEvent::KeyUnhandled(key));
            return;
        }
        let changed = if forward {
            a.field.delete_forward()
        } else {
            a.field.backspace()
        };
        if changed {
            let text = a.field.text();
            let cursor = a.field.cursor() as u32;
            self.push_commit(text, EditMode::ReplaceAll, false, Some(cursor), out);
        }
    }

    fn submit_field(&mut self, out: &mut Output) {
        if self.active.is_none() {
            return;
        }
        self.push_commit(String::new(), EditMode::InsertAtCursor, true, None, out);
        if self.config.close_on_submit {
            self.end_session(CloseReason::Submitted, true, out);
        }
    }

    // ----- engine state and commits ------------------------------------

    fn apply_state(&mut self, state: ConversionState, out: &mut Output) {
        if let Some(text) = state.committed.as_deref()
            && !text.is_empty()
        {
            self.commit_text(text, out);
        }
        let Some(a) = self.active.as_mut() else {
            return;
        };
        a.state = ConversionState {
            committed: None,
            ..state.clone()
        };
        self.send_composition_if_changed(out);
        out.events.push(HostEvent::State(state));
    }

    /// Inserts `text` at the client's cursor (or over its selection).
    fn commit_text(&mut self, text: &str, out: &mut Output) {
        let Some(a) = self.active.as_mut() else {
            return;
        };
        let mode = a.field.insert(text);
        self.push_commit(text.to_owned(), mode, false, None, out);
    }

    fn push_commit(
        &mut self,
        text: String,
        mode: EditMode,
        submit_field: bool,
        cursor_pos: Option<u32>,
        out: &mut Output,
    ) {
        let n = self.config.context_chars;
        let private_now = self.engine.is_private();
        let Some(a) = self.active.as_mut() else {
            return;
        };
        let private = a.is_password() || private_now;
        if private {
            a.private_used = true;
        }
        let commit_id = a.next_commit;
        a.next_commit += 1;
        a.pending.push(Pending {
            commit_id,
            text: text.clone(),
            mode,
            private,
        });
        out.send(
            a.conn,
            ServerMessage::Commit(Commit {
                session_id: a.info.session_id.clone(),
                commit_id,
                text: text.clone(),
                edit_mode: mode,
                submit_field,
                cursor_pos,
            }),
        );
        a.sync_preceding_text(n, private_now);
        out.events.push(HostEvent::Committed {
            text,
            submit_field,
            preceding_text: a.info.preceding_text.clone(),
        });
        if !a.suppresses_context(private_now)
            && let Some(h) = a.engine
        {
            let _ = self
                .engine
                .set_context(h, &a.engine_preceding(n), &a.field.following(n));
        }
    }

    fn send_composition_if_changed(&mut self, out: &mut Output) {
        let Some(a) = self.active.as_mut() else {
            return;
        };
        if a.is_direct() {
            return;
        }
        let update = composition(&a.info.session_id, &a.state);
        if update != a.sent {
            out.send(a.conn, ServerMessage::CompositionUpdate(update.clone()));
            a.sent = update;
        }
    }

    // ----- session end and drafts --------------------------------------

    /// Ends the open session, if any. `notify` sends `keyboard_closed` to
    /// its client (not done when the client is gone).
    fn end_session(&mut self, reason: CloseReason, notify: bool, out: &mut Output) {
        self.finish_session(reason, notify, self.config.max_drafts > 0, out);
    }

    fn finish_session(
        &mut self,
        reason: CloseReason,
        notify: bool,
        allow_draft: bool,
        out: &mut Output,
    ) {
        let Some(mut a) = self.active.take() else {
            return;
        };
        let key = (a.info.client_name.clone(), a.info.field_id.clone());
        let private_now = self.engine.is_private();
        let has_draft = if a.is_password() || reason == CloseReason::Cancelled {
            if let Some(h) = a.engine {
                let _ = self.engine.revert(h);
            }
            self.discard_engine_session(a.engine);
            if let Some(d) = self.drafts.remove(&key) {
                self.discard_engine_session(d.engine);
            }
            false
        } else if !allow_draft {
            self.discard_engine_session(a.engine);
            false
        } else {
            for p in a.pending.drain(..) {
                if !p.private && p.mode != EditMode::ReplaceAll && !p.text.is_empty() {
                    a.undelivered.push(Undelivered {
                        origin: a.origin.clone(),
                        commit_id: p.commit_id,
                        text: p.text,
                        restored: false,
                        refused: false,
                    });
                }
            }
            let first_new = a.undelivered.partition_point(|u| u.restored);
            let new_entries = &mut a.undelivered[first_new..];
            new_entries.sort_unstable_by_key(|u| u.commit_id);
            for entry in new_entries {
                entry.restored = true;
            }
            let (engine, state) = if a.state.is_idle() || private_now {
                self.discard_engine_session(a.engine);
                (None, ConversionState::default())
            } else {
                (a.engine, a.state)
            };
            let draft = Draft {
                engine,
                state,
                undelivered: a.undelivered,
                last_used: 0,
            };
            let keep = !draft.is_empty();
            if keep {
                self.park(key.clone(), draft);
            }
            keep || self.drafts.contains_key(&key)
        };
        if notify && self.conns.contains_key(&a.conn) {
            out.send(
                a.conn,
                ServerMessage::KeyboardClosed(KeyboardClosed {
                    session_id: a.info.session_id.clone(),
                    reason,
                    has_draft,
                }),
            );
        }
        if let Some(c) = self.conns.get_mut(&a.conn) {
            c.remember_closed(a.info.session_id.clone());
        }
        out.events.push(HostEvent::Closed {
            session_id: a.info.session_id,
            reason,
            has_draft,
        });
    }

    fn park(&mut self, key: DraftKey, mut draft: Draft) {
        self.draft_clock += 1;
        draft.last_used = self.draft_clock;
        if let Some(mut old) = self.drafts.remove(&key) {
            self.discard_engine_session(old.engine);
            if !old.undelivered.is_empty() {
                old.undelivered.extend(draft.undelivered);
                draft.undelivered = old.undelivered;
            }
        }
        self.drafts.insert(key, draft);
        while self.drafts.len() > self.config.max_drafts {
            let oldest = self
                .drafts
                .iter()
                .min_by_key(|(_, d)| d.last_used)
                .map(|(k, _)| k.clone());
            if let Some(k) = oldest
                && let Some(d) = self.drafts.remove(&k)
            {
                self.discard_engine_session(d.engine);
            }
        }
    }

    fn discard_engine_session(&mut self, session: Option<SessionHandle>) {
        if let Some(h) = session {
            let _ = self.engine.delete_session(h);
        }
    }
}

/// Fields whose keys are typed as they are, without conversion (Issue #8).
/// The set is defined once, on the conversion boundary's field kind.
fn is_direct(hint: FieldHint) -> bool {
    trimasel_conversion::FieldHint::from(hint).is_direct()
}

fn empty_composition(session_id: &str) -> CompositionUpdate {
    CompositionUpdate {
        session_id: session_id.to_owned(),
        preedit: String::new(),
        segments: Vec::new(),
        active_segment: None,
        cursor: 0,
    }
}

/// The `composition_update` for a conversion state.
fn composition(session_id: &str, state: &ConversionState) -> CompositionUpdate {
    use trimasel_conversion::SegmentStyle as Engine;
    CompositionUpdate {
        session_id: session_id.to_owned(),
        preedit: state.preedit.text(),
        segments: state
            .preedit
            .segments
            .iter()
            .map(|s| Segment {
                text: s.text.clone(),
                style: match s.style {
                    Engine::Plain => SegmentStyle::Plain,
                    Engine::Underline => SegmentStyle::Underline,
                    Engine::Highlight => SegmentStyle::Highlight,
                },
            })
            .collect(),
        active_segment: state.preedit.focused_segment().map(|i| i as u32),
        cursor: state.preedit.cursor as u32,
    }
}
