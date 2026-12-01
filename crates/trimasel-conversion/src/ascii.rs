//! Direct ASCII input used while Japanese conversion is unavailable.

use std::collections::HashSet;

use crate::engine::ConversionEngine;
use crate::types::{
    AsyncDelay, ConversionState, EngineAction, EngineCapabilities, EngineError, EngineFlavor,
    EngineHealth, EngineResult, Key, KeyStroke, SessionHandle,
};

/// An engine without conversion: printable keys are committed as typed.
///
/// Keys it does not handle (`Enter`, `Backspace`, arrows, ...) come back with
/// `consumed == false`, so the caller sends them to the target field
/// unchanged. No key is dropped.
#[derive(Debug, Default)]
pub struct AsciiFallbackEngine {
    sessions: HashSet<u64>,
    next_session: u64,
}

impl AsciiFallbackEngine {
    pub fn new() -> Self {
        Self::default()
    }

    fn check(&self, session: SessionHandle) -> EngineResult<()> {
        if self.sessions.contains(&session.0) {
            Ok(())
        } else {
            Err(EngineError::UnknownSession(session))
        }
    }
}

impl ConversionEngine for AsciiFallbackEngine {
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
        self.next_session += 1;
        self.sessions.insert(self.next_session);
        Ok(SessionHandle(self.next_session))
    }

    fn delete_session(&mut self, session: SessionHandle) -> EngineResult<()> {
        self.check(session)?;
        self.sessions.remove(&session.0);
        Ok(())
    }

    fn set_context(&mut self, session: SessionHandle, _: &str, _: &str) -> EngineResult<()> {
        self.check(session)
    }

    fn send_key(
        &mut self,
        session: SessionHandle,
        key: KeyStroke,
    ) -> EngineResult<ConversionState> {
        self.check(session)?;
        let committed = match key.key {
            _ if key.modifiers.ctrl || key.modifiers.alt => None,
            Key::Char(c) if !c.is_control() => Some(c.to_string()),
            Key::Space => Some(" ".to_owned()),
            _ => None,
        };
        Ok(ConversionState {
            consumed: committed.is_some(),
            committed,
            ..ConversionState::default()
        })
    }

    fn send_action(
        &mut self,
        session: SessionHandle,
        _action: EngineAction,
    ) -> EngineResult<ConversionState> {
        self.check(session)?;
        // There is never a composition to act on.
        Ok(ConversionState::default())
    }

    fn next_async_delay(&self, _: SessionHandle) -> Option<AsyncDelay> {
        None
    }

    fn poll_async(&mut self, session: SessionHandle) -> EngineResult<Option<ConversionState>> {
        self.check(session)?;
        Ok(None)
    }

    fn clear_user_history(&mut self) -> EngineResult<()> {
        // Direct ASCII input keeps no learning data.
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Modifiers;

    #[test]
    fn printable_keys_commit_immediately() {
        let mut engine = AsciiFallbackEngine::new();
        let s = engine.create_session().unwrap();
        let out = engine.send_key(s, 'a'.into()).unwrap();
        assert_eq!(out.committed.as_deref(), Some("a"));
        assert!(out.consumed);
        let out = engine.send_key(s, Key::Space.into()).unwrap();
        assert_eq!(out.committed.as_deref(), Some(" "));
    }

    #[test]
    fn control_keys_pass_through() {
        let mut engine = AsciiFallbackEngine::new();
        let s = engine.create_session().unwrap();
        for key in [Key::Enter, Key::Backspace, Key::Left] {
            let out = engine.send_key(s, key.into()).unwrap();
            assert!(!out.consumed, "{key:?}");
            assert!(out.committed.is_none());
        }
        let ctrl_a = KeyStroke {
            key: Key::Char('a'),
            modifiers: Modifiers {
                ctrl: true,
                ..Modifiers::default()
            },
        };
        assert!(!engine.send_key(s, ctrl_a).unwrap().consumed);
    }

    #[test]
    fn unknown_session_is_rejected() {
        let mut engine = AsciiFallbackEngine::new();
        assert_eq!(
            engine.send_key(SessionHandle(9), 'a'.into()),
            Err(EngineError::UnknownSession(SessionHandle(9)))
        );
    }
}
