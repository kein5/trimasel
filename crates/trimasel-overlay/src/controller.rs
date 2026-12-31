//! The keyboard controller: turns activated keys into calls across the
//! `ConversionEngine` boundary and keeps what the canvas shows.
//!
//! No conversion logic lives here. Keys become [`KeyStroke`]s or
//! [`EngineAction`]s, and the engine's [`ConversionState`] is mapped to the
//! view model.
//!
//! Text goes one of two ways:
//!
//! - **Generic mode**: the controller owns a conversion session. Committed
//!   text and keys the engine does not use (for example `Enter` with no
//!   composition) go to the [`OutputSink`], which types them into the
//!   focused window. Text the window refuses is kept and a notice offers to
//!   send it again.
//! - **ASTAROT mode**: while an application has a field open over the local
//!   protocol, keys go to the protocol server ([`HostHandle`]), which owns
//!   that field's conversion session and sends the text to the
//!   application. The controller shows what the server reports
//!   ([`HostEvent`]).
//!
//! The menu and its screens ([`crate::menu`]) are also handled here.

use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use trimasel_conversion::{
    AsciiFallbackEngine, CandidateList, ConversionEngine, ConversionState, EngineAction,
    EngineError, EngineHealth, EngineResult, Key, KeyStroke, SegmentStyle, SessionHandle,
};
use trimasel_modeless::{ModelessControl, TokenLanguage};
use trimasel_protocol::message::FieldHint;
use trimasel_protocol::{HostCommand, HostEvent, HostHandle, SessionInfo};
use trimasel_ui::kana::{KanaLayout, KanaPage};
use trimasel_ui::{
    CandidateView, DeliveryMode, EngineStatus, KeyKind, KeyboardView, Layer, Layout, PreviewView,
    SegmentLook, SegmentView, ShiftState, Target, WordSide,
};

use crate::menu::{DeliveryProblem, Menu, MenuRequest, MenuServices, delivery_panel};
use crate::phrases::{self, Destination, Phrases};
use crate::settings::UiLanguage;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RetryNotice {
    Review((u64, usize)),
    // A generic retry can only shorten the waiting suffix. Keep private text out of the snapshot.
    Blocked(usize),
    Refused(trimasel_protocol::server::RetryRevision),
}

/// Why committed text or a key did not reach the focused window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeliveryError {
    /// The window did not take the input (on Windows: an application that
    /// runs as administrator, a secure desktop, or blocked input).
    /// `undelivered` holds the untyped suffix of committed text or a
    /// forwarded printable character. It is empty for control keys.
    Blocked { undelivered: String },
}

/// Where committed text and unused keys go in Generic mode.
/// [`crate::EmitterSink`] types them into the focused window.
pub trait OutputSink {
    fn focus_token(&self) -> Option<trimasel_platform::FocusToken> {
        None
    }

    /// A changed focus cancels the confirmation, even if the new control accepts text.
    fn commit_phrase(
        &mut self,
        target: trimasel_platform::FocusToken,
        text: &str,
    ) -> Option<Result<(), DeliveryError>> {
        (self.focus_token() == Some(target)).then(|| self.commit_text(text))
    }

    /// Text committed by the engine.
    fn commit_text(&mut self, text: &str) -> Result<(), DeliveryError>;
    /// A key the engine did not use, such as `Enter` with no composition.
    fn forward_key(&mut self, key: KeyStroke) -> Result<(), DeliveryError>;
}

/// One recorded sink call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SinkEvent {
    Text(String),
    Key(KeyStroke),
}

/// How a [`RecordingSink`] answers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SinkMode {
    /// Everything arrives.
    #[default]
    Deliver,
    /// Nothing arrives.
    Block,
    /// Of the next text only this many characters arrive; after that
    /// nothing does.
    BlockAfter(usize),
}

/// Records what arrived and can stand in for a window that refuses input
/// (tests).
#[derive(Debug, Default)]
pub struct RecordingSink {
    pub events: Arc<Mutex<Vec<SinkEvent>>>,
    mode: Arc<Mutex<SinkMode>>,
}

impl RecordingSink {
    pub fn new() -> Self {
        Self::default()
    }

    /// A handle to read the events after the sink moved into a controller.
    pub fn handle(&self) -> Arc<Mutex<Vec<SinkEvent>>> {
        self.events.clone()
    }

    /// A handle to change how the sink answers.
    pub fn mode(&self) -> Arc<Mutex<SinkMode>> {
        self.mode.clone()
    }

    fn record(&self, event: SinkEvent) {
        if let Ok(mut e) = self.events.lock() {
            e.push(event);
        }
    }
}

impl OutputSink for RecordingSink {
    fn focus_token(&self) -> Option<trimasel_platform::FocusToken> {
        Some(trimasel_platform::FocusToken(1, 1))
    }

    fn commit_text(&mut self, text: &str) -> Result<(), DeliveryError> {
        let mut mode = self.mode.lock().unwrap_or_else(|e| e.into_inner());
        let arrived = match *mode {
            SinkMode::Deliver => text.len(),
            SinkMode::Block => 0,
            SinkMode::BlockAfter(n) => {
                *mode = SinkMode::Block;
                text.char_indices().nth(n).map_or(text.len(), |(i, _)| i)
            }
        };
        drop(mode);
        if arrived > 0 {
            self.record(SinkEvent::Text(text[..arrived].to_owned()));
        }
        if arrived < text.len() {
            return Err(DeliveryError::Blocked {
                undelivered: text[arrived..].to_owned(),
            });
        }
        Ok(())
    }

    fn forward_key(&mut self, key: KeyStroke) -> Result<(), DeliveryError> {
        let mode = *self.mode.lock().unwrap_or_else(|e| e.into_inner());
        if mode != SinkMode::Deliver {
            return Err(DeliveryError::Blocked {
                undelivered: match key.key {
                    Key::Char(c) => c.to_string(),
                    Key::Space => " ".to_owned(),
                    _ => String::new(),
                },
            });
        }
        self.record(SinkEvent::Key(key));
        Ok(())
    }
}

/// Requests for the overlay application.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppCommand {
    SaveConversion(crate::ConversionPreferences),
    Close,
    Recenter,
    CyclePlacement,
    /// An application opened a field: show the keyboard.
    Show,
    /// That field was closed: hide the keyboard if it was shown for it.
    Hide,
    /// Quit TRIMASEL (saved data was erased).
    Exit,
}

enum PendingEngine {
    Starting,
    Ready(Box<dyn ConversionEngine>),
    Cancelled,
    Failed,
}

struct PendingStart {
    slot: Arc<Mutex<PendingEngine>>,
    delivered: bool,
}

impl PendingStart {
    fn deliver(mut self, mut engine: Box<dyn ConversionEngine>) {
        self.delivered = true;
        {
            let mut guard = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
            if matches!(*guard, PendingEngine::Starting) {
                *guard = PendingEngine::Ready(engine);
                return;
            }
        }
        engine.stop();
    }
}

impl Drop for PendingStart {
    fn drop(&mut self) {
        if self.delivered {
            return;
        }
        let mut guard = self.slot.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(*guard, PendingEngine::Starting) {
            *guard = PendingEngine::Failed;
        }
    }
}

/// The conversion engine, possibly still starting on a background thread
/// (design Section 3.7: the keyboard opens immediately; keys typed during
/// warm-up are committed directly instead of being dropped).
pub struct EngineHost {
    engine: Box<dyn ConversionEngine>,
    pending: Option<Arc<Mutex<PendingEngine>>>,
}

impl std::fmt::Debug for EngineHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EngineHost")
            .field("flavor", &self.engine.flavor())
            .field("starting", &self.pending.is_some())
            .finish()
    }
}

impl EngineHost {
    /// An engine that is already started.
    pub fn ready(engine: Box<dyn ConversionEngine>) -> Self {
        Self {
            engine,
            pending: None,
        }
    }

    /// Starts `make()` on a background thread and uses direct ASCII input
    /// until it is ready. If the host is dropped before the started engine is
    /// swapped in, the started engine is stopped.
    pub fn start_in_background<F>(make: F) -> Self
    where
        F: FnOnce() -> Box<dyn ConversionEngine> + Send + 'static,
    {
        let slot = Arc::new(Mutex::new(PendingEngine::Starting));
        let start = PendingStart {
            slot: Arc::clone(&slot),
            delivered: false,
        };
        std::thread::Builder::new()
            .name("trimasel-engine-start".into())
            .spawn(move || {
                let mut engine = make();
                // ResilientEngine::start never fails; other engines report
                // their state through health().
                let _ = engine.start();
                start.deliver(engine);
            })
            .expect("spawn engine start thread");
        let mut fallback = AsciiFallbackEngine::new();
        let _ = fallback.start();
        Self {
            engine: Box::new(fallback),
            pending: Some(slot),
        }
    }

    /// `true` while the real engine is still starting.
    pub fn is_starting(&self) -> bool {
        self.pending.is_some()
    }

    /// Swaps in the started engine when it is ready. Returns `true` when
    /// the engine changed.
    fn poll_start(&mut self) -> bool {
        let Some(slot) = &self.pending else {
            return false;
        };
        let state = {
            let mut guard = slot.lock().unwrap_or_else(PoisonError::into_inner);
            if matches!(*guard, PendingEngine::Starting) {
                return false;
            }
            std::mem::replace(&mut *guard, PendingEngine::Cancelled)
        };
        self.pending = None;
        match state {
            PendingEngine::Ready(engine) => {
                self.engine.stop();
                self.engine = engine;
                true
            }
            // The start thread panicked; stay on direct input.
            PendingEngine::Failed | PendingEngine::Cancelled | PendingEngine::Starting => false,
        }
    }

    pub fn engine(&mut self) -> &mut dyn ConversionEngine {
        self.engine.as_mut()
    }

    fn status(&self) -> EngineStatus {
        if self.pending.is_some() {
            return EngineStatus::Starting;
        }
        match self.engine.health() {
            EngineHealth::Ready if self.engine.capabilities().kana_kanji => EngineStatus::Ready,
            EngineHealth::Starting | EngineHealth::Stopped => EngineStatus::Starting,
            EngineHealth::Ready | EngineHealth::Degraded { .. } => EngineStatus::Direct,
        }
    }
}

impl Drop for EngineHost {
    fn drop(&mut self) {
        let Some(slot) = self.pending.take() else {
            return;
        };
        let previous = {
            let mut guard = slot.lock().unwrap_or_else(PoisonError::into_inner);
            std::mem::replace(&mut *guard, PendingEngine::Cancelled)
        };
        if let PendingEngine::Ready(mut engine) = previous {
            engine.stop();
        }
    }
}

/// Longest time candidates stay frozen under a hovering laser.
pub const HOVER_LOCK_MAX: Duration = Duration::from_millis(1500);
/// Window for a double press of Shift (caps lock).
const SHIFT_DOUBLE_PRESS: Duration = Duration::from_millis(450);
#[test]
fn lost_session_clears_the_draft_and_allows_fresh_input() {
    use trimasel_conversion::{Candidate, CandidateId, PreeditSegment};

    for asynchronous in [false, true] {
        let mut controller = KeyboardController::new(
            EngineHost::ready(Box::new(AsciiFallbackEngine::new())),
            Box::new(RecordingSink::new()),
        );
        let now = Instant::now();
        controller.set_context("前");
        let session = controller.session().unwrap();
        controller.state.preedit.segments.push(PreeditSegment {
            text: "雨".into(),
            reading: None,
            style: SegmentStyle::Highlight,
        });
        controller.state.candidates = Some(CandidateList {
            candidates: vec![Candidate {
                id: CandidateId(1),
                text: "雨".into(),
                annotation: None,
            }],
            focused: Some(0),
            total: 1,
        });
        controller.on_close();
        controller.on_open();
        controller.activate(&Layout::standard(), Target::More, now);
        assert!(controller.view().grid_open && controller.view().draft_kept);
        controller.host.engine().delete_session(session).unwrap();
        if asynchronous {
            controller.async_due = Some(now);
            controller.poll(now, true);
        } else {
            controller.send_key(Key::Space.into(), now);
        }
        assert!(controller.last_error().is_some());
        let view = controller.view();
        assert!(view.preview.segments.is_empty() && view.candidates.is_empty());
        assert!(!view.grid_open && !view.draft_kept);
        controller.send_key(Key::Char('a').into(), now);
        assert_eq!(controller.view().preview.context, "前a");
        assert!(controller.last_error().is_none());
    }
}

