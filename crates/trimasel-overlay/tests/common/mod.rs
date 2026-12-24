//! Test doubles for the headless overlay tests.

#![allow(dead_code)]

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use trimasel_conversion::{
    AsyncDelay, Candidate, CandidateId, CandidateList, ConversionEngine, ConversionState,
    EngineAction, EngineCapabilities, EngineError, EngineFlavor, EngineHealth, EngineResult, Key,
    KeyStroke, Preedit, PreeditSegment, SegmentStyle, SessionHandle,
};
use trimasel_overlay::{
    EngineHost, KeyboardController, OverlayApp, RecordingSink, Settings, SettingsFile, SinkEvent,
    TickOutcome,
};
use trimasel_ui::{NoFonts, Renderer, Target};
use trimasel_vr::{Hand, MockVrBackend};

/// Calls the engine received, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineCall {
    Key(KeyStroke),
    Action(EngineAction),
}

/// Space produces a fixed candidate list. A delayed update can reorder
/// or withdraw the candidates.
pub struct FakeEngine {
    pub calls: Arc<Mutex<Vec<EngineCall>>>,
    buffer: String,
    converting: bool,
    candidates: Vec<String>,
    focused: usize,
    async_after: Option<Duration>,
    withdraw_candidates: bool,
    /// An asynchronous update is waiting. Timing comes from the
    /// controller's clock: it polls after `next_async_delay`.
    async_pending: bool,
}

impl FakeEngine {
    pub fn new() -> (Self, Arc<Mutex<Vec<EngineCall>>>) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        (
            Self {
                calls: calls.clone(),
                buffer: String::new(),
                converting: false,
                candidates: Vec::new(),
                focused: 0,
                async_after: None,
                withdraw_candidates: false,
                async_pending: false,
            },
            calls,
        )
    }

    /// After a conversion, reorder the candidates asynchronously.
    pub fn with_async_reorder(mut self, after: Duration) -> Self {
        self.async_after = Some(after);
        self
    }

    pub fn with_async_withdrawal(mut self, after: Duration) -> Self {
        self.async_after = Some(after);
        self.withdraw_candidates = true;
        self
    }

    fn state(&self, committed: Option<String>, consumed: bool) -> ConversionState {
        let segments = if self.buffer.is_empty() {
            Vec::new()
        } else if self.converting {
            vec![PreeditSegment {
                text: self.candidates[self.focused].clone(),
                reading: Some(self.buffer.clone()),
                style: SegmentStyle::Highlight,
            }]
        } else {
            vec![PreeditSegment {
                text: self.buffer.clone(),
                reading: None,
                style: SegmentStyle::Underline,
            }]
        };
        let cursor = segments.first().map_or(0, |s| s.text.chars().count());
        ConversionState {
            committed,
            preedit: Preedit { segments, cursor },
            candidates: self.converting.then(|| CandidateList {
                candidates: self
                    .candidates
                    .iter()
                    .enumerate()
                    .map(|(i, t)| Candidate {
                        id: CandidateId(i as i32),
                        text: t.clone(),
                        annotation: None,
                    })
                    .collect(),
                focused: Some(self.focused),
                total: self.candidates.len(),
            }),
            consumed,
            async_pending: self.async_pending,
            zenz_applied: false,
        }
    }

    fn commit(&mut self) -> Option<String> {
        if self.buffer.is_empty() {
            return None;
        }
        let text = if self.converting {
            self.candidates[self.focused].clone()
        } else {
            self.buffer.clone()
        };
        self.buffer.clear();
        self.converting = false;
        self.async_pending = false;
        Some(text)
    }
}

impl ConversionEngine for FakeEngine {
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
            zenz_rescoring: true,
            live_conversion: false,
            kana_kanji: true,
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

    fn send_key(&mut self, _: SessionHandle, key: KeyStroke) -> EngineResult<ConversionState> {
        self.calls.lock().unwrap().push(EngineCall::Key(key));
        Ok(match key.key {
            Key::Char(c) => {
                if self.converting {
                    let committed = self.commit();
                    self.buffer.push(c);
                    return Ok(self.state(committed, true));
                }
                self.buffer.push(c);
                self.state(None, true)
            }
            Key::Space if !self.buffer.is_empty() => {
                if self.converting {
                    self.focused = (self.focused + 1) % self.candidates.len();
                } else {
                    self.converting = true;
                    self.focused = 0;
                    let b = self.buffer.clone();
                    self.candidates = (0..9).map(|i| format!("{b}{i}")).collect();
                    self.async_pending = self.async_after.is_some();
                }
                self.state(None, true)
            }
            Key::Enter if !self.buffer.is_empty() => {
                let c = self.commit();
                self.state(c, true)
            }
            Key::Backspace if !self.buffer.is_empty() => {
                self.converting = false;
                self.buffer.pop();
                self.state(None, true)
            }
            _ => self.state(None, false),
        })
    }

    fn send_action(
        &mut self,
        _: SessionHandle,
        action: EngineAction,
    ) -> EngineResult<ConversionState> {
        self.calls
            .lock()
            .unwrap()
            .push(EngineCall::Action(action.clone()));
        match action {
            EngineAction::SelectCandidate(id) => {
                let i = id.0 as usize;
                if !self.converting || i >= self.candidates.len() {
                    return Err(EngineError::Rejected("bad candidate".into()));
                }
                self.focused = i;
                let c = self.commit();
                Ok(self.state(c, true))
            }
            EngineAction::Revert => {
                self.buffer.clear();
                self.converting = false;
                self.async_pending = false;
                Ok(self.state(None, true))
            }
            EngineAction::TransliterateHalfAscii => Ok(self.state(None, true)),
            _ => Ok(self.state(None, true)),
        }
    }

