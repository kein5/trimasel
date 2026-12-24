//! A small composing engine for protocol tests and the headless host.
//!
//! [`EchoEngine`] does no kana-kanji conversion. It holds typed characters
//! as a composition, "converts" on `Space` by switching the text to upper
//! case, commits on `Enter`, and records every call it receives so tests can
//! check what reached the conversion boundary (for example that a password
//! field sends nothing).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use trimasel_conversion::{
    AsyncDelay, ConversionEngine, ConversionState, EngineAction, EngineCapabilities, EngineError,
    EngineFlavor, EngineHealth, EngineResult, FieldHint, Key, KeyStroke, Preedit, PreeditSegment,
    SegmentStyle, SessionHandle,
};

/// One call that reached the engine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineCall {
    CreateSession(SessionHandle),
    DeleteSession(SessionHandle),
    SetContext {
        session: SessionHandle,
        preceding: String,
        following: String,
    },
    Key(SessionHandle, KeyStroke),
    Action(SessionHandle, EngineAction),
}

/// Shared record of engine calls.
pub type EngineLog = Arc<Mutex<Vec<EngineCall>>>;

/// Shared record of the field kinds the server passed with
/// `set_field_hint`, kept apart from [`EngineLog`].
pub type HintLog = Arc<Mutex<Vec<(SessionHandle, FieldHint)>>>;

#[derive(Debug, Default)]
struct Composition {
    text: String,
    converted: bool,
}

/// The test engine. See the module documentation.
#[derive(Debug, Default)]
pub struct EchoEngine {
    log: EngineLog,
    hints: HintLog,
    private: Arc<AtomicBool>,
    sessions: HashMap<u64, Composition>,
    next: u64,
}

impl EchoEngine {
    pub fn new() -> Self {
        Self::default()
    }

    /// The shared call log.
    pub fn log(&self) -> EngineLog {
        Arc::clone(&self.log)
    }

    /// The field kinds received so far.
    pub fn hints(&self) -> HintLog {
        Arc::clone(&self.hints)
    }

    /// Shared handle to toggle manual private mode in tests.
    pub fn private_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.private)
    }

    fn record(&self, call: EngineCall) {
        self.log
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(call);
    }

    fn comp(&mut self, session: SessionHandle) -> EngineResult<&mut Composition> {
        self.sessions
            .get_mut(&session.0)
            .ok_or(EngineError::UnknownSession(session))
    }

    fn state(c: &Composition, consumed: bool, committed: Option<String>) -> ConversionState {
        let segments = if c.text.is_empty() {
            Vec::new()
        } else {
            vec![PreeditSegment {
                text: c.text.clone(),
                reading: None,
                style: if c.converted {
                    SegmentStyle::Highlight
                } else {
                    SegmentStyle::Underline
                },
            }]
        };
        ConversionState {
            committed,
            preedit: Preedit {
                segments,
                cursor: c.text.chars().count(),
            },
            consumed,
            ..ConversionState::default()
        }
    }

    fn commit(c: &mut Composition) -> ConversionState {
        let text = std::mem::take(&mut c.text);
        c.converted = false;
        Self::state(c, true, Some(text))
    }
}

impl ConversionEngine for EchoEngine {
    fn flavor(&self) -> EngineFlavor {
        EngineFlavor::AsciiFallback
    }

    fn start(&mut self) -> EngineResult<()> {
        Ok(())
    }

    fn stop(&mut self) {
        self.sessions.clear();
    }

    fn health(&self) -> EngineHealth {
        EngineHealth::Ready
    }

    fn capabilities(&self) -> EngineCapabilities {
        EngineCapabilities::default()
    }

    fn create_session(&mut self) -> EngineResult<SessionHandle> {
        self.next += 1;
        let h = SessionHandle(self.next);
        self.sessions.insert(h.0, Composition::default());
        self.record(EngineCall::CreateSession(h));
        Ok(h)
    }

    fn delete_session(&mut self, session: SessionHandle) -> EngineResult<()> {
        self.record(EngineCall::DeleteSession(session));
        self.sessions
            .remove(&session.0)
            .map(|_| ())
            .ok_or(EngineError::UnknownSession(session))
    }

    fn set_field_hint(&mut self, session: SessionHandle, hint: FieldHint) -> EngineResult<()> {
        self.comp(session)?;
        self.hints
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((session, hint));
        Ok(())
    }

    fn is_private(&self) -> bool {
        self.private.load(Ordering::SeqCst)
    }

    fn set_context(
        &mut self,
        session: SessionHandle,
        preceding_text: &str,
        following_text: &str,
    ) -> EngineResult<()> {
        self.record(EngineCall::SetContext {
            session,
            preceding: preceding_text.to_owned(),
            following: following_text.to_owned(),
        });
        self.comp(session).map(|_| ())
    }

    fn send_key(
        &mut self,
        session: SessionHandle,
        key: KeyStroke,
    ) -> EngineResult<ConversionState> {
        self.record(EngineCall::Key(session, key));
        let private = self.private.load(Ordering::SeqCst);
        let c = self.comp(session)?;
        if private {
            c.text.clear();
            c.converted = false;
            if key.modifiers.ctrl || key.modifiers.alt {
                return Ok(Self::state(c, false, None));
            }
            return Ok(match key.key {
                Key::Char(ch) if !ch.is_control() => Self::state(c, true, Some(ch.to_string())),
                Key::Space => Self::state(c, true, Some(" ".into())),
                _ => Self::state(c, false, None),
            });
        }
        let composing = !c.text.is_empty();
        if key.modifiers.ctrl || key.modifiers.alt {
            return Ok(Self::state(c, false, None));
        }
        Ok(match key.key {
            Key::Char(ch) if !ch.is_control() => {
                c.text.push(ch);
                c.converted = false;
                Self::state(c, true, None)
            }
            Key::Space if composing => {
                c.text = c.text.to_uppercase();
                c.converted = true;
                Self::state(c, true, None)
            }
            Key::Enter if composing => Self::commit(c),
            Key::Backspace if composing => {
                c.text.pop();
                c.converted = false;
                Self::state(c, true, None)
            }
            Key::Escape if composing => {
                c.text.clear();
                c.converted = false;
                Self::state(c, true, None)
            }
            _ => Self::state(c, composing, None),
        })
    }

    fn send_action(
        &mut self,
        session: SessionHandle,
        action: EngineAction,
    ) -> EngineResult<ConversionState> {
        self.record(EngineCall::Action(session, action.clone()));
        let c = self.comp(session)?;
        Ok(match action {
            EngineAction::Submit => Self::commit(c),
            EngineAction::Revert | EngineAction::ResetContext => {
                c.text.clear();
                c.converted = false;
                Self::state(c, true, None)
            }
            EngineAction::Convert => {
                c.text = c.text.to_uppercase();
                c.converted = !c.text.is_empty();
                Self::state(c, true, None)
            }
            _ => Self::state(c, true, None),
        })
    }

    fn clear_user_history(&mut self) -> EngineResult<()> {
        // The test engine keeps no learning data.
        Ok(())
    }

    fn next_async_delay(&self, _: SessionHandle) -> Option<AsyncDelay> {
        None
    }

    fn poll_async(&mut self, _: SessionHandle) -> EngineResult<Option<ConversionState>> {
        Ok(None)
    }
}