/// Characters of text before the cursor kept as dimmed context.
const CONTEXT_CHARS: usize = 24;
/// A state report that arrives this soon after a key sent to the protocol
/// server counts as the answer to that key and is shown at once. Later
/// reports (asynchronous rescoring) respect the hover-lock.
const REMOTE_ANSWER: Duration = Duration::from_millis(1000);

/// The last `CONTEXT_CHARS` characters of the last line of `text`.
fn context_tail(text: &str) -> String {
    let line = text.rsplit(['\n', '\r']).next().unwrap_or(text);
    let n = line.chars().count();
    line.chars().skip(n.saturating_sub(CONTEXT_CHARS)).collect()
}

#[test]
fn preview_keeps_only_the_last_delivered_line() {
    let sink = RecordingSink::new();
    let mode = sink.mode();
    let mut controller = KeyboardController::new(
        EngineHost::ready(Box::new(AsciiFallbackEngine::new())),
        Box::new(sink),
    );
    controller.deliver("前");
    controller.deliver("行\r\n次\n末尾");
    assert_eq!(controller.view().preview.context, "末尾");

    *mode.lock().unwrap() = SinkMode::BlockAfter(1);
    controller.deliver("字\n未送信");
    assert_eq!(controller.view().preview.context, "末尾字");
    assert_eq!(controller.undelivered(), "\n未送信");
}

/// What the keyboard showed in Generic mode, set aside while an
/// application's field is open.
#[derive(Debug, Default)]
struct LocalView {
    kana: Option<KanaLayout>,
    state: ConversionState,
    shown: Option<CandidateList>,
    context: String,
    draft_kept: bool,
    problem: Option<DeliveryProblem>,
}

/// The field an application has open over the local protocol.
#[derive(Debug)]
struct RemoteSession {
    info: SessionInfo,
    local: LocalView,
    /// A key was sent; its answer is expected until this time.
    answer_due: Option<Instant>,
}

/// The connection to the local protocol server.
#[derive(Debug)]
struct Remote {
    handle: HostHandle,
    events: Receiver<HostEvent>,
    session: Option<RemoteSession>,
}

/// Keyboard state and the bridge to the conversion engine.
#[derive(Debug)]
pub struct KeyboardController {
    reviews: Option<crate::review::Reviews>,
    phrase_file: Option<std::path::PathBuf>,
    phrases: Option<Phrases>,
    host: EngineHost,
    session: Option<SessionHandle>,
    sink: SinkBox,
    astarot_input: Option<fn(&str) -> trimasel_protocol::astarot_input::Admission>,
    state: ConversionState,
    /// Candidates on screen; may lag behind `state` while frozen.
    shown: Option<CandidateList>,
    frozen_since: Option<Instant>,
    async_due: Option<Instant>,
    shift: ShiftState,
    shift_pressed_at: Option<Instant>,
    layer: Layer,
    kana: Option<KanaPage>,
    grid_open: bool,
    palette_open: bool,
    context: String,
    draft_kept: bool,
    delivery: DeliveryMode,
    last_error: Option<String>,
    /// Committed text the focused window did not take (Generic mode).
    undelivered: String,
    /// `true` when any part of [`Self::undelivered`] was typed in private mode,
    /// so it stays hidden even if private mode is turned off before retrying.
    undelivered_private: bool,
    /// The delivery notice on screen.
    problem: Option<DeliveryProblem>,
    pub(crate) menu: Menu,
    /// Switches of the no-mode-switch layer, when the engine has one.
    control: Option<ModelessControl>,
    remote: Option<Remote>,
    /// Requests raised outside [`KeyboardController::activate`].
    commands: Vec<AppCommand>,
}

#[test]
fn empty_candidates_close_the_grid_after_hover_lock() {
    use trimasel_conversion::{Candidate, CandidateId};

    let mut controller = KeyboardController::new(
        EngineHost::ready(Box::new(AsciiFallbackEngine::new())),
        Box::new(RecordingSink::new()),
    );
    let layout = Layout::standard();
    let now = Instant::now();
    controller.state.candidates = Some(CandidateList {
        candidates: vec![Candidate {
            id: CandidateId(1),
            text: "雨".into(),
            annotation: None,
        }],
        focused: Some(0),
        total: 1,
    });
    controller.poll(now, false);
    controller.activate(&layout, Target::More, now);
    assert!(controller.view().grid_open);

    controller.state.candidates = Some(CandidateList::default());
    controller.poll(now, true);
    assert!(controller.view().grid_open);
    let expired = now + HOVER_LOCK_MAX;
    controller.poll(expired, true);
    assert!(controller.view().candidates.is_empty());
    assert!(!controller.view().grid_open);
    controller.activate(&layout, Target::More, expired);
    assert!(!controller.view().grid_open);
}

struct SinkBox(Box<dyn OutputSink>);

impl std::fmt::Debug for SinkBox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OutputSink")
    }
}

impl KeyboardController {
    /// Attach the optional one-way review queue. Only Windows has a typing adapter.
    pub fn set_review_queue(&mut self, queue: Receiver<String>, can_insert: bool) {
        self.reviews = Some(crate::review::Reviews::new(queue, can_insert));
    }

    fn review_allowed(&self) -> bool {
        self.remote_field().is_none()
            && self.phrases.is_none()
            && !self.is_private()
            && !self.has_draft()
            && self.problem.is_none()
            && !self.menu.is_open()
    }

    fn visible_review(&self) -> Option<&crate::review::Reviews> {
        self.reviews
            .as_ref()
            .filter(|r| r.visible() && self.review_allowed())
    }

    pub fn new(host: EngineHost, sink: Box<dyn OutputSink>) -> Self {
        Self {
            host,
            session: None,
            sink: SinkBox(sink),
            astarot_input: None,
            state: ConversionState::default(),
            shown: None,
            frozen_since: None,
            async_due: None,
            shift: ShiftState::Off,
            shift_pressed_at: None,
            layer: Layer::Letters,
            kana: None,
            grid_open: false,
            palette_open: false,
            context: String::new(),
            draft_kept: false,
            delivery: DeliveryMode::Generic,
            last_error: None,
            undelivered: String::new(),
            undelivered_private: false,
            problem: None,
            reviews: None,
            phrase_file: None,
            phrases: None,
            menu: Menu::new(UiLanguage::default(), Layout::standard().panel_body.h),
            control: None,
            remote: None,
            commands: Vec::new(),
        }
    }

    /// Enable Protocol 2 only for fresh Generic conversion results.
    pub fn set_astarot_input(
        &mut self,
        send: fn(&str) -> trimasel_protocol::astarot_input::Admission,
    ) {
        self.astarot_input = Some(send);
    }

    /// Connects the switches of the no-mode-switch layer the engine runs
    /// behind (`trimasel_modeless::ModelessEngine::control`). Without them
    /// the menu's "type a password or secret" switch is disabled and the
    /// `英 / あ` key shows no state.
    pub fn set_modeless_control(&mut self, control: ModelessControl) {
        self.control = Some(control);
    }

    /// Connects the menu to the application (model folder, licenses, saved
    /// data).
    pub fn set_services(&mut self, services: Box<dyn MenuServices>) {
        self.menu.set_services(services);
    }

    /// Connects the local protocol server: `handle` takes the keyboard's
    /// keys while an application's field is open, and `events` reports
    /// what the server did (`trimasel_protocol::ServerRuntime`).
    pub fn attach_host(&mut self, handle: HostHandle, events: Receiver<HostEvent>) {
        self.remote = Some(Remote {
            handle,
            events,
            session: None,
        });
    }

    /// Sets the on-screen language and the size of a panel's text area.
    pub fn configure(&mut self, language: UiLanguage, layout: &Layout) {
        self.menu.configure(language, layout.panel_body.h);
    }

    /// The last engine state.
    pub fn state(&self) -> &ConversionState {
        &self.state
    }

    /// Requests raised since the last call (a field was opened or closed
    /// by an application).
    pub fn take_commands(&mut self) -> Vec<AppCommand> {
        std::mem::take(&mut self.commands)
    }

    /// `true` while a menu screen or a notice covers the keys.
    pub fn panel_open(&self) -> bool {
        self.problem.is_some()
            || self.menu.is_open()
            || self.visible_review().is_some()
            || self.phrases.is_some()
    }

    /// `true` for panel buttons that repeat while the trigger is held.
    pub fn repeats(&self, target: Target) -> bool {
        self.problem.is_none() && self.menu.repeats(target)
    }

    /// Committed text that has not reached the focused window yet.
    pub fn undelivered(&self) -> &str {
        &self.undelivered
    }

    fn remote_session(&self) -> Option<&RemoteSession> {
        self.remote.as_ref()?.session.as_ref()
    }

    /// The field an application has open, if any.
    pub fn remote_field(&self) -> Option<&SessionInfo> {
        self.remote_session().map(|s| &s.info)
    }

    pub(crate) fn confirmation(&self) -> Option<crate::menu::Confirmation> {
        self.menu.confirmation()
    }

    pub(crate) fn retry_notice(&self) -> Option<RetryNotice> {
        if let Some(review) = self.visible_review() {
            return Some(RetryNotice::Review(review.identity()));
        }
        Some(match self.problem? {
            DeliveryProblem::Blocked => RetryNotice::Blocked(self.undelivered.len()),
            DeliveryProblem::Refused => {
                RetryNotice::Refused(self.remote_field()?.retry_revision.clone())
            }
        })
    }

    /// The menu's "type a password or secret" switch.
    fn switch_on(&self) -> bool {
        self.control
            .as_ref()
            .is_some_and(ModelessControl::is_private)
    }

    /// `true` while keys are typed as they are and nothing is remembered:
    /// the switch is on, or the application's field is a password field.
    pub fn is_private(&self) -> bool {
        self.switch_on()
            || self
                .remote_session()
                .is_some_and(|s| s.info.field_hint == FieldHint::Password)
    }

    /// The last error reported by the engine, for logs.
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    pub fn engine_status(&self) -> EngineStatus {
        self.host.status()
    }

    /// `true` while there is uncommitted text.
    pub fn has_draft(&self) -> bool {
        !self.state.preedit.segments.is_empty()
    }

    /// Enable explicit, local phrases. Never seed them from the field or the history.
    pub fn set_phrase_file(&mut self, path: std::path::PathBuf) {
        self.phrases = None;
        self.phrase_file = Some(path);
    }

    pub(crate) fn phrase_screen(&self) -> Option<phrases::Screen> {
        self.phrases.as_ref().map(|p| p.screen)
    }

    fn phrases_allowed(&self) -> bool {
        self.phrase_file.is_some() && self.kana.is_none() && self.idle_for_shortcuts()
    }

