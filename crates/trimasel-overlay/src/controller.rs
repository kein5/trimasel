//! The keyboard controller: turns activated keys into calls across the
//! `ConversionEngine` boundary and keeps what the canvas shows.
//!
//! No conversion logic lives here. Keys become [`KeyStroke`]s or
//! [`EngineAction`]s, and the engine's [`ConversionState`] is mapped to the
//! view model. Keys the engine does not use (for example `Enter` with no
//! composition) go to the [`OutputSink`] unchanged.

use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use trimasel_conversion::{
    AsciiFallbackEngine, CandidateList, ConversionEngine, ConversionState, EngineAction,
    EngineHealth, EngineResult, Key, KeyStroke, SegmentStyle, SessionHandle,
};
use trimasel_ui::{
    CandidateView, DeliveryMode, EngineStatus, KeyKind, KeyboardView, Layer, Layout, PreviewView,
    SegmentLook, SegmentView, ShiftState, Target,
};

/// Where committed text and unused keys go. Generic mode (`SendInput`,
/// M4) and ASTAROT mode (local protocol, M5) implement it.
pub trait OutputSink {
    /// Text committed by the engine.
    fn commit_text(&mut self, text: &str);
    /// A key the engine did not use, such as `Enter` with no composition.
    fn forward_key(&mut self, key: KeyStroke);
}

/// One recorded sink call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SinkEvent {
    Text(String),
    Key(KeyStroke),
}

/// Records sink calls (tests and the M2 application, which has no text
/// delivery yet).
#[derive(Debug, Default)]
pub struct RecordingSink {
    pub events: std::sync::Arc<std::sync::Mutex<Vec<SinkEvent>>>,
}

impl RecordingSink {
    pub fn new() -> Self {
        Self::default()
    }

    /// A handle to read the events after the sink moved into a controller.
    pub fn handle(&self) -> std::sync::Arc<std::sync::Mutex<Vec<SinkEvent>>> {
        self.events.clone()
    }
}

impl OutputSink for RecordingSink {
    fn commit_text(&mut self, text: &str) {
        if let Ok(mut e) = self.events.lock() {
            e.push(SinkEvent::Text(text.to_owned()));
        }
    }

    fn forward_key(&mut self, key: KeyStroke) {
        if let Ok(mut e) = self.events.lock() {
            e.push(SinkEvent::Key(key));
        }
    }
}

/// Requests for the overlay application.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppCommand {
    Close,
    Recenter,
    CyclePlacement,
}

/// The conversion engine, possibly still starting on a background thread
/// (design Section 3.7: the keyboard opens immediately; keys typed during
/// warm-up are committed directly instead of being dropped).
pub struct EngineHost {
    engine: Box<dyn ConversionEngine>,
    pending: Option<Receiver<Box<dyn ConversionEngine>>>,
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
    /// until it is ready.
    pub fn start_in_background<F>(make: F) -> Self
    where
        F: FnOnce() -> Box<dyn ConversionEngine> + Send + 'static,
    {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("trimasel-engine-start".into())
            .spawn(move || {
                let mut engine = make();
                // ResilientEngine::start never fails; other engines report
                // their state through health().
                let _ = engine.start();
                let _ = tx.send(engine);
            })
            .expect("spawn engine start thread");
        let mut fallback = AsciiFallbackEngine::new();
        let _ = fallback.start();
        Self {
            engine: Box::new(fallback),
            pending: Some(rx),
        }
    }

    /// `true` while the real engine is still starting.
    pub fn is_starting(&self) -> bool {
        self.pending.is_some()
    }

