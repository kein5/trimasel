//! The `ConversionEngine` trait and the optional `ZenzExtension` capability.

use std::time::Duration;

use crate::types::{
    AsyncDelay, CandidateId, ConversionState, EngineAction, EngineCapabilities, EngineError,
    EngineFlavor, EngineHealth, EngineResult, FieldHint, KeyStroke, SessionHandle,
};

/// TRIMASEL's internal conversion boundary (design Section 4.4).
///
/// Everything above this trait (keyboard UI, no-mode-switch layer, delivery)
/// talks only to this trait. Backends: `MozcIpcBackend` for Mozkey and for
/// upstream `google/mozc` (D9, D14), and `AsciiFallbackEngine` for direct
/// ASCII input when conversion is unavailable.
pub trait ConversionEngine: Send {
    /// Server family behind this engine.
    fn flavor(&self) -> EngineFlavor;

    /// Starts the backend. Calling `start` on a running engine is a no-op.
    fn start(&mut self) -> EngineResult<()>;

    /// Stops the backend and releases its sessions. `SharedEngine` keeps
    /// caller handles and reopens backend sessions on demand.
    fn stop(&mut self);

    /// Current health for the status indicator.
    fn health(&self) -> EngineHealth;

    /// A server failed and no further automatic restart is scheduled.
    /// Direct input alone, warm-up and an intentional stop do not qualify.
    fn needs_manual_restart(&self) -> bool {
        false
    }

    /// What this engine can do.
    fn capabilities(&self) -> EngineCapabilities;

    /// Creates a conversion session.
    fn create_session(&mut self) -> EngineResult<SessionHandle>;

    /// Deletes a conversion session.
    fn delete_session(&mut self, session: SessionHandle) -> EngineResult<()>;

    /// Sets the text around the cursor of the target field. The engine sends
    /// it with subsequent key and command requests in this session (Mozc
    /// `Input.context.preceding_text` / `following_text`), so Mozc's context
    /// converter and Zenz can use it. Pass empty strings to clear it.
    fn set_context(
        &mut self,
        session: SessionHandle,
        preceding_text: &str,
        following_text: &str,
    ) -> EngineResult<()>;

    /// Tells the engine what kind of field `session` types into. Conversion
    /// backends ignore it (the default). The no-mode-switch layer above a
    /// backend uses it: `ascii_preferred` keeps tokens English, and direct
    /// or private fields never reach conversion or learning.
    fn set_field_hint(&mut self, _session: SessionHandle, _hint: FieldHint) -> EngineResult<()> {
        Ok(())
    }

    /// `true` while manual private typing is on. Conversion backends return
    /// `false` (the default); the no-mode-switch layer above a backend
    /// reports its private switch so the local protocol server never keeps
    /// or replays secrets typed while it is on.
    fn is_private(&self) -> bool {
        false
    }

    /// Tells the engine that the target field received a key it had left
    /// unused (`consumed == false`), such as `Backspace` with nothing
    /// composed. Conversion backends ignore it (the default). The
    /// no-mode-switch layer above a backend keeps its record of the text
    /// before the cursor in step. A caller that reports the field's real
    /// text with [`set_context`](Self::set_context) does not call it.
    fn key_delivered(&mut self, _session: SessionHandle, _key: KeyStroke) -> EngineResult<()> {
        Ok(())
    }

    /// Tells the engine that `text`, the end of what it committed, never
    /// reached the target field and will not be sent again. Conversion
    /// backends ignore it (the default). The no-mode-switch layer above a
    /// backend takes the text out of its record of the text before the
    /// cursor. As with [`key_delivered`](Self::key_delivered), a caller
    /// that reports the field's real text does not call it.
    fn text_discarded(&mut self, _session: SessionHandle, _text: &str) -> EngineResult<()> {
        Ok(())
    }

    /// Sends one key stroke.
    fn send_key(&mut self, session: SessionHandle, key: KeyStroke)
    -> EngineResult<ConversionState>;

    /// Sends one explicit action.
    fn send_action(
        &mut self,
        session: SessionHandle,
        action: EngineAction,
    ) -> EngineResult<ConversionState>;