    fn phrase_destination(&self) -> Option<Destination> {
        if !self.phrases_allowed() {
            return None;
        }
        if let Some(field) = self.remote_field() {
            Some(Destination::Field(field.opening.clone()))
        } else {
            self.sink.0.focus_token().map(Destination::Window)
        }
    }

    fn activate_phrase(&mut self, target: Target) {
        let Some(mut panel) = self.phrases.take() else {
            return;
        };
        if self.phrase_destination().as_ref() != Some(&panel.destination) {
            return;
        }
        let Some(path) = &self.phrase_file else {
            return;
        };
        match panel.activate(path, target) {
            phrases::Action::Stay => self.phrases = Some(panel),
            phrases::Action::Close => {}
            phrases::Action::Insert(text) => {
                // Reading the file again may have taken time. Recheck the destination.
                if self.phrase_destination().as_ref() != Some(&panel.destination) {
                    return;
                }
                match panel.destination {
                    Destination::Window(target) => {
                        if let Some(result) = self.sink.0.commit_phrase(target, &text) {
                            self.finish_delivery(&text, false, result);
                        }
                    }
                    Destination::Field(opening) => {
                        if let Some(remote) = &self.remote {
                            remote.handle.insert_phrase(opening, text);
                        }
                    }
                }
            }
        }
    }

    fn can_toggle_kana(&self) -> bool {
        self.phrases.is_none() && self.idle_for_shortcuts()
    }

    // An open phrase panel keeps checking its destination against this condition.
    fn idle_for_shortcuts(&self) -> bool {
        self.layer == Layer::Letters
            && self.state.is_idle()
            && !self.has_shown_candidates()
            && !self.grid_open
            && self.problem.is_none()
            && !self.menu.is_open()
            && self.visible_review().is_none()
            && !self.is_private()
            && self
                .remote_field()
                .is_none_or(|f| f.field_hint != FieldHint::AsciiOnly)
    }

    fn palette(&self) -> trimasel_ui::layout::Palette {
        use trimasel_ui::layout::Palette;
        if self.layer != Layer::Symbols
            || !self.state.is_idle()
            || self.has_shown_candidates()
            || self
                .remote_field()
                .is_some_and(|f| matches!(f.field_hint, FieldHint::Password | FieldHint::AsciiOnly))
        {
            Palette::Hidden
        } else if self.palette_open {
            Palette::Open
        } else {
            Palette::Available
        }
    }

    /// Shows up to the last 24 characters before the cursor as dimmed text.
    /// In private mode, clears the context and ignores the supplied text.
    pub fn set_context(&mut self, text: &str) {
        if self.is_private() {
            self.context.clear();
        } else {
            self.context = context_tail(text);
        }
    }

    fn session(&mut self) -> EngineResult<SessionHandle> {
        if let Some(s) = self.session {
            return Ok(s);
        }
        let s = self.host.engine().create_session()?;
        self.session = Some(s);
        Ok(s)
    }

    /// Call when the keyboard closes: the draft stays in memory (D6). An
    /// application's field is told that the user closed the keyboard; the
    /// server keeps that field's draft.
    pub fn on_close(&mut self) {
        self.phrases = None;
        if let Some(remote) = &self.remote
            && let Some(session) = &remote.session
        {
            remote
                .handle
                .send_for_field(&session.info.opening, HostCommand::Dismiss);
        }
        self.menu.close();
        self.draft_kept = self.has_draft();
        if let Some(page) = &mut self.kana {
            page.modifier = None;
        }
        self.grid_open = false;
        self.frozen_since = None;
        self.shown = self.state.candidates.clone();
    }

    /// Call when the keyboard opens again.
    pub fn on_open(&mut self) {
        self.draft_kept = self.has_draft();
    }

    fn has_shown_candidates(&self) -> bool {
        self.shown
            .as_ref()
            .is_some_and(|list| !list.candidates.is_empty())
    }

    /// A press only belongs to the face and label the user pointed at.
    pub(crate) fn press_changed(&self, target: Target, previous: Option<&KeyboardView>) -> bool {
        let i = match target {
            Target::ToggleKana | Target::ToggleFlick => {
                return !self.can_toggle_kana()
                    || previous.is_none_or(|v| !v.can_toggle_kana || v.kana != self.kana);
            }
            Target::Key(_) => return self.kana.is_some(),
            Target::FlickPad(..) => {
                return previous
                    .is_none_or(|v| v.kana != self.kana || v.grid_open != self.grid_open);
            }
            Target::KanaCell(i) => {
                let Some(view) = previous else { return true };
                if view.kana != self.kana || view.grid_open != self.grid_open {
                    return true;
                }
                let was_composing = !view.preview.segments.is_empty();
                return was_composing != self.has_draft()
                    && matches!(
                        view.kana.and_then(|p| p.key(i)),
                        Some(KeyKind::Enter | KeyKind::Space)
                    );
            }
            Target::Candidate(i) | Target::GridCell(i) => i,
            _ => return false,
        };
        // Compare visible candidates, not the engine's pending order or transient IDs.
        let Some(view) = previous else {
            return true;
        };
        let before = view.candidates.get(i);
        let after = self.shown.as_ref().and_then(|list| list.candidates.get(i));
        view.grid_open != self.grid_open
            || !matches!((before, after), (Some(a), Some(b)) if a.text == b.text)
    }

    fn refresh_shown_candidates(&mut self) {
        self.shown = self.state.candidates.clone();
        self.frozen_since = None;
        if !self.has_shown_candidates() {
            self.grid_open = false;
        }
    }

    /// `true` when digit keys pick candidates: the letter layer is unshifted
    /// and a conversion with a focused segment is showing candidates.
    fn digits_select(&self) -> bool {
        self.kana.is_none()
            && self.layer == Layer::Letters
            && self.shift == ShiftState::Off
            && self.state.preedit.focused_segment().is_some()
            && self.has_shown_candidates()
    }

    fn apply(
        &mut self,
        result: EngineResult<ConversionState>,
        key: Option<KeyStroke>,
        now: Instant,
    ) {
        match result {
            Ok(state) => {
                if let Some(text) = &state.committed {
                    self.confirm(text);
                }
                if !state.consumed
                    && let Some(k) = key
                {
                    self.forward(k);
                }
                self.state = state;
                // A user action always shows the fresh candidates.
                self.refresh_shown_candidates();
                if !self.has_draft() {
                    self.draft_kept = false;
                }
                self.last_error = None;
            }
            Err(e) => self.lose_active_session(e),
        }
        self.schedule_async(now);
    }

    fn lose_active_session(&mut self, error: EngineError) {
        self.drop_session();
        self.last_error = Some(error.to_string());
        self.state = ConversionState::default();
        self.shown = None;
        self.frozen_since = None;
        self.grid_open = false;
        self.draft_kept = false;
    }

    /// Forgets the session after an error. The engine is told, so a layer
    /// that keeps per-session state does not collect dead sessions.
    fn drop_session(&mut self) {
        if let Some(s) = self.session.take() {
            let _ = self.host.engine().delete_session(s);
        }
    }

    /// Adds delivered text to the dimmed context. Private typing is never
    /// shown again.
    fn remember(&mut self, text: &str) {
        if self.is_private() {
            return;
        }
        self.context.push_str(text);
        self.context = context_tail(&self.context);
    }

    fn confirm(&mut self, text: &str) {
        use trimasel_protocol::astarot_input::Admission;
        if let Some(send) = self.astarot_input
            && !self.is_private()
            && self.undelivered.is_empty()
            && self.remote_session().is_none()
            && !text.is_empty()
        {
            let focus = self.sink.0.focus_token();
            match send(text) {
                Admission::Accepted => return self.remember(text),
                Admission::Unknown => {
                    eprintln!("trimasel: ASTAROT admission could not be confirmed");
                    return;
                }
                Admission::Unavailable | Admission::Rejected => {
                    // Keep the original target through any waits inside the emitter.
                    let result = focus
                        .and_then(|target| self.sink.0.commit_phrase(target, text))
                        .unwrap_or_else(|| {
                            Err(DeliveryError::Blocked {
                                undelivered: text.to_owned(),
                            })
                        });
                    return self.finish_delivery(text, false, result);
                }
            }
        }
        self.deliver(text);
    }

    /// Types committed text into the focused window. What the window does
    /// not take is kept, in order, and a notice is shown.
    fn deliver(&mut self, text: &str) {
        self.deliver_text(text, self.is_private());
    }

    fn deliver_text(&mut self, text: &str, private: bool) {
        if text.is_empty() {
            return;
        }
        if !self.undelivered.is_empty() {
            // Earlier text still waits; typing this first would swap the
            // order.
            self.undelivered.push_str(text);
            self.undelivered_private |= private;
            self.problem = Some(DeliveryProblem::Blocked);
            return;
        }
        let result = self.sink.0.commit_text(text);
        self.finish_delivery(text, private, result);
    }

    fn finish_delivery(&mut self, text: &str, private: bool, result: Result<(), DeliveryError>) {
        match result {
            Ok(()) => {
                if !private {
                    self.remember(text);
                }
            }
            Err(DeliveryError::Blocked { undelivered }) => {
                let sent = text.strip_suffix(undelivered.as_str()).unwrap_or("");
                if !private {
                    self.remember(sent);
                }
                self.undelivered = undelivered;
                self.undelivered_private = private && !self.undelivered.is_empty();
                self.problem = Some(DeliveryProblem::Blocked);
            }
        }
    }

    /// Presses a key the engine did not use in the focused window.
    fn forward(&mut self, key: KeyStroke) {
        if !self.undelivered.is_empty() {
            // Earlier text still waits; forwarding this key now would land
            // ahead of it in the focused window.
            match key.key {
                _ if key.modifiers.ctrl || key.modifiers.alt => {
                    self.problem = Some(DeliveryProblem::Blocked);
                }
                Key::Space => self.deliver(" "),
                Key::Char(c) if !c.is_control() => {
                    self.deliver(c.encode_utf8(&mut [0; 4]));
                }
                _ => self.problem = Some(DeliveryProblem::Blocked),
            }
            return;
        }
        match self.sink.0.forward_key(key) {
            Ok(()) => {
                match key.key {
                    Key::Space => self.remember(" "),
                    Key::Char(c) if !c.is_control() => self.remember(c.encode_utf8(&mut [0; 4])),
                    Key::Backspace => {
                        self.context.pop();
                    }
                    // Other text, or none, stands before the cursor now.
                    Key::Enter | Key::Tab | Key::Left | Key::Right | Key::Home | Key::End => {
                        self.context.clear();
                    }
                    Key::Char(_) | Key::Delete | Key::Escape | Key::Up | Key::Down => {}
                }
                // The key arrived either way; at worst the conversion
                // context stays as it was.
                if let Some(session) = self.session {
                    let _ = self.host.engine().key_delivered(session, key);
                }
            }
            Err(DeliveryError::Blocked { undelivered }) => {
                if !undelivered.is_empty() {
                    self.undelivered.push_str(&undelivered);
                    self.undelivered_private |= self.is_private();
                }
                self.problem = Some(DeliveryProblem::Blocked);
            }
        }
    }