    /// Swaps in the started engine when it is ready. Returns `true` when
    /// the engine changed.
    fn poll_start(&mut self) -> bool {
        let Some(rx) = &self.pending else {
            return false;
        };
        match rx.try_recv() {
            Ok(engine) => {
                self.engine.stop();
                self.engine = engine;
                self.pending = None;
                true
            }
            Err(TryRecvError::Empty) => false,
            Err(TryRecvError::Disconnected) => {
                // The start thread panicked; stay on direct input.
                self.pending = None;
                false
            }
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

/// Longest time candidates stay frozen under a hovering laser.
pub const HOVER_LOCK_MAX: Duration = Duration::from_millis(1500);
/// Window for a double press of Shift (caps lock).
const SHIFT_DOUBLE_PRESS: Duration = Duration::from_millis(450);
/// Characters of committed text kept as dimmed context in Generic mode.
const CONTEXT_CHARS: usize = 24;

/// Keyboard state and the bridge to the conversion engine.
#[derive(Debug)]
pub struct KeyboardController {
    host: EngineHost,
    session: Option<SessionHandle>,
    sink: SinkBox,
    state: ConversionState,
    /// Candidates on screen; may lag behind `state` while frozen.
    shown: Option<CandidateList>,
    frozen_since: Option<Instant>,
    async_due: Option<Instant>,
    shift: ShiftState,
    shift_pressed_at: Option<Instant>,
    layer: Layer,
    grid_open: bool,
    context: String,
    draft_kept: bool,
    delivery: DeliveryMode,
    last_error: Option<String>,
}

struct SinkBox(Box<dyn OutputSink>);

impl std::fmt::Debug for SinkBox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("OutputSink")
    }
}

fn candidate_texts(list: &Option<CandidateList>) -> Vec<&str> {
    list.as_ref()
        .map(|l| l.candidates.iter().map(|c| c.text.as_str()).collect())
        .unwrap_or_default()
}

impl KeyboardController {
    pub fn new(host: EngineHost, sink: Box<dyn OutputSink>) -> Self {
        Self {
            host,
            session: None,
            sink: SinkBox(sink),
            state: ConversionState::default(),
            shown: None,
            frozen_since: None,
            async_due: None,
            shift: ShiftState::Off,
            shift_pressed_at: None,
            layer: Layer::Letters,
            grid_open: false,
            context: String::new(),
            draft_kept: false,
            delivery: DeliveryMode::Generic,
            last_error: None,
        }
    }