    /// Time until a pending asynchronous update (for example Zenz rescoring)
    /// should be polled, or `None` when nothing is pending.
    fn next_async_delay(&self, session: SessionHandle) -> Option<AsyncDelay>;

    /// Runs the pending asynchronous step if it is due. Returns the new state
    /// when the step changed something the UI shows, `None` otherwise.
    /// A deleted handle returns [`EngineError::UnknownSession`].
    fn poll_async(&mut self, session: SessionHandle) -> EngineResult<Option<ConversionState>>;

    /// Optional Zenz capability. `None` for backends without Zenz.
    fn zenz(&mut self) -> Option<&mut dyn ZenzExtension> {
        None
    }

    /// Deletes the learning data the backend keeps on your PC (for Mozc:
    /// user history and user prediction in the isolated profile). Used by
    /// "Clear learning history" (design Section 5.4). Backends that keep no
    /// learning data return `Ok`; the default reports `Unsupported` so a
    /// caller never assumes data was cleared when it was not.
    fn clear_user_history(&mut self) -> EngineResult<()> {
        Err(EngineError::Unsupported("clear_user_history"))
    }

    /// Selects `candidate` for the focused segment and commits the whole
    /// composition.
    fn commit_candidate(
        &mut self,
        session: SessionHandle,
        candidate: CandidateId,
    ) -> EngineResult<ConversionState> {
        let selected = self.send_action(session, EngineAction::SelectCandidate(candidate))?;
        let mut submitted = self.send_action(session, EngineAction::Submit)?;
        if submitted.committed.is_none() {
            submitted.committed = selected.committed;
        }
        Ok(submitted)
    }

    /// Cancels conversion and discards the composition.
    fn revert(&mut self, session: SessionHandle) -> EngineResult<ConversionState> {
        self.send_action(session, EngineAction::Revert)
    }

    /// Discards the composition, conversion history, and surrounding context
    /// of the session.
    fn reset(&mut self, session: SessionHandle) -> EngineResult<ConversionState> {
        self.set_context(session, "", "")?;
        self.send_action(session, EngineAction::ResetContext)
    }

    /// Repeatedly polls asynchronous updates until none is pending or
    /// `limit` has passed, sleeping between polls. Returns the last state the
    /// engine reported, if any. Intended for headless use and tests; the UI
    /// loop polls from its own timer instead.
    fn settle_async(
        &mut self,
        session: SessionHandle,
        limit: Duration,
    ) -> EngineResult<Option<ConversionState>> {
        let start = std::time::Instant::now();
        let mut last = None;
        while let Some(delay) = self.next_async_delay(session) {
            if limit
                .checked_sub(start.elapsed())
                .is_none_or(|left| delay > left)
            {
                break;
            }
            std::thread::sleep(delay);
            if let Some(state) = self.poll_async(session)? {
                last = Some(state);
            }
        }
        Ok(last)
    }
}

/// How the conversion server uses its word history.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HistoryMode {
    #[default]
    Learn,
    ReadOnly,
    Off,
}

/// Conversion settings applied together through Mozkey's Zenz extension.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ZenzSettings {
    pub history: HistoryMode,
    /// Live conversion can also be used without Zenz.
    pub live_conversion: bool,
    /// Turns Zenz live correction on.
    pub enabled: bool,
    /// Zenz feedback learning (records accepted corrections on disk). Off by
    /// default by maintainer decision (Issue #5, 2026-12-01).
    pub feedback_learning: bool,
    /// Debounce after the last key before Zenz runs. `None` keeps the
    /// server value (default 700 ms in Mozkey `v1.4.0`).
    pub debounce: Option<Duration>,
}

/// Optional capability of backends that provide Zenz (design Section 4.4).
pub trait ZenzExtension {
    /// Current Zenz settings as last applied to the server.
    fn zenz_settings(&self) -> ZenzSettings;

    /// Applies Zenz settings to the server.
    fn apply_zenz_settings(&mut self, settings: &ZenzSettings) -> crate::EngineResult<()>;
}