    /// A button of the delivery notice: 0 sends the waiting text again (or
    /// closes a notice about a key), 1 discards it.
    fn answer_notice(&mut self, button: usize) {
        let Some(problem) = self.problem else {
            return;
        };
        match (problem, button) {
            (DeliveryProblem::Blocked, 0) => {
                self.problem = None;
                let text = std::mem::take(&mut self.undelivered);
                let was_private = std::mem::take(&mut self.undelivered_private);
                // A second failure shows the notice again with what is left.
                self.deliver_text(&text, was_private || self.is_private());
            }
            (DeliveryProblem::Blocked, 1) if !self.undelivered.is_empty() => {
                self.problem = None;
                let text = std::mem::take(&mut self.undelivered);
                let was_private = std::mem::take(&mut self.undelivered_private);
                if !was_private && let Some(session) = self.session {
                    let _ = self.host.engine().text_discarded(session, &text);
                }
            }
            (DeliveryProblem::Refused, 0 | 1) => {
                let Some(remote) = self.remote.as_mut() else {
                    return;
                };
                let Some(session) = &remote.session else {
                    return;
                };
                // Hide immediately, but keep the entries until the server confirms.
                // A queued list change needs the old entries to update the notice.
                if remote.handle.send(HostCommand::AnswerNotice {
                    revision: session.info.retry_revision.clone(),
                    resend: button == 0,
                }) {
                    self.problem = None;
                }
            }
            _ => {}
        }
    }

    /// The text the delivery notice is about.
    fn waiting_text(&self) -> String {
        match self.problem {
            Some(DeliveryProblem::Refused) => self
                .remote_session()
                .map(|s| s.info.undelivered.concat())
                .unwrap_or_default(),
            _ => self.undelivered.clone(),
        }
    }

    /// The handle of the protocol server while an application's field is
    /// open. Keys then go there instead of the local session.
    fn remote_input(
        &mut self,
        now: Instant,
    ) -> Option<(&HostHandle, &trimasel_protocol::server::FieldOpening)> {
        let remote = self.remote.as_mut()?;
        let session = remote.session.as_mut()?;
        session.answer_due = Some(now + REMOTE_ANSWER);
        Some((&remote.handle, &session.info.opening))
    }

    fn schedule_async(&mut self, now: Instant) {
        self.async_due = self
            .session
            .and_then(|s| self.host.engine().next_async_delay(s))
            .and_then(|d| now.checked_add(d));
    }

    fn send_key(&mut self, key: KeyStroke, now: Instant) {
        if let Some((handle, opening)) = self.remote_input(now) {
            handle.send_for_field(opening, HostCommand::Key(key));
            return;
        }
        let result = self
            .session()
            .and_then(|s| self.host.engine().send_key(s, key));
        self.apply(result, Some(key), now);
    }

    fn send_action(&mut self, action: EngineAction, now: Instant) {
        if let Some((handle, opening)) = self.remote_input(now) {
            handle.send_for_field(opening, HostCommand::Action(action));
            return;
        }
        let result = self
            .session()
            .and_then(|s| self.host.engine().send_action(s, action));
        self.apply(result, None, now);
    }

    /// Selects the candidate at `index` of the list on screen. When the
    /// list on screen is frozen and the engine's list changed meanwhile,
    /// the same text is looked up in the new list; if it is gone, the click
    /// only refreshes the list so a wrong candidate is never chosen.
    fn select_shown(&mut self, index: usize, now: Instant) {
        let Some(shown) = self
            .shown
            .as_ref()
            .and_then(|l| l.candidates.get(index))
            .cloned()
        else {
            return;
        };
        let current = self
            .state
            .candidates
            .as_ref()
            .and_then(|l| {
                l.candidates.iter().find(|c| {
                    c.text == shown.text && (c.id == shown.id || self.frozen_since.is_some())
                })
            })
            .map(|c| c.id);
        match current {
            Some(id) => {
                self.grid_open = false;
                self.send_action(EngineAction::SelectCandidate(id), now);
            }
            None => {
                self.shown = self.state.candidates.clone();
                self.frozen_since = None;
                if self.shown.as_ref().is_none_or(|l| l.candidates.is_empty()) {
                    self.grid_open = false;
                }
            }
        }
    }

    fn type_char(&mut self, base: char, shifted: char, now: Instant) {
        let use_shift = self.layer == Layer::Letters && self.shift != ShiftState::Off;
        let c = if use_shift { shifted } else { base };
        let stroke = if use_shift && c.is_alphabetic() {
            KeyStroke::shifted(Key::Char(c))
        } else {
            KeyStroke::plain(Key::Char(c))
        };
        if self.shift == ShiftState::Once {
            self.shift = ShiftState::Off;
        }
        self.send_key(stroke, now);
    }

    fn press_shift(&mut self, now: Instant) {
        let double = self
            .shift_pressed_at
            .is_some_and(|t| now.saturating_duration_since(t) <= SHIFT_DOUBLE_PRESS);
        self.shift = match self.shift {
            ShiftState::Off => ShiftState::Once,
            ShiftState::Once if double => ShiftState::Locked,
            ShiftState::Once | ShiftState::Locked => ShiftState::Off,
        };
        self.shift_pressed_at = Some(now);
    }

    /// Turns the "type a password or secret" switch on or off.
    fn set_private(&mut self, on: bool, now: Instant) {
        let Some(control) = self.control.clone() else {
            return;
        };
        if control.is_private() == on {
            return;
        }
        let had_draft = self.has_draft();
        control.set_private(on);
        if on {
            // What was typed before stays in its window, but the keyboard
            // stops showing it next to a secret.
            self.context.clear();
            self.kana = None;
            if let Some(session) = self.remote.as_mut().and_then(|r| r.session.as_mut()) {
                session.local.context.clear();
                session.local.kana = None;
            }
        }
        if had_draft {
            // The layer applies the switch with its next call and drops a
            // composition that was made with conversion. Make that call
            // now so the keyboard never shows a composition the layer no
            // longer has.
            self.send_action(EngineAction::Revert, now);
            self.draft_kept = false;
        }
        if on
            && let Some(session) = self.remote.as_mut().and_then(|r| r.session.as_mut())
            && !session.local.state.preedit.segments.is_empty()
        {
            session.local.state = ConversionState::default();
            session.local.shown = None;
            session.local.draft_kept = false;
            self.drop_session();
        }
    }

    /// A press on a menu item or a button of a menu screen.
    fn menu_click(&mut self, target: Target, now: Instant) -> Option<AppCommand> {
        match self.menu.click(target) {
            MenuRequest::None => None,
            MenuRequest::SaveConversion(p) => Some(AppCommand::SaveConversion(p)),
            MenuRequest::TogglePrivate => {
                self.set_private(!self.switch_on(), now);
                None
            }
            MenuRequest::ClearLearning => {
                // The layer above the engine deletes its own record of
                // `英 / あ` choices and the engine's learning data.
                let result = self.host.engine().clear_user_history();
                if let Err(e) = &result {
                    self.last_error = Some(e.to_string());
                }
                self.menu.learning_cleared(result.is_ok());
                None
            }
            MenuRequest::Exit => Some(AppCommand::Exit),
        }
    }

    /// Runs the element the laser activated.
    pub fn activate(
        &mut self,
        layout: &Layout,
        target: Target,
        now: Instant,
    ) -> Option<AppCommand> {
        if self.phrases.is_some() {
            match target {
                Target::Close => return Some(AppCommand::Close),
                Target::Placement => return Some(AppCommand::CyclePlacement),
                Target::Recenter => return Some(AppCommand::Recenter),
                _ => self.activate_phrase(target),
            }
            return None;
        }
        if self.visible_review().is_some() {
            if let Target::PanelButton(i) = target
                && let Some(reviews) = &mut self.reviews
                && let Some(text) = reviews.activate(i, self.menu.review_page_size())
            {
                self.deliver(&text);
            }
            return None;
        }
        match target {
            Target::Menu => {
                // A delivery notice waits for its own buttons.
                if self.problem.is_none() {
                    self.menu.toggle();
                }
                return None;
            }
            Target::MenuItem(_) | Target::PanelButton(_) => {
                if self.problem.is_some() {
                    if let Target::PanelButton(i) = target {
                        self.answer_notice(i);
                    }
                    return None;
                }
                return self.menu_click(target, now);
            }
            // A panel covers these; a press that was locked before the
            // panel opened must not type under it.
            Target::OpenPalette | Target::PaletteCell(_) if self.panel_open() => return None,
            Target::Key(_)
            | Target::KanaCell(_)
            | Target::FlickPad(..)
            | Target::Candidate(_)
            | Target::GridCell(_)
            | Target::More
                if self.panel_open() || self.palette() == trimasel_ui::layout::Palette::Open =>
            {
                return None;
            }
            _ => {}
        }
        match target {
            Target::OpenPhrases => {
                if let Some(destination) = self.phrase_destination()
                    && let Some(path) = &self.phrase_file
                {
                    self.phrases = Some(Phrases::open(path, destination));
                } else if self.phrases_allowed() {
                    self.menu.no_phrase_target();
                }
                None
            }
            Target::OpenPalette => {
                if self.palette() == trimasel_ui::layout::Palette::Available {
                    self.palette_open = true;
                }
                None
            }
            Target::PaletteCell(i) => {
                use trimasel_ui::layout::{PALETTE, Palette};
                if self.palette() != Palette::Open {
                    return None;
                }
                if i == PALETTE.len() {
                    self.palette_open = false;
                    self.layer = Layer::Letters;
                } else if let Some(&text) = PALETTE.get(i) {
                    if let Some(session) = self.remote_session() {
                        self.remote.as_ref()?.handle.send_for_field(
                            &session.info.opening,
                            HostCommand::InsertLiteral(text),
                        );
                    } else {
                        self.deliver(text);
                    }
                }
                None
            }
            Target::ToggleKana => {
                if self.can_toggle_kana() {
                    self.kana = self.kana.is_none().then(KanaPage::default);
                    self.shift = ShiftState::Off;
                    self.shift_pressed_at = None;
                }
                None
            }
            Target::ToggleFlick => {
                if self.can_toggle_kana()
                    && let Some(page) = &mut self.kana
                {
                    page.layout = match page.layout {
                        KanaLayout::Gojuon => KanaLayout::Flick,
                        KanaLayout::Flick => KanaLayout::Gojuon,
                    };
                    page.modifier = None;
                }
                None
            }
            Target::Key(i) | Target::KanaCell(i) | Target::FlickPad(i, _) => {
                if self.grid_open {
                    return None;
                }
                let kind = match (target, self.kana) {
                    (Target::Key(_), None) => layout.keys.get(i)?.kind(self.layer),
                    (Target::KanaCell(_), Some(page)) => page.key(i)?,
                    (Target::FlickPad(_, Some(d)), Some(page)) => {
                        let base = page.flick_char(i, d)?;
                        KeyKind::Char {
                            base,
                            shifted: base,
                        }
                    }
                    _ => return None,
                };
                match kind {
                    KeyKind::KanaModifier(modifier) => self.kana.as_mut()?.toggle(modifier),
                    KeyKind::Char { base, shifted } => {
                        if let Some(page) = &mut self.kana {
                            page.modifier = None;
                        }
                        if self.digits_select()
                            && let Some(n) = base.to_digit(10)
                            && (1..=trimasel_ui::layout::STRIP_SLOTS as u32).contains(&n)
                            && self
                                .shown
                                .as_ref()
                                .is_some_and(|l| l.candidates.len() >= n as usize)
                        {
                            self.select_shown(n as usize - 1, now);
                        } else {
                            self.type_char(base, shifted, now);
                        }
                    }
                    KeyKind::Shift => self.press_shift(now),
                    KeyKind::Backspace => self.send_key(Key::Backspace.into(), now),
                    KeyKind::Space => self.send_key(Key::Space.into(), now),
                    // Two hands can both release Commit before a field reports the
                    // first result. An explicit commit never sends a bare Enter.
                    KeyKind::Enter if self.kana.is_some() && self.has_draft() => {
                        self.send_action(EngineAction::Submit, now);
                    }
                    KeyKind::Enter => self.send_key(Key::Enter.into(), now),
                    KeyKind::Left => self.send_key(Key::Left.into(), now),
                    KeyKind::Right => self.send_key(Key::Right.into(), now),
                    KeyKind::Symbols => {
                        self.layer = match self.layer {
                            Layer::Letters => Layer::Symbols,
                            Layer::Symbols => Layer::Letters,
                        };
                    }
                    KeyKind::WordOverride => {
                        // The no-mode-switch layer above the engine turns
                        // this action into the two-way `英 / あ` switch of
                        // the word being typed and learns the choice. A
                        // plain engine shows half-width Latin instead.
                        if self.has_draft() {
                            self.send_action(EngineAction::TransliterateHalfAscii, now);
                        }
                    }
                    KeyKind::Clear if self.kana.is_some_and(|p| p.modifier.is_some()) => {
                        self.kana.as_mut()?.modifier = None;
                    }
                    KeyKind::Clear
                        if self.kana.is_some()
                            && self.state.preedit.focused_segment().is_some() =>
                    {
                        self.send_key(Key::Escape.into(), now);
                    }
                    KeyKind::Clear => {
                        if let Some((handle, opening)) = self.remote_input(now) {
                            // Discards the composition and the texts the
                            // application refused; the field stays open.
                            handle.send_for_field(opening, HostCommand::Clear);
                            if let Some(s) = self.remote.as_mut().and_then(|r| r.session.as_mut()) {
                                s.info.undelivered.clear();
                            }
                        } else if self.has_draft() {
                            self.send_action(EngineAction::Revert, now);
                        }
                        self.draft_kept = false;
                    }
                }
                None
            }
            Target::Candidate(i) | Target::GridCell(i) => {
                self.select_shown(i, now);
                None
            }
            Target::More => {
                self.grid_open = !self.grid_open && self.has_shown_candidates();
                None
            }
            Target::DragBar | Target::Menu | Target::MenuItem(_) | Target::PanelButton(_) => None,
            Target::Placement => Some(AppCommand::CyclePlacement),
            Target::Recenter => Some(AppCommand::Recenter),
            Target::Close => Some(AppCommand::Close),
        }
    }