    /// The last engine state.
    pub fn state(&self) -> &ConversionState {
        &self.state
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

    /// Sets the dimmed context text before the cursor (ASTAROT mode
    /// provides it in M5).
    pub fn set_context(&mut self, text: &str) {
        self.context = text.to_owned();
    }

    fn session(&mut self) -> EngineResult<SessionHandle> {
        if let Some(s) = self.session {
            return Ok(s);
        }
        let s = self.host.engine().create_session()?;
        self.session = Some(s);
        Ok(s)
    }

    /// Call when the keyboard closes: the draft stays in memory (D6).
    pub fn on_close(&mut self) {
        self.draft_kept = self.has_draft();
        self.grid_open = false;
        self.frozen_since = None;
        self.shown = self.state.candidates.clone();
    }

    /// Call when the keyboard opens again.
    pub fn on_open(&mut self) {
        self.draft_kept = self.has_draft();
    }

    /// `true` when digit keys pick candidates: a conversion with a focused
    /// segment is showing candidates.
    fn digits_select(&self) -> bool {
        self.state.preedit.focused_segment().is_some()
            && self
                .shown
                .as_ref()
                .is_some_and(|l| !l.candidates.is_empty())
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
                    self.sink.0.commit_text(text);
                    self.context.push_str(text);
                    let n = self.context.chars().count();
                    if n > CONTEXT_CHARS {
                        self.context = self.context.chars().skip(n - CONTEXT_CHARS).collect();
                    }
                }
                if !state.consumed
                    && let Some(k) = key
                {
                    self.sink.0.forward_key(k);
                    if k.key == Key::Enter {
                        // The field was submitted; its context is gone.
                        self.context.clear();
                    }
                }
                self.state = state;
                // A user action always shows the fresh candidates.
                self.shown = self.state.candidates.clone();
                self.frozen_since = None;
                if self.shown.is_none() {
                    self.grid_open = false;
                }
                if !self.has_draft() {
                    self.draft_kept = false;
                }
                self.last_error = None;
            }
            Err(e) => {
                // A stale session (for example after an engine swap) is
                // recreated on the next key.
                self.session = None;
                self.last_error = Some(e.to_string());
            }
        }
        self.schedule_async(now);
    }

    fn schedule_async(&mut self, now: Instant) {
        self.async_due = self
            .session
            .and_then(|s| self.host.engine().next_async_delay(s))
            .map(|d| now + d);
    }

    fn send_key(&mut self, key: KeyStroke, now: Instant) {
        let result = self
            .session()
            .and_then(|s| self.host.engine().send_key(s, key));
        self.apply(result, Some(key), now);
    }

    fn send_action(&mut self, action: EngineAction, now: Instant) {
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

    /// Runs the element the laser activated.
    pub fn activate(
        &mut self,
        layout: &Layout,
        target: Target,
        now: Instant,
    ) -> Option<AppCommand> {
        match target {
            Target::Key(i) => {
                let kind = layout.keys.get(i)?.kind(self.layer);
                match kind {
                    KeyKind::Char { base, shifted } => {
                        if self.layer == Layer::Letters
                            && self.digits_select()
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
                        // M2 shows the composition as half-width Latin; the
                        // two-way override with local learning is M3's
                        // decision layer above the engine boundary.
                        if self.has_draft() {
                            self.send_action(EngineAction::TransliterateHalfAscii, now);
                        }
                    }
                    KeyKind::Clear => {
                        if self.has_draft() {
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
                self.grid_open = !self.grid_open && self.shown.is_some();
                None
            }
            Target::DragBar => None,
            Target::Placement => Some(AppCommand::CyclePlacement),
            Target::Recenter => Some(AppCommand::Recenter),
            Target::Close => Some(AppCommand::Close),
        }
    }

    /// Per-frame work: swaps in the started engine and runs due
    /// asynchronous updates (such as Zenz rescoring). While
    /// `candidates_hovered` is `true`, a changed candidate list is held
    /// back (hover-lock) for up to [`HOVER_LOCK_MAX`].
    pub fn poll(&mut self, now: Instant, candidates_hovered: bool) {
        if self.host.poll_start() {
            // Direct input during warm-up never leaves a composition, so
            // nothing is lost by starting a fresh session.
            self.session = None;
            self.state = ConversionState::default();
            self.shown = None;
            self.async_due = None;
        }
        if self.async_due.is_some_and(|due| now >= due)
            && let Some(s) = self.session
        {
            match self.host.engine().poll_async(s) {
                Ok(Some(state)) => {
                    if let Some(text) = &state.committed {
                        self.sink.0.commit_text(text);
                    }
                    self.state = state;
                }
                Ok(None) => {}
                Err(e) => {
                    self.session = None;
                    self.last_error = Some(e.to_string());
                }
            }
            self.schedule_async(now);
        }
        // Hover-lock: keep the list under the laser still.
        if candidate_texts(&self.shown) != candidate_texts(&self.state.candidates)
            || self.shown.as_ref().map(|l| l.focused)
                != self.state.candidates.as_ref().map(|l| l.focused)
        {
            let since = *self.frozen_since.get_or_insert(now);
            let expired = now.saturating_duration_since(since) >= HOVER_LOCK_MAX;
            if !candidates_hovered || expired {
                self.shown = self.state.candidates.clone();
                self.frozen_since = None;
                if self.shown.is_none() {
                    self.grid_open = false;
                }
            }
        } else {
            self.frozen_since = None;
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
        KeyboardView {
            layer: self.layer,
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
            ..KeyboardView::default()
        }
    }
}