    fn next_async_delay(&self, _: SessionHandle) -> Option<AsyncDelay> {
        self.async_pending
            .then(|| self.async_after.unwrap_or_default())
    }

    fn poll_async(&mut self, _: SessionHandle) -> EngineResult<Option<ConversionState>> {
        match self.async_pending {
            true => {
                self.async_pending = false;
                if self.withdraw_candidates {
                    self.converting = false;
                    return Ok(Some(self.state(None, true)));
                }
                // "Rescoring" moves the last candidate to the front.
                if let Some(last) = self.candidates.pop() {
                    self.candidates.insert(0, last);
                }
                self.focused = 0;
                Ok(Some(self.state(None, true)))
            }
            _ => Ok(None),
        }
    }
}

/// An app over the mock backend with a fake engine and a recording sink.
pub struct Rig {
    pub app: OverlayApp<MockVrBackend>,
    pub calls: Arc<Mutex<Vec<EngineCall>>>,
    pub sink: Arc<Mutex<Vec<SinkEvent>>>,
    pub now: Instant,
}

pub const FRAME: Duration = Duration::from_millis(11);

impl Rig {
    pub fn new() -> Self {
        Self::with(Settings::default(), None, FakeEngine::new())
    }

    pub fn with(
        settings: Settings,
        settings_path: Option<std::path::PathBuf>,
        (engine, calls): (FakeEngine, Arc<Mutex<Vec<EngineCall>>>),
    ) -> Self {
        let sink = RecordingSink::new();
        let events = sink.handle();
        let controller =
            KeyboardController::new(EngineHost::ready(Box::new(engine)), Box::new(sink));
        Self::with_controller(settings, settings_path, controller, events, calls)
    }

    /// An app over the mock backend around a prepared controller.
    pub fn with_controller(
        settings: Settings,
        settings_path: Option<std::path::PathBuf>,
        controller: KeyboardController,
        events: Arc<Mutex<Vec<SinkEvent>>>,
        calls: Arc<Mutex<Vec<EngineCall>>>,
    ) -> Self {
        let settings_file = settings_path.map(|path| {
            let mut file = SettingsFile::new(path);
            let _ = file.load();
            file
        });
        let app = OverlayApp::new(
            MockVrBackend::new(),
            controller,
            Renderer::new(&NoFonts),
            settings,
            settings_file,
        )
        .expect("app starts");
        let mut rig = Self {
            app,
            calls,
            sink: events,
            now: Instant::now(),
        };
        rig.tick();
        rig
    }

    pub fn tick(&mut self) -> TickOutcome {
        self.now += FRAME;
        self.app.tick(self.now).expect("tick")
    }

    pub fn ticks(&mut self, n: usize) {
        for _ in 0..n {
            self.tick();
        }
    }

    /// Ticks for `ms` milliseconds of frames.
    pub fn run_ms(&mut self, ms: u64) {
        let n = ms.div_ceil(FRAME.as_millis() as u64);
        self.ticks(n as usize);
    }

    pub fn backend(&mut self) -> &mut MockVrBackend {
        self.app.backend_mut()
    }

    pub fn uv(&self, t: Target) -> [f32; 2] {
        let l = self.app.layout();
        l.point_to_uv(l.target_rect(t).center())
    }

    /// Points `hand` at `uv` on the keyboard and lets the smoothing settle.
    pub fn aim_uv(&mut self, hand: Hand, uv: [f32; 2]) {
        let kb = self.app.keyboard_overlay();
        assert!(self.backend().aim_at(hand, kb, uv), "keyboard has geometry");
        self.ticks(30);
    }

    pub fn aim(&mut self, hand: Hand, t: Target) {
        let uv = self.uv(t);
        self.aim_uv(hand, uv);
    }

    pub fn trigger(&mut self, hand: Hand, value: f32) {
        self.backend().set_trigger(hand, value);
        self.tick();
    }

    /// Aim, pull, release.
    pub fn click(&mut self, hand: Hand, t: Target) {
        self.aim(hand, t);
        self.trigger(hand, 1.0);
        self.trigger(hand, 0.0);
    }

    pub fn key(&self, c: char) -> Target {
        Target::Key(
            self.app
                .layout()
                .find_char(trimasel_ui::Layer::Letters, c)
                .unwrap(),
        )
    }

    pub fn kind(&self, kind: trimasel_ui::KeyKind) -> Target {
        Target::Key(
            self.app
                .layout()
                .find_key(trimasel_ui::Layer::Letters, kind)
                .unwrap(),
        )
    }

    pub fn calls(&self) -> Vec<EngineCall> {
        self.calls.lock().unwrap().clone()
    }

    pub fn typed(&self) -> String {
        self.calls()
            .into_iter()
            .filter_map(|c| match c {
                EngineCall::Key(KeyStroke {
                    key: Key::Char(ch), ..
                }) => Some(ch),
                _ => None,
            })
            .collect()
    }

    pub fn sink(&self) -> Vec<SinkEvent> {
        self.sink.lock().unwrap().clone()
    }

    pub fn preedit(&self) -> String {
        self.app.controller().state().preedit.text()
    }
}