    /// Puts the Generic mode view back after an application's field closed.
    fn end_remote_session(&mut self, now: Instant) {
        let Some(session) = self.remote.as_mut().and_then(|r| r.session.take()) else {
            return;
        };
        self.phrases = None;
        self.palette_open = false;
        let local = session.local;
        self.kana = local.kana.map(|layout| KanaPage {
            layout,
            modifier: None,
        });
        if self.kana.is_some() {
            self.layer = Layer::Letters;
            self.shift = ShiftState::Off;
            self.shift_pressed_at = None;
        }
        self.state = local.state;
        self.shown = local.shown;
        self.context = local.context;
        self.draft_kept = local.draft_kept;
        self.problem = local.problem;
        self.delivery = DeliveryMode::Generic;
        self.frozen_since = None;
        self.grid_open = false;
        self.schedule_async(now);
    }

    fn on_host_event(&mut self, event: HostEvent, now: Instant) {
        match event {
            HostEvent::Opened(info) => {
                self.phrases = None;
                // The server closes one field before it opens the next;
                // this only guards against a lost event.
                self.end_remote_session(now);
                self.palette_open = false;
                let local = LocalView {
                    kana: self.kana.take().map(|p| p.layout),
                    state: std::mem::take(&mut self.state),
                    shown: self.shown.take(),
                    context: std::mem::take(&mut self.context),
                    draft_kept: self.draft_kept,
                    problem: self.problem.take(),
                };
                self.draft_kept = false;
                self.frozen_since = None;
                self.grid_open = false;
                self.async_due = None;
                self.delivery = DeliveryMode::Astarot;
                self.menu.close();
                if !info.undelivered.is_empty() {
                    self.problem = Some(DeliveryProblem::Refused);
                }
                let session = RemoteSession {
                    info,
                    local,
                    answer_due: None,
                };
                let preceding = context_tail(&session.info.preceding_text);
                if let Some(remote) = self.remote.as_mut() {
                    remote.session = Some(session);
                }
                if !self.is_private() {
                    self.context = preceding;
                }
                self.commands.push(AppCommand::Show);
            }
            HostEvent::State(state) => {
                let Some(session) = self.remote.as_mut().and_then(|r| r.session.as_mut()) else {
                    return;
                };
                let answered = session.answer_due.take().is_some_and(|due| now <= due);
                // The committed text arrives as its own event.
                self.state = ConversionState {
                    committed: None,
                    ..state
                };
                if answered {
                    // A user action always shows the fresh candidates.
                    self.refresh_shown_candidates();
                }
                if !self.has_draft() {
                    self.draft_kept = false;
                }
            }
            HostEvent::Committed {
                submit_field,
                preceding_text,
                ..
            } => {
                if self.remote_session().is_none() {
                    return;
                }
                if submit_field || self.is_private() {
                    self.context.clear();
                } else {
                    self.context = context_tail(&preceding_text);
                }
            }
            HostEvent::ContextUpdated { preceding_text } => {
                if self.remote_session().is_none() {
                    return;
                }
                if self.is_private() {
                    self.context.clear();
                } else {
                    self.context = context_tail(&preceding_text);
                }
            }
            HostEvent::CommitRefused {
                index,
                text,
                revision,
            } => {
                let Some(session) = self.remote.as_mut().and_then(|r| r.session.as_mut()) else {
                    return;
                };
                let texts = &mut session.info.undelivered;
                session.info.retry_revision = revision;
                texts.insert(index.min(texts.len()), text);
                self.problem = Some(DeliveryProblem::Refused);
            }
            HostEvent::RestoredCommitAccepted { index, revision } => {
                let Some(session) = self.remote.as_mut().and_then(|r| r.session.as_mut()) else {
                    return;
                };
                let texts = &mut session.info.undelivered;
                session.info.retry_revision = revision;
                if index < texts.len() {
                    texts.remove(index);
                }
                self.problem = (!texts.is_empty()).then_some(DeliveryProblem::Refused);
            }
            HostEvent::RetryListCleared => {
                if let Some(session) = self.remote.as_mut().and_then(|r| r.session.as_mut()) {
                    session.info.undelivered.clear();
                }
                if self.problem == Some(DeliveryProblem::Refused) {
                    self.problem = None;
                }
            }
            HostEvent::Closed { .. } => {
                if self.remote_session().is_some() {
                    self.end_remote_session(now);
                    self.commands.push(AppCommand::Hide);
                }
            }
            // The key had no meaning for the field; nothing to show.
            HostEvent::KeyUnhandled(_) => {}
        }
    }

    fn poll_remote(&mut self, now: Instant) {
        loop {
            let Some(remote) = self.remote.as_ref() else {
                return;
            };
            match remote.events.try_recv() {
                Ok(event) => self.on_host_event(event, now),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    // The server stopped: back to Generic mode.
                    if self.remote_session().is_some() {
                        self.end_remote_session(now);
                        self.commands.push(AppCommand::Hide);
                    }
                    self.remote = None;
                    return;
                }
            }
        }
    }

    /// Per-frame work: swaps in the started engine and runs due
    /// asynchronous updates (such as Zenz rescoring). While
    /// `candidates_hovered` is `true`, a changed candidate list is held
    /// back (hover-lock) for up to [`HOVER_LOCK_MAX`].
    pub fn poll(&mut self, now: Instant, candidates_hovered: bool) {
        self.menu.poll();
        self.poll_remote(now);
        if self.review_allowed()
            && let Some(reviews) = &mut self.reviews
        {
            reviews.poll();
        }
        if self.host.poll_start() {
            // Direct input during warm-up never leaves a composition, so
            // nothing is lost by starting a fresh session.
            self.session = None;
            self.async_due = None;
            match self.remote.as_mut().and_then(|r| r.session.as_mut()) {
                // An application's field is on screen; the Generic mode
                // view waits behind it.
                Some(session) => {
                    session.local.state = ConversionState::default();
                    session.local.shown = None;
                }
                None => {
                    self.state = ConversionState::default();
                    self.shown = None;
                }
            }
        }
        // The protocol server runs its own asynchronous updates.
        if self.remote_session().is_none()
            && self.async_due.is_some_and(|due| now >= due)
            && let Some(s) = self.session
        {
            match self.host.engine().poll_async(s) {
                Ok(Some(state)) => {
                    if let Some(text) = &state.committed {
                        self.confirm(text);
                    }
                    self.state = state;
                    if !self.has_draft() {
                        self.draft_kept = false;
                    }
                }
                Ok(None) => {}
                Err(e) => self.lose_active_session(e),
            }
            self.schedule_async(now);
        }
        // Hover-lock: keep the list under the laser still.
        if self.shown != self.state.candidates {
            let since = *self.frozen_since.get_or_insert(now);
            let expired = now.saturating_duration_since(since) >= HOVER_LOCK_MAX;
            if !candidates_hovered || expired {
                self.refresh_shown_candidates();
            }
        } else {
            self.frozen_since = None;
        }
        if let Some(panel) = &self.phrases
            && self.phrase_destination().as_ref() != Some(&panel.destination)
        {
            self.phrases = None;
        }
    }

    /// `true` while the candidate list on screen is held back.
    pub fn candidates_frozen(&self) -> bool {
        self.frozen_since.is_some()
    }

    /// The canvas content owned by the controller (the application adds
    /// hover, press, and placement state).
    pub fn view(&self) -> KeyboardView {
        let preedit = &self.state.preedit;
        let segments = preedit
            .segments
            .iter()
            .map(|s| SegmentView {
                text: s.text.clone(),
                look: match s.style {
                    SegmentStyle::Plain => SegmentLook::Plain,
                    SegmentStyle::Underline => SegmentLook::Composing,
                    SegmentStyle::Highlight => SegmentLook::Focused,
                },
            })
            .collect::<Vec<_>>();
        let candidates = self
            .shown
            .as_ref()
            .map(|l| {
                l.candidates
                    .iter()
                    .enumerate()
                    .map(|(i, c)| CandidateView {
                        text: c.text.clone(),
                        annotation: c.annotation.clone(),
                        focused: l.focused == Some(i),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let private = self.is_private();
        // Which side of `英 / あ` the word being typed is on.
        let word = if private || segments.is_empty() {
            None
        } else {
            self.control
                .as_ref()
                .and_then(ModelessControl::word_language)
                .map(|language| match language {
                    TokenLanguage::English => WordSide::Latin,
                    TokenLanguage::Japanese | TokenLanguage::Mixed => WordSide::Japanese,
                })
        };
        let panel = match self.problem {
            Some(problem) => Some(delivery_panel(
                self.menu.text(),
                problem,
                &self.waiting_text(),
                private || (problem == DeliveryProblem::Blocked && self.undelivered_private),
            )),
            None => self
                .menu
                .panel(self.switch_on(), self.control.is_some())
                .or_else(|| {
                    self.phrases
                        .as_ref()
                        .filter(|_| self.phrases_allowed())
                        .map(|p| p.panel(&self.menu))
                })
                .or_else(|| self.visible_review().map(|r| r.panel(&self.menu))),
        };
        KeyboardView {
            layer: self.layer,
            phrases_available: self.phrases.is_none() && self.phrases_allowed(),
            kana: self.kana,
            can_toggle_kana: self.can_toggle_kana(),
            palette: self.palette(),
            shift: self.shift,
            grid_open: self.grid_open,
            preview: PreviewView {
                context: self.context.clone(),
                caret: (!segments.is_empty()).then_some(preedit.cursor),
                segments,
            },
            candidates,
            digits_select: self.digits_select(),
            draft_kept: self.draft_kept,
            engine: self.host.status(),
            delivery: self.delivery,
            private,
            word,
            panel,
            ..KeyboardView::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use trimasel_conversion::{Candidate, CandidateId};

    #[test]
    fn same_text_candidates_refresh_ids_and_annotations() {
        let mut controller = KeyboardController::new(
            EngineHost::ready(Box::new(AsciiFallbackEngine::new())),
            Box::new(RecordingSink::new()),
        );
        let now = Instant::now();
        let mut list = CandidateList {
            candidates: vec![Candidate {
                id: CandidateId(1),
                text: "かな".into(),
                annotation: None,
            }],
            focused: Some(0),
            total: 1,
        };
        controller.state.candidates = Some(list.clone());
        controller.poll(now, false);

        list.candidates[0].id = CandidateId(7);
        controller.state.candidates = Some(list.clone());
        controller.poll(now, false);
        assert_eq!(controller.shown, controller.state.candidates);

        list.candidates[0].annotation = Some("ひらがな".into());
        controller.state.candidates = Some(list);
        controller.poll(now, true);
        assert!(controller.candidates_frozen());
        assert_eq!(controller.view().candidates[0].annotation, None);
        controller.poll(now, false);
        assert_eq!(
            controller.view().candidates[0].annotation.as_deref(),
            Some("ひらがな")
        );
    }

    #[test]
    fn private_undelivered_text_never_enters_preview_on_partial_retry_or_discard() {
        #[derive(Default)]
        struct DiscardRecorder {
            inner: AsciiFallbackEngine,
            discarded: Arc<Mutex<Vec<String>>>,
        }
        impl ConversionEngine for DiscardRecorder {
            fn flavor(&self) -> trimasel_conversion::EngineFlavor {
                self.inner.flavor()
            }
            fn start(&mut self) -> EngineResult<()> {
                self.inner.start()
            }
            fn stop(&mut self) {
                self.inner.stop();
            }
            fn health(&self) -> EngineHealth {
                self.inner.health()
            }
            fn capabilities(&self) -> trimasel_conversion::EngineCapabilities {
                self.inner.capabilities()
            }
            fn create_session(&mut self) -> EngineResult<SessionHandle> {
                self.inner.create_session()
            }
            fn delete_session(&mut self, s: SessionHandle) -> EngineResult<()> {
                self.inner.delete_session(s)
            }
            fn set_context(&mut self, s: SessionHandle, p: &str, f: &str) -> EngineResult<()> {
                self.inner.set_context(s, p, f)
            }
            fn text_discarded(&mut self, _s: SessionHandle, text: &str) -> EngineResult<()> {
                self.discarded.lock().unwrap().push(text.to_owned());
                Ok(())
            }
            fn send_key(
                &mut self,
                s: SessionHandle,
                k: KeyStroke,
            ) -> EngineResult<ConversionState> {
                self.inner.send_key(s, k)
            }
            fn send_action(
                &mut self,
                s: SessionHandle,
                a: EngineAction,
            ) -> EngineResult<ConversionState> {
                self.inner.send_action(s, a)
            }
            fn next_async_delay(
                &self,
                s: SessionHandle,
            ) -> Option<trimasel_conversion::AsyncDelay> {
                self.inner.next_async_delay(s)
            }
            fn poll_async(&mut self, s: SessionHandle) -> EngineResult<Option<ConversionState>> {
                self.inner.poll_async(s)
            }
        }

        let discarded = Arc::new(Mutex::new(Vec::new()));
        let mut engine = DiscardRecorder {
            inner: AsciiFallbackEngine::new(),
            discarded: discarded.clone(),
        };
        engine.start().unwrap();
        let sink = RecordingSink::new();
        let mode = sink.mode();
        let mut controller =
            KeyboardController::new(EngineHost::ready(Box::new(engine)), Box::new(sink));
        let control = ModelessControl::new();
        controller.set_modeless_control(control.clone());
        let _ = controller.session().unwrap();

        // Block a two-character private delivery, then turn private mode off
        // before retrying partway: neither the sent half nor the remainder
        // may be shown.
        control.set_private(true);
        *mode.lock().unwrap() = SinkMode::Block;
        controller.deliver("a");
        controller.deliver("b");
        assert_eq!(controller.undelivered(), "ab");
        control.set_private(false);

        *mode.lock().unwrap() = SinkMode::BlockAfter(1);
        controller.answer_notice(0);
        assert_eq!(controller.view().preview.context, "");
        let panel = controller.view().panel.unwrap();
        assert_eq!(panel.lines.last().unwrap(), "まだ送れていない文字：1文字");
        assert!(panel.lines.iter().all(|l| !l.contains('b')));

        // Discarding the private remainder does not call text_discarded.
        controller.answer_notice(1);
        assert!(discarded.lock().unwrap().is_empty());

        // A blocked forwarded printable key in private mode also stays hidden.
        control.set_private(true);
        *mode.lock().unwrap() = SinkMode::Block;
        controller.forward(Key::Char('k').into());
        control.set_private(false);
        let panel = controller.view().panel.unwrap();
        assert_eq!(panel.lines.last().unwrap(), "まだ送れていない文字：1文字");
        assert!(panel.lines.iter().all(|l| !l.contains('k')));
        controller.answer_notice(1);
        assert!(discarded.lock().unwrap().is_empty());
    }

    #[test]
    fn preview_context_keeps_only_the_last_line_from_set_context_and_bare_cr() {
        let mut controller = KeyboardController::new(
            EngineHost::ready(Box::new(AsciiFallbackEngine::new())),
            Box::new(RecordingSink::new()),
        );
        for (input, expected) in [
            ("1行目\n2行目", "2行目"),
            ("1行目\r\n2行目", "2行目"),
            ("1行目\r2行目", "2行目"),
            ("1行目\n", ""),
            ("1行目\r\n", ""),
            ("1行目\r", ""),
        ] {
            controller.set_context(input);
            assert_eq!(controller.view().preview.context, expected, "{input:?}");
        }
        let long_line = "あ".repeat(30);
        controller.set_context(&format!("1行目\n{long_line}"));
        assert_eq!(controller.view().preview.context, "あ".repeat(24));

        controller.set_context("前");
        controller.deliver("行\r後");
        assert_eq!(controller.view().preview.context, "後");
        controller.deliver("字\r");
        assert_eq!(controller.view().preview.context, "");
    }

    #[test]
    fn context_updated_stays_hidden_in_private_mode() {
        #[derive(Debug)]
        struct ClosedListener;
        impl trimasel_platform::IpcListener for ClosedListener {
            type Stream = trimasel_protocol::local::LocalStream;
            fn endpoint(&self) -> &str {
                "closed"
            }
            fn accept(&self) -> Result<Self::Stream, trimasel_platform::TransportError> {
                Err(trimasel_platform::TransportError::Closed)
            }
            fn close(&self) {}
        }

        let server = trimasel_protocol::ProtocolServer::new(
            AsciiFallbackEngine::new(),
            trimasel_protocol::ServerConfig::default(),
            Instant::now(),
        );
        let (runtime, _server_events) =
            trimasel_protocol::ServerRuntime::start(ClosedListener, server);
        let (tx, rx) = std::sync::mpsc::channel();
        let mut controller = KeyboardController::new(
            EngineHost::ready(Box::new(AsciiFallbackEngine::new())),
            Box::new(RecordingSink::new()),
        );
        let control = ModelessControl::new();
        controller.set_modeless_control(control.clone());
        controller.attach_host(runtime.host(), rx);

        let now = Instant::now();
        // Without an open remote session, ContextUpdated does not overwrite Generic context.
        controller.set_context("generic");
        tx.send(HostEvent::ContextUpdated {
            preceding_text: "remote".into(),
        })
        .unwrap();
        controller.poll(now, false);
        assert_eq!(controller.view().preview.context, "generic");

        tx.send(HostEvent::Opened(SessionInfo {
            session_id: "s1".into(),
            field_id: "chat".into(),
            client_name: "astarot".into(),
            field_hint: FieldHint::Chat,
            purpose: None,
            max_length: None,
            anchor_pose: None,
            preceding_text: "hello".into(),
            opening: Default::default(),
            retry_revision: Default::default(),
            undelivered: Vec::new(),
        }))
        .unwrap();
        controller.poll(now, false);
        assert_eq!(controller.view().preview.context, "hello");

        // An in-flight ContextUpdated that arrives after private mode turns on
        // clears the preview instead of showing the text.
        control.set_private(true);
        tx.send(HostEvent::ContextUpdated {
            preceding_text: "secret".into(),
        })
        .unwrap();
        controller.poll(now, false);
        assert_eq!(controller.view().preview.context, "");
        runtime.stop();
    }

    fn async_host(updates: impl IntoIterator<Item = ConversionState>) -> EngineHost {
        use std::collections::VecDeque;
        use trimasel_conversion::{AsyncDelay, EngineCapabilities, EngineFlavor, PreeditSegment};

        #[derive(Default)]
        struct AsyncQueueEngine {
            queued: VecDeque<ConversionState>,
            next: u64,
        }

        impl ConversionEngine for AsyncQueueEngine {
            fn flavor(&self) -> EngineFlavor {
                EngineFlavor::Mozkey
            }
            fn start(&mut self) -> EngineResult<()> {
                Ok(())
            }
            fn stop(&mut self) {}
            fn health(&self) -> EngineHealth {
                EngineHealth::Ready
            }
            fn capabilities(&self) -> EngineCapabilities {
                EngineCapabilities {
                    kana_kanji: true,
                    ..EngineCapabilities::default()
                }
            }
            fn create_session(&mut self) -> EngineResult<SessionHandle> {
                self.next += 1;
                Ok(SessionHandle(self.next))
            }
            fn delete_session(&mut self, _: SessionHandle) -> EngineResult<()> {
                Ok(())
            }
            fn set_context(&mut self, _: SessionHandle, _: &str, _: &str) -> EngineResult<()> {
                Ok(())
            }
            fn send_key(
                &mut self,
                _: SessionHandle,
                _: KeyStroke,
            ) -> EngineResult<ConversionState> {
                Ok(ConversionState {
                    preedit: trimasel_conversion::Preedit {
                        segments: vec![PreeditSegment {
                            text: "きょう".into(),
                            reading: None,
                            style: SegmentStyle::Underline,
                        }],
                        cursor: 3,
                    },
                    consumed: true,
                    async_pending: !self.queued.is_empty(),
                    ..ConversionState::default()
                })
            }
            fn send_action(
                &mut self,
                _: SessionHandle,
                _: EngineAction,
            ) -> EngineResult<ConversionState> {
                Ok(ConversionState::default())
            }
            fn next_async_delay(&self, _: SessionHandle) -> Option<AsyncDelay> {
                (!self.queued.is_empty()).then_some(Duration::ZERO)
            }
            fn poll_async(&mut self, _: SessionHandle) -> EngineResult<Option<ConversionState>> {
                Ok(self.queued.pop_front().map(|mut state| {
                    state.async_pending = !self.queued.is_empty();
                    state
                }))
            }
            fn clear_user_history(&mut self) -> EngineResult<()> {
                Ok(())
            }
        }

        EngineHost::ready(Box::new(AsyncQueueEngine {
            queued: updates.into_iter().collect(),
            ..Default::default()
        }))
    }

    #[test]
    fn protocol_two_fallback_keeps_text_when_the_target_disappears_during_delivery() {
        use trimasel_platform::FocusToken;
        use trimasel_protocol::astarot_input::Admission;

        struct LosingFocus(Option<FocusToken>);
        impl OutputSink for LosingFocus {
            fn focus_token(&self) -> Option<FocusToken> {
                self.0
            }

            fn commit_phrase(
                &mut self,
                target: FocusToken,
                text: &str,
            ) -> Option<Result<(), DeliveryError>> {
                assert_eq!(Some(target), self.0);
                assert_eq!(text, "abc");
                self.0 = None;
                None
            }

            fn commit_text(&mut self, _: &str) -> Result<(), DeliveryError> {
                panic!("unguarded fallback")
            }

            fn forward_key(&mut self, _: KeyStroke) -> Result<(), DeliveryError> {
                panic!("unexpected key")
            }
        }

        for target in [None, Some(FocusToken(3, 4))] {
            let mut c = KeyboardController::new(async_host([]), Box::new(LosingFocus(target)));
            c.set_astarot_input(|_| Admission::Rejected);
            c.confirm("abc");
            assert_eq!(c.undelivered(), "abc");
            assert_eq!(c.problem, Some(DeliveryProblem::Blocked));
            c.answer_notice(1);
            assert!(c.undelivered().is_empty());
        }
    }

    #[test]
    fn protocol_two_routes_fresh_commits_once_and_skips_private_typing() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use trimasel_protocol::astarot_input::Admission;
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let commit = || ConversionState {
            committed: Some("same".into()),
            consumed: true,
            ..Default::default()
        };
        let sink = RecordingSink::new();
        let events = sink.handle();
        let mut c = KeyboardController::new(async_host([commit()]), Box::new(sink));
        let control = ModelessControl::new();
        c.set_modeless_control(control.clone());
        c.set_astarot_input(|text| {
            assert_eq!(text, "same");
            COUNT.fetch_add(1, Ordering::Relaxed);
            Admission::Accepted
        });
        let now = Instant::now();
        c.send_key(Key::Char('k').into(), now);
        c.poll(now, false);
        c.poll(now, false);
        c.apply(Ok(commit()), None, now);
        assert_eq!(COUNT.load(Ordering::Relaxed), 2);
        c.set_astarot_input(|_| Admission::Unknown);
        c.confirm("uncertain");
        assert!(events.lock().unwrap().is_empty());
        c.set_astarot_input(|_| Admission::Unavailable);
        c.confirm("local");
        control.set_private(true);
        c.set_astarot_input(|_| panic!("private text"));
        c.confirm("secret");
        assert_eq!(
            *events.lock().unwrap(),
            [
                SinkEvent::Text("local".into()),
                SinkEvent::Text("secret".into())
            ]
        );
    }

    #[test]
    fn async_commit_clears_draft_kept_badge() {
        use trimasel_conversion::PreeditSegment;

        let rescore = ConversionState {
            preedit: trimasel_conversion::Preedit {
                segments: vec![PreeditSegment {
                    text: "今日".into(),
                    reading: None,
                    style: SegmentStyle::Highlight,
                }],
                cursor: 2,
            },
            consumed: true,
            ..ConversionState::default()
        };
        let commit = ConversionState {
            committed: Some("kyou".into()),
            consumed: true,
            ..ConversionState::default()
        };

        let sink = RecordingSink::new();
        let events = sink.handle();
        let mut controller = KeyboardController::new(async_host([rescore, commit]), Box::new(sink));
        let now = Instant::now();
        controller.send_key(Key::Char('k').into(), now);
        controller.on_close();
        controller.on_open();
        assert!(controller.view().draft_kept);

        // An async update that still has a draft preserves the badge.
        controller.poll(now, false);
        assert_eq!(controller.view().preview.segments[0].text, "今日");
        assert!(controller.view().draft_kept);

        // An async update that commits and clears the draft clears the badge.
        controller.poll(now, false);
        assert_eq!(*events.lock().unwrap(), [SinkEvent::Text("kyou".into())]);
        assert!(controller.view().preview.segments.is_empty());
        assert!(!controller.view().draft_kept);
    }

    #[test]
    fn async_commits_retry_only_the_unsent_suffix_in_order() {
        let updates = ["今日は", "晴れ"].map(|text| ConversionState {
            committed: Some(text.into()),
            consumed: true,
            ..ConversionState::default()
        });
        let sink = RecordingSink::new();
        let events = sink.handle();
        let mode = sink.mode();
        *mode.lock().unwrap() = SinkMode::BlockAfter(1);
        let mut controller = KeyboardController::new(async_host(updates), Box::new(sink));
        let now = Instant::now();
        controller.send_key(Key::Char('k').into(), now);
        controller.poll(now, false);
        assert_eq!(controller.undelivered(), "日は");
        assert_eq!(controller.view().preview.context, "今");
        assert!(controller.view().panel.is_some());

        // The window accepts input again before the next async commit arrives.
        *mode.lock().unwrap() = SinkMode::Deliver;
        controller.poll(now, false);
        assert_eq!(*events.lock().unwrap(), [SinkEvent::Text("今".into())]);
        assert_eq!(controller.undelivered(), "日は晴れ");

        controller.activate(&Layout::standard(), Target::PanelButton(0), now);
        controller.poll(now, false);
        assert_eq!(
            *events.lock().unwrap(),
            [
                SinkEvent::Text("今".into()),
                SinkEvent::Text("日は晴れ".into())
            ]
        );
        assert_eq!(controller.view().preview.context, "今日は晴れ");
        assert!(controller.undelivered().is_empty());
        assert!(controller.view().panel.is_none());
    }

    #[test]
    fn forward_does_not_overtake_waiting_undelivered_text() {
        use trimasel_conversion::{EngineCapabilities, EngineFlavor};

        struct PartialTextSink {
            events: Arc<Mutex<Vec<SinkEvent>>>,
            block_text_after: Arc<Mutex<Option<usize>>>,
        }

        impl OutputSink for PartialTextSink {
            fn commit_text(&mut self, text: &str) -> Result<(), DeliveryError> {
                let limit = self.block_text_after.lock().unwrap().take();
                let arrived = match limit {
                    None => text.len(),
                    Some(n) => text.char_indices().nth(n).map_or(text.len(), |(i, _)| i),
                };
                if arrived > 0 {
                    self.events
                        .lock()
                        .unwrap()
                        .push(SinkEvent::Text(text[..arrived].to_owned()));
                }
                if arrived < text.len() {
                    return Err(DeliveryError::Blocked {
                        undelivered: text[arrived..].to_owned(),
                    });
                }
                Ok(())
            }

            fn forward_key(&mut self, key: KeyStroke) -> Result<(), DeliveryError> {
                self.events.lock().unwrap().push(SinkEvent::Key(key));
                Ok(())
            }
        }

        struct TabAndUnconsumedEngine {
            delivered_keys: Arc<Mutex<Vec<KeyStroke>>>,
        }

        impl ConversionEngine for TabAndUnconsumedEngine {
            fn flavor(&self) -> EngineFlavor {
                EngineFlavor::Mozkey
            }
            fn start(&mut self) -> EngineResult<()> {
                Ok(())
            }
            fn stop(&mut self) {}
            fn health(&self) -> EngineHealth {
                EngineHealth::Ready
            }
            fn capabilities(&self) -> EngineCapabilities {
                EngineCapabilities {
                    kana_kanji: true,
                    ..EngineCapabilities::default()
                }
            }
            fn create_session(&mut self) -> EngineResult<SessionHandle> {
                Ok(SessionHandle(1))
            }
            fn delete_session(&mut self, _: SessionHandle) -> EngineResult<()> {
                Ok(())
            }
            fn set_context(&mut self, _: SessionHandle, _: &str, _: &str) -> EngineResult<()> {
                Ok(())
            }
            fn key_delivered(&mut self, _: SessionHandle, key: KeyStroke) -> EngineResult<()> {
                self.delivered_keys.lock().unwrap().push(key);
                Ok(())
            }
            fn send_key(
                &mut self,
                _: SessionHandle,
                key: KeyStroke,
            ) -> EngineResult<ConversionState> {
                match key.key {
                    // Matches `ModelessComposer::key(Key::Tab)`: commits the
                    // composition and leaves Tab unconsumed for the caller.
                    Key::Tab => Ok(ConversionState {
                        committed: Some("hello".into()),
                        consumed: false,
                        ..ConversionState::default()
                    }),
                    _ => Ok(ConversionState {
                        consumed: false,
                        ..ConversionState::default()
                    }),
                }
            }
            fn send_action(
                &mut self,
                _: SessionHandle,
                _: EngineAction,
            ) -> EngineResult<ConversionState> {
                Ok(ConversionState::default())
            }
            fn next_async_delay(
                &self,
                _: SessionHandle,
            ) -> Option<trimasel_conversion::AsyncDelay> {
                None
            }
            fn poll_async(&mut self, _: SessionHandle) -> EngineResult<Option<ConversionState>> {
                Ok(None)
            }
            fn clear_user_history(&mut self) -> EngineResult<()> {
                Ok(())
            }
        }

        let events = Arc::new(Mutex::new(Vec::new()));
        let block_text_after = Arc::new(Mutex::new(Some(2)));
        let delivered_keys = Arc::new(Mutex::new(Vec::new()));
        let control = ModelessControl::new();
        let mut controller = KeyboardController::new(
            EngineHost::ready(Box::new(TabAndUnconsumedEngine {
                delivered_keys: Arc::clone(&delivered_keys),
            })),
            Box::new(PartialTextSink {
                events: Arc::clone(&events),
                block_text_after: Arc::clone(&block_text_after),
            }),
        );
        controller.set_modeless_control(control.clone());
        let now = Instant::now();

        // 1. Tab commits "hello" (only "he" lands, "llo" waits) and leaves Tab
        //    unconsumed. Tab must not be sent ahead of "llo".
        controller.send_key(Key::Tab.into(), now);
        assert_eq!(*events.lock().unwrap(), [SinkEvent::Text("he".into())]);
        assert_eq!(controller.undelivered(), "llo");
        assert_eq!(controller.view().preview.context, "he");
        assert!(delivered_keys.lock().unwrap().is_empty());
        assert!(controller.view().panel.is_some());

        // 2. Further control, navigation, and modified keys while text is
        //    waiting must not overtake it, queue literal text, or clear context.
        controller.send_key(Key::Backspace.into(), now);
        controller.send_key(Key::Enter.into(), now);
        controller.send_key(Key::Left.into(), now);
        controller.send_key(Key::Char('\n').into(), now);
        controller.send_key(
            KeyStroke {
                key: Key::Char('c'),
                modifiers: trimasel_conversion::Modifiers {
                    ctrl: true,
                    ..Default::default()
                },
            },
            now,
        );
        controller.send_key(
            KeyStroke {
                key: Key::Space,
                modifiers: trimasel_conversion::Modifiers {
                    alt: true,
                    ..Default::default()
                },
            },
            now,
        );
        assert_eq!(*events.lock().unwrap(), [SinkEvent::Text("he".into())]);
        assert_eq!(controller.undelivered(), "llo");
        assert_eq!(controller.view().preview.context, "he");
        assert!(delivered_keys.lock().unwrap().is_empty());

        // 3. Unconsumed printable keys while text is waiting queue in order
        //    behind the waiting text instead of forwarding ahead of it.
        controller.send_key(Key::Space.into(), now);
        controller.send_key(Key::Char('!').into(), now);
        assert_eq!(*events.lock().unwrap(), [SinkEvent::Text("he".into())]);
        assert_eq!(controller.undelivered(), "llo !");
        assert!(delivered_keys.lock().unwrap().is_empty());

        // Retrying delivers the queued suffix in order and updates context.
        let layout = Layout::standard();
        controller.activate(&layout, Target::PanelButton(0), now);
        assert_eq!(
            *events.lock().unwrap(),
            [
                SinkEvent::Text("he".into()),
                SinkEvent::Text("llo !".into())
            ]
        );
        assert!(controller.undelivered().is_empty());
        assert_eq!(controller.view().preview.context, "hello !");
        assert!(controller.view().panel.is_none());

        // 4. An unconsumed printable key queued during private mode keeps the
        //    waiting buffer private so retry never leaks into the preview.
        *block_text_after.lock().unwrap() = Some(0);
        controller.send_key(Key::Tab.into(), now);
        assert_eq!(controller.undelivered(), "hello");
        control.set_private(true);
        controller.send_key(Key::Char('?').into(), now);
        assert_eq!(controller.undelivered(), "hello?");
        control.set_private(false);
        let notice = controller
            .view()
            .panel
            .expect("waiting notice stays visible")
            .lines
            .join("\n");
        assert!(!notice.contains("hello") && !notice.contains('?'));
        controller.activate(&layout, Target::PanelButton(0), now);
        assert!(controller.undelivered().is_empty());
        assert_eq!(controller.view().preview.context, "hello !");
    }

    #[test]
    fn engine_host_stops_unclaimed_background_engine_on_drop() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::mpsc::{self, Sender};

        struct StopTrackingEngine {
            inner: AsciiFallbackEngine,
            started: Option<Sender<()>>,
            stopped: Option<Sender<()>>,
            stops: Arc<AtomicUsize>,
        }

        impl ConversionEngine for StopTrackingEngine {
            fn flavor(&self) -> trimasel_conversion::EngineFlavor {
                self.inner.flavor()
            }
            fn start(&mut self) -> EngineResult<()> {
                let res = self.inner.start();
                if let Some(tx) = self.started.take() {
                    let _ = tx.send(());
                }
                res
            }
            fn stop(&mut self) {
                self.inner.stop();
                self.stops.fetch_add(1, Ordering::SeqCst);
                if let Some(tx) = self.stopped.take() {
                    let _ = tx.send(());
                }
            }
            fn health(&self) -> EngineHealth {
                self.inner.health()
            }
            fn capabilities(&self) -> trimasel_conversion::EngineCapabilities {
                self.inner.capabilities()
            }
            fn create_session(&mut self) -> EngineResult<SessionHandle> {
                self.inner.create_session()
            }
            fn delete_session(&mut self, session: SessionHandle) -> EngineResult<()> {
                self.inner.delete_session(session)
            }
            fn send_key(
                &mut self,
                session: SessionHandle,
                key: KeyStroke,
            ) -> EngineResult<ConversionState> {
                self.inner.send_key(session, key)
            }
            fn send_action(
                &mut self,
                session: SessionHandle,
                action: EngineAction,
            ) -> EngineResult<ConversionState> {
                self.inner.send_action(session, action)
            }
            fn set_context(
                &mut self,
                session: SessionHandle,
                preceding: &str,
                following: &str,
            ) -> EngineResult<()> {
                self.inner.set_context(session, preceding, following)
            }
            fn next_async_delay(&self, session: SessionHandle) -> Option<Duration> {
                self.inner.next_async_delay(session)
            }
            fn poll_async(
                &mut self,
                session: SessionHandle,
            ) -> EngineResult<Option<ConversionState>> {
                self.inner.poll_async(session)
            }
            fn clear_user_history(&mut self) -> EngineResult<()> {
                self.inner.clear_user_history()
            }
        }

        // 1. Dropping EngineHost while background startup is still running must
        //    stop the started engine once startup completes.
        let (release_tx, release_rx) = mpsc::channel();
        let (started_tx, started_rx) = mpsc::channel();
        let (stopped_tx, stopped_rx) = mpsc::channel();
        let stops = Arc::new(AtomicUsize::new(0));
        let stops_bg = Arc::clone(&stops);
        let mut host = EngineHost::start_in_background(move || {
            let _ = release_rx.recv();
            Box::new(StopTrackingEngine {
                inner: AsciiFallbackEngine::new(),
                started: Some(started_tx),
                stopped: Some(stopped_tx),
                stops: stops_bg,
            })
        });
        assert!(host.is_starting());
        assert!(!host.poll_start());
        drop(host);
        release_tx.send(()).unwrap();
        started_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("background engine started");
        stopped_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("unclaimed background engine must be stopped when host was dropped");
        assert_eq!(stops.load(Ordering::SeqCst), 1);

        // 2. Dropping EngineHost after startup finished and queued the engine,
        //    but before poll_start swaps it in, must stop the queued engine
        //    synchronously during Drop.
        let stops = Arc::new(AtomicUsize::new(0));
        let stops_bg = Arc::clone(&stops);
        let host = EngineHost::start_in_background(move || {
            Box::new(StopTrackingEngine {
                inner: AsciiFallbackEngine::new(),
                started: None,
                stopped: None,
                stops: stops_bg,
            })
        });
        let slot = Arc::clone(host.pending.as_ref().expect("pending slot"));
        let deadline = Instant::now() + Duration::from_secs(5);
        while !matches!(
            *slot.lock().unwrap_or_else(PoisonError::into_inner),
            PendingEngine::Ready(_)
        ) {
            assert!(Instant::now() < deadline, "background engine did not queue");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(stops.load(Ordering::SeqCst), 0);
        drop(host);
        assert_eq!(stops.load(Ordering::SeqCst), 1);

        // 3. Once poll_start claims the engine, dropping EngineHost leaves
        //    its lifecycle to the caller (matching EngineHost::ready).
        let stops = Arc::new(AtomicUsize::new(0));
        let stops_bg = Arc::clone(&stops);
        let mut host = EngineHost::start_in_background(move || {
            Box::new(StopTrackingEngine {
                inner: AsciiFallbackEngine::new(),
                started: None,
                stopped: None,
                stops: stops_bg,
            })
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        while !host.poll_start() {
            assert!(
                Instant::now() < deadline,
                "background engine did not swap in"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(!host.is_starting());
        assert!(!host.poll_start());
        drop(host);
        assert_eq!(stops.load(Ordering::SeqCst), 0);

        // 4. If the background thread panics, poll_start clears the starting
        //    state and leaves the host on direct input.
        let mut host = EngineHost::start_in_background(|| -> Box<dyn ConversionEngine> {
            panic!("simulated startup failure");
        });
        let slot = Arc::clone(host.pending.as_ref().expect("pending slot"));
        let deadline = Instant::now() + Duration::from_secs(5);
        while !matches!(
            *slot.lock().unwrap_or_else(PoisonError::into_inner),
            PendingEngine::Failed
        ) {
            assert!(Instant::now() < deadline, "panic was not recorded");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(!host.poll_start());
        assert!(!host.is_starting());
        assert_eq!(host.status(), EngineStatus::Direct);

        // 5. If the background thread panics after EngineHost was dropped, the
        //    Cancelled state is preserved without poisoning the slot.
        let (panic_tx, panic_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let host = EngineHost::start_in_background(move || -> Box<dyn ConversionEngine> {
            struct Notify(Sender<()>);
            impl Drop for Notify {
                fn drop(&mut self) {
                    let _ = self.0.send(());
                }
            }
            let _notify = Notify(done_tx);
            let _ = panic_rx.recv();
            panic!("simulated panic after drop");
        });
        let slot = Arc::clone(host.pending.as_ref().expect("pending slot"));
        drop(host);
        panic_tx.send(()).unwrap();
        done_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("background thread unwound");
        let deadline = Instant::now() + Duration::from_secs(5);
        while Arc::strong_count(&slot) > 1 {
            assert!(Instant::now() < deadline, "background thread did not exit");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(matches!(
            *slot.lock().expect("slot must not be poisoned"),
            PendingEngine::Cancelled
        ));
    }
}

#[test]
fn review_waits_for_idle_and_requires_a_fresh_explicit_choice() {
    let sink = RecordingSink::new();
    let events = sink.handle();
    let mut c = KeyboardController::new(
        EngineHost::ready(Box::new(AsciiFallbackEngine::new())),
        Box::new(sink),
    );
    let control = ModelessControl::new();
    c.set_modeless_control(control.clone());
    let (tx, rx) = std::sync::mpsc::channel();
    c.set_review_queue(rx, true);
    let now = Instant::now();
    let layout = Layout::standard();
    let text = " 受信した文💬 ".repeat(100);
    tx.send(text.clone()).unwrap();
    tx.send("破棄する文".into()).unwrap();
    control.set_private(true);
    c.poll(now, false);
    assert!(!c.panel_open());
    control.set_private(false);
    c.state
        .preedit
        .segments
        .push(trimasel_conversion::PreeditSegment {
            text: "雨".into(),
            reading: None,
            style: SegmentStyle::Highlight,
        });
    c.poll(now, false);
    assert!(!c.panel_open());
    c.state.preedit.segments.clear();
    c.poll(now, false);
    assert!(c.panel_open());
    assert!(!format!("{c:?}").contains("受信した文"));
    assert!(!c.view().panel.unwrap().buttons[0].enabled);
    c.activate(&layout, Target::PanelButton(0), now);
    assert!(events.lock().unwrap().is_empty());
    control.set_private(true);
    assert!(c.view().panel.is_none());
    control.set_private(false);
    for _ in 0..30 {
        if c.view().panel.unwrap().buttons[0].enabled {
            break;
        }
        let before = c.retry_notice();
        c.activate(&layout, Target::PanelButton(3), now);
        assert_ne!(before, c.retry_notice());
    }
    c.activate(&layout, Target::PanelButton(0), now);
    assert!(!c.panel_open());
    c.poll(now, false);
    assert!(c.panel_open());
    c.activate(&layout, Target::PanelButton(1), now);
    assert!(!c.panel_open());
    assert_eq!(*events.lock().unwrap(), [SinkEvent::Text(text)]);
}

#[test]
fn review_controls_never_reach_the_sink_even_on_the_last_page() {
    let sink = RecordingSink::new();
    let events = sink.handle();
    let mut c = KeyboardController::new(
        EngineHost::ready(Box::new(AsciiFallbackEngine::new())),
        Box::new(sink),
    );
    let (tx, rx) = std::sync::mpsc::channel();
    c.set_review_queue(rx, true);
    let layout = Layout::standard();
    let now = Instant::now();
    for text in [
        "投稿\n",
        "前\t後",
        "前\r\n後",
        "\r先頭",
        "末尾\0",
        "前\u{1b}後",
        "前\u{7f}後",
        "前\u{85}後",
        "前\u{2028}後",
        "前\u{2029}後",
        &format!("先頭\n{}", "長い文".repeat(200)),
    ] {
        tx.send(text.to_owned()).unwrap();
        c.poll(now, false);
        loop {
            let panel = c.view().panel.unwrap();
            assert!(!panel.buttons[0].enabled, "{text:?}");
            assert_eq!(panel.title, "ASTAROT：確認のみ");
            assert!(panel.buttons[1].enabled);
            c.activate(&layout, Target::PanelButton(0), now);
            assert_eq!(c.view().panel.as_ref(), Some(&panel));
            assert!(events.lock().unwrap().is_empty());
            if !panel.buttons[3].enabled {
                break;
            }
            c.activate(&layout, Target::PanelButton(3), now);
            assert_ne!(c.view().panel.unwrap().note, panel.note);
        }
        c.activate(&layout, Target::PanelButton(1), now);
        assert!(!c.panel_open());
    }
    tx.send("送信可 👩‍💻".into()).unwrap();
    c.poll(now, false);
    assert!(c.view().panel.unwrap().buttons[0].enabled);
    c.activate(&layout, Target::PanelButton(0), now);
    assert_eq!(
        *events.lock().unwrap(),
        [SinkEvent::Text("送信可 👩‍💻".into())]
    );
}
