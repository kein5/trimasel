//! Bounded restart with backoff, and graceful degradation to ASCII input.
//!
//! Design Section 3.7: when the conversion server crashes or stops
//! answering, TRIMASEL restarts it a bounded number of times with backoff.
//! While it is unavailable, typing continues as direct ASCII input and no
//! key is dropped.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::ascii::AsciiFallbackEngine;
use crate::engine::{ConversionEngine, ZenzExtension};
use crate::types::{
    AsyncDelay, CandidateId, ConversionState, EngineAction, EngineCapabilities, EngineError,
    EngineFlavor, EngineHealth, EngineResult, FieldHint, KeyStroke, SessionHandle,
};

/// How long after a restart a failure still counts against that restart. The
/// failure shows at the next request. Some servers start and then fail at
/// every key, and each round holds up the typing.
const RECOVERED_AFTER: Duration = Duration::from_secs(10);

/// Restart limits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestartPolicy {
    /// Wait before restart attempt `n` (0-based). An attempt fails when the
    /// engine does not start, or when a request fails within 10 seconds
    /// after the start. If all attempts fail or the clock cannot represent
    /// the next deadline, the engine stays on ASCII input until
    /// [`ResilientEngine::restart_now`].
    pub backoff: Vec<Duration>,
}

impl Default for RestartPolicy {
    fn default() -> Self {
        Self {
            backoff: vec![
                Duration::from_millis(250),
                Duration::from_secs(1),
                Duration::from_secs(4),
            ],
        }
    }
}

/// Source of the current time (replaceable in tests).
pub trait Clock: Send {
    fn now(&self) -> Instant;
}

/// The system monotonic clock.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}

#[derive(Debug)]
enum Mode {
    Inactive(&'static str),
    Primary {
        /// Restart attempts so far, including the one that started this run.
        attempts: usize,
        since: Instant,
    },
    Fallback {
        reason: String,
        /// Failed restart attempts since the last healthy period.
        attempts: usize,
        retry_at: Option<Instant>,
    },
}

#[derive(Debug, Default)]
struct OuterSession {
    primary: Option<SessionHandle>,
    fallback: Option<SessionHandle>,
    preceding: String,
    following: String,
    hint: FieldHint,
}

/// Wraps a primary engine and an [`AsciiFallbackEngine`].
pub struct ResilientEngine<C: Clock = SystemClock> {
    primary: Box<dyn ConversionEngine>,
    fallback: AsciiFallbackEngine,
    policy: RestartPolicy,
    clock: C,
    mode: Mode,
    sessions: HashMap<u64, OuterSession>,
    next_session: u64,
    /// Generation of the primary backend; sessions created before a restart
    /// are recreated lazily.
    primary_generation: u64,
    session_generation: HashMap<u64, u64>,
}

impl<C: Clock> std::fmt::Debug for ResilientEngine<C> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResilientEngine")
            .field("mode", &self.mode)
            .field("sessions", &self.sessions.len())
            .finish()
    }
}

impl ResilientEngine<SystemClock> {
    pub fn new(primary: Box<dyn ConversionEngine>, policy: RestartPolicy) -> Self {
        Self::with_clock(primary, policy, SystemClock)
    }
}

impl<C: Clock> ResilientEngine<C> {
    pub fn with_clock(primary: Box<dyn ConversionEngine>, policy: RestartPolicy, clock: C) -> Self {
        Self {
            primary,
            fallback: AsciiFallbackEngine::new(),
            policy,
            clock,
            mode: Mode::Inactive("not started"),
            sessions: HashMap::new(),
            next_session: 0,
            primary_generation: 0,
            session_generation: HashMap::new(),
        }
    }

    /// `true` while key strokes go to the primary engine.
    pub fn is_primary_active(&self) -> bool {
        matches!(self.mode, Mode::Primary { .. })
    }

    /// Resets the retry counter and tries to restart the primary engine immediately.
    pub fn restart_now(&mut self) -> EngineResult<()> {
        self.primary.stop();
        self.try_start_primary()
    }

    fn try_start_primary(&mut self) -> EngineResult<()> {
        match self.primary.start() {
            Ok(()) => {
                self.enter_primary(0);
                Ok(())
            }
            Err(e) => {
                self.primary.stop();
                // Initial and manual starts both get a fresh retry budget.
                self.enter_fallback(e.to_string(), 0);
                Err(e)
            }
        }
    }

    fn enter_primary(&mut self, attempts: usize) {
        self.mode = Mode::Primary {
            attempts,
            since: self.clock.now(),
        };
        self.primary_generation += 1;
    }

    /// Records a failed start or a backend failure and schedules the next
    /// automatic attempt, if any remain.
    fn enter_fallback(&mut self, reason: String, attempts_before: usize) {
        let retry_at = self
            .policy
            .backoff
            .get(attempts_before)
            .and_then(|wait| self.clock.now().checked_add(*wait));
        self.mode = Mode::Fallback {
            reason,
            attempts: attempts_before,
            retry_at,
        };
    }

    fn on_backend_failure(&mut self, error: &EngineError) {
        let attempts = match self.mode {
            Mode::Primary { attempts, since }
                if self.clock.now().saturating_duration_since(since) < RECOVERED_AFTER =>
            {
                attempts
            }
            _ => 0,
        };
        // Stopping can take seconds, which are not part of the run.
        self.primary.stop();
        self.enter_fallback(error.to_string(), attempts);
    }

    /// Tries a scheduled restart if it is due.
    fn maybe_restart(&mut self) {
        let Mode::Fallback {
            attempts, retry_at, ..
        } = &self.mode
        else {
            return;
        };
        let Some(at) = *retry_at else {
            return;
        };
        if self.clock.now() < at {
            return;
        }
        let attempts = *attempts;
        match self.primary.start() {
            Ok(()) => self.enter_primary(attempts + 1),
            Err(e) => {
                self.primary.stop();
                self.enter_fallback(e.to_string(), attempts + 1);
            }
        }
    }

    fn outer(&mut self, session: SessionHandle) -> EngineResult<&mut OuterSession> {
        self.sessions
            .get_mut(&session.0)
            .ok_or(EngineError::UnknownSession(session))
    }

    /// Returns the primary session for `session`, creating it (and replaying
    /// its field hint and context) after a restart.
    fn primary_session(&mut self, session: SessionHandle) -> EngineResult<SessionHandle> {
        let generation = self.primary_generation;
        let stale = self.session_generation.get(&session.0) != Some(&generation);
        let outer = self.outer(session)?;
        if let (Some(h), false) = (outer.primary, stale) {
            return Ok(h);
        }
        let (preceding, following, hint) =
            (outer.preceding.clone(), outer.following.clone(), outer.hint);
        let handle = self.primary.create_session()?;
        let setup: EngineResult<()> = (|| {
            if hint != FieldHint::default() {
                self.primary.set_field_hint(handle, hint)?;
            }
            if !preceding.is_empty() || !following.is_empty() {
                self.primary.set_context(handle, &preceding, &following)?;
            }
            Ok(())
        })();
        if let Err(e) = setup {
            // The handle is still untracked. On backend failure, route stops the primary.
            if !e.is_backend_failure() {
                let _ = self.primary.delete_session(handle);
            }
            return Err(e);
        }
        self.outer(session)?.primary = Some(handle);
        self.session_generation.insert(session.0, generation);
        Ok(handle)
    }

    fn fallback_session(&mut self, session: SessionHandle) -> EngineResult<SessionHandle> {
        if let Some(h) = self.outer(session)?.fallback {
            return Ok(h);
        }
        let h = self.fallback.create_session()?;
        self.outer(session)?.fallback = Some(h);
        Ok(h)
    }

    /// Runs `op` on the primary engine when it is active; on a backend
    /// failure, or when the primary is down, runs `fallback_op` instead.
    fn route<T>(
        &mut self,
        session: SessionHandle,
        op: impl FnOnce(&mut dyn ConversionEngine, SessionHandle) -> EngineResult<T>,
        fallback_op: impl FnOnce(&mut AsciiFallbackEngine, SessionHandle) -> EngineResult<T>,
    ) -> EngineResult<T> {
        if !self.is_primary_active() {
            self.outer(session)?;
            self.maybe_restart();
        }
        if self.is_primary_active() {
            let result = match self.primary_session(session) {
                Ok(h) => op(self.primary.as_mut(), h),
                Err(e) => Err(e),
            };
            match result {
                Ok(v) => return Ok(v),
                Err(e) if e.is_backend_failure() => self.on_backend_failure(&e),
                Err(e) => return Err(e),
            }
        }
        let h = self.fallback_session(session)?;
        fallback_op(&mut self.fallback, h)
    }

    /// Forwards a session-local notification to an already-open primary
    /// session of the current generation without starting or recreating it.
    fn forward_active_primary(
        &mut self,
        session: SessionHandle,
        op: impl FnOnce(&mut dyn ConversionEngine, SessionHandle) -> EngineResult<()>,
    ) -> EngineResult<()> {
        let primary = self.outer(session)?.primary;
        if !self.is_primary_active()
            || self.session_generation.get(&session.0) != Some(&self.primary_generation)
        {
            return Ok(());
        }
        let Some(h) = primary else {
            return Ok(());
        };
        match op(self.primary.as_mut(), h) {
            Ok(()) => Ok(()),
            Err(e) if e.is_backend_failure() => {
                self.on_backend_failure(&e);
                Ok(())
            }
            Err(e) => Err(e),
        }
    }
}

impl<C: Clock> ConversionEngine for ResilientEngine<C> {
    fn flavor(&self) -> EngineFlavor {
        if self.is_primary_active() {
            self.primary.flavor()
        } else {
            EngineFlavor::AsciiFallback
        }
    }

    fn start(&mut self) -> EngineResult<()> {
        if self.is_primary_active() {
            return Ok(());
        }
        // A failed start is not an error for the caller: typing continues in
        // ASCII and restarts are scheduled.
        let _ = self.try_start_primary();
        Ok(())
    }

    fn stop(&mut self) {
        self.primary.stop();
        self.fallback.stop();
        self.sessions.clear();
        self.session_generation.clear();
        self.mode = Mode::Inactive("stopped");
    }

    fn health(&self) -> EngineHealth {
        match &self.mode {
            Mode::Inactive(reason) => EngineHealth::Degraded {
                reason: (*reason).to_owned(),
            },
            Mode::Primary { .. } => self.primary.health(),
            Mode::Fallback { reason, .. } => EngineHealth::Degraded {
                reason: reason.clone(),
            },
        }
    }

    fn needs_manual_restart(&self) -> bool {
        matches!(self.mode, Mode::Fallback { retry_at: None, .. })
    }

    fn capabilities(&self) -> EngineCapabilities {
        if self.is_primary_active() {
            self.primary.capabilities()
        } else {
            self.fallback.capabilities()
        }
    }

    fn is_private(&self) -> bool {
        self.primary.is_private()
    }

    fn set_field_hint(&mut self, session: SessionHandle, hint: FieldHint) -> EngineResult<()> {
        let outer = self.outer(session)?;
        outer.hint = hint;
        // New primary sessions replay non-default hints, including after a scheduled restart.
        let reuse_primary = outer.primary.is_some()
            && self.is_primary_active()
            && self.session_generation.get(&session.0) == Some(&self.primary_generation);
        self.route(
            session,
            |e, h| {
                if reuse_primary || hint == FieldHint::default() {
                    e.set_field_hint(h, hint)
                } else {
                    Ok(())
                }
            },
            |_, _| Ok(()),
        )
    }

    fn key_delivered(&mut self, session: SessionHandle, key: KeyStroke) -> EngineResult<()> {
        self.forward_active_primary(session, |e, h| e.key_delivered(h, key))
    }

    fn text_discarded(&mut self, session: SessionHandle, text: &str) -> EngineResult<()> {
        self.forward_active_primary(session, |e, h| e.text_discarded(h, text))
    }

    fn create_session(&mut self) -> EngineResult<SessionHandle> {
        self.next_session += 1;
        let handle = SessionHandle(self.next_session);
        self.sessions.insert(handle.0, OuterSession::default());
        Ok(handle)
    }

    fn delete_session(&mut self, session: SessionHandle) -> EngineResult<()> {
        let outer = self
            .sessions
            .remove(&session.0)
            .ok_or(EngineError::UnknownSession(session))?;
        let current = self.session_generation.remove(&session.0) == Some(self.primary_generation);
        if let (Some(h), true, true) = (outer.primary, current, self.is_primary_active())
            && let Err(e) = self.primary.delete_session(h)
            && e.is_backend_failure()
        {
            self.on_backend_failure(&e);
        }
        if let Some(h) = outer.fallback {
            let _ = self.fallback.delete_session(h);
        }
        Ok(())
    }

    fn set_context(
        &mut self,
        session: SessionHandle,
        preceding_text: &str,
        following_text: &str,
    ) -> EngineResult<()> {
        let outer = self.outer(session)?;
        outer.preceding = preceding_text.to_owned();
        outer.following = following_text.to_owned();
        // New primary sessions replay nonempty context, including after a scheduled restart.
        let reuse_primary = outer.primary.is_some()
            && self.is_primary_active()
            && self.session_generation.get(&session.0) == Some(&self.primary_generation);
        self.route(
            session,
            |e, h| {
                if reuse_primary || (preceding_text.is_empty() && following_text.is_empty()) {
                    e.set_context(h, preceding_text, following_text)
                } else {
                    Ok(())
                }
            },
            |_, _| Ok(()),
        )
    }

    fn send_key(
        &mut self,
        session: SessionHandle,
        key: KeyStroke,
    ) -> EngineResult<ConversionState> {
        self.route(
            session,
            |e, h| e.send_key(h, key),
            |f, h| f.send_key(h, key),
        )
    }

    fn send_action(
        &mut self,
        session: SessionHandle,
        action: EngineAction,
    ) -> EngineResult<ConversionState> {
        if matches!(action, EngineAction::ResetContext) {
            let outer = self.outer(session)?;
            outer.preceding.clear();
            outer.following.clear();
        }
        let fallback_action = action.clone();
        self.route(
            session,
            |e, h| e.send_action(h, action),
            |f, h| f.send_action(h, fallback_action),
        )
    }

    fn next_async_delay(&self, session: SessionHandle) -> Option<AsyncDelay> {
        if !self.is_primary_active()
            || self.session_generation.get(&session.0) != Some(&self.primary_generation)
        {
            return None;
        }
        let h = self.sessions.get(&session.0)?.primary?;
        self.primary.next_async_delay(h)
    }

    fn poll_async(&mut self, session: SessionHandle) -> EngineResult<Option<ConversionState>> {
        if self.next_async_delay(session).is_none() {
            self.outer(session)?;
            return Ok(None);
        }
        self.route(session, |e, h| e.poll_async(h), |_, _| Ok(None))
    }

    fn zenz(&mut self) -> Option<&mut dyn ZenzExtension> {
        if self.is_primary_active() {
            self.primary.zenz()
        } else {
            None
        }
    }

    fn clear_user_history(&mut self) -> EngineResult<()> {
        self.maybe_restart();
        if !self.is_primary_active() {
            // The learning data belongs to the primary backend; it cannot be
            // cleared while that backend is down.
            return Err(EngineError::Unavailable(
                "conversion server is not running".into(),
            ));
        }
        match self.primary.clear_user_history() {
            Err(e) if e.is_backend_failure() => {
                self.on_backend_failure(&e);
                Err(e)
            }
            other => other,
        }
    }

    // Route one-step trait methods in a single call so a backend failure
    // degrades cleanly without a mid-call restart and custom primary
    // overrides are preserved.

    fn commit_candidate(
        &mut self,
        session: SessionHandle,
        candidate: CandidateId,
    ) -> EngineResult<ConversionState> {
        self.route(
            session,
            |e, h| e.commit_candidate(h, candidate),
            |f, h| f.commit_candidate(h, candidate),
        )
    }

    fn revert(&mut self, session: SessionHandle) -> EngineResult<ConversionState> {
        self.route(session, |e, h| e.revert(h), |f, h| f.revert(h))
    }

    fn reset(&mut self, session: SessionHandle) -> EngineResult<ConversionState> {
        let outer = self.outer(session)?;
        outer.preceding.clear();
        outer.following.clear();
        self.route(session, |e, h| e.reset(h), |f, h| f.reset(h))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct FakeClock(Arc<Mutex<Option<Instant>>>);

    impl FakeClock {
        fn advance(&self, d: Duration) {
            let mut t = self.0.lock().unwrap();
            *t = Some(t.unwrap_or_else(Instant::now) + d);
        }
    }

    impl Clock for FakeClock {
        fn now(&self) -> Instant {
            let mut t = self.0.lock().unwrap();
            *t.get_or_insert_with(Instant::now)
        }
    }

    /// A primary engine whose availability the test controls.
    #[derive(Clone, Default)]
    struct Switch {
        up: Arc<Mutex<bool>>,
        starts: Arc<AtomicU32>,
        context_calls: Arc<AtomicU32>,
        allow_start: Arc<Mutex<bool>>,
        clears: Arc<AtomicU32>,
        context_error: Arc<Mutex<Option<EngineError>>>,
        action_error: Arc<Mutex<Option<EngineError>>>,
        crash_on_submit: Arc<std::sync::atomic::AtomicBool>,
        select_committed: Arc<Mutex<Option<String>>>,
        hint_error: Arc<Mutex<Option<EngineError>>>,
        delivery_error: Arc<Mutex<Option<EngineError>>>,
        hints: Arc<Mutex<Vec<(SessionHandle, FieldHint)>>>,
        delivered: Arc<Mutex<Vec<(SessionHandle, KeyStroke)>>>,
        discarded: Arc<Mutex<Vec<(SessionHandle, String)>>>,
        deleted: Arc<Mutex<Vec<SessionHandle>>>,
        actions: Arc<Mutex<Vec<EngineAction>>>,
        clock: FakeClock,
        /// How long each start and stop takes.
        delay: Arc<Mutex<Duration>>,
        private: Arc<std::sync::atomic::AtomicBool>,
    }

    struct FakePrimary {
        sw: Switch,
        next: u64,
        contexts: HashMap<u64, (String, String)>,
    }

    impl ConversionEngine for FakePrimary {
        fn flavor(&self) -> EngineFlavor {
            EngineFlavor::Mozkey
        }
        fn start(&mut self) -> EngineResult<()> {
            self.sw.starts.fetch_add(1, Ordering::SeqCst);
            self.sw.clock.advance(*self.sw.delay.lock().unwrap());
            if *self.sw.allow_start.lock().unwrap() {
                *self.sw.up.lock().unwrap() = true;
                Ok(())
            } else {
                Err(EngineError::Unavailable("cannot start".into()))
            }
        }
        fn stop(&mut self) {
            self.sw.clock.advance(*self.sw.delay.lock().unwrap());
            *self.sw.up.lock().unwrap() = false;
        }
        fn health(&self) -> EngineHealth {
            EngineHealth::Ready
        }
        fn capabilities(&self) -> EngineCapabilities {
            EngineCapabilities {
                kana_kanji: true,
                ..Default::default()
            }
        }
        fn is_private(&self) -> bool {
            self.sw.private.load(Ordering::SeqCst)
        }
        fn set_field_hint(&mut self, session: SessionHandle, hint: FieldHint) -> EngineResult<()> {
            self.up()?;
            if let Some(error) = self.sw.hint_error.lock().unwrap().take() {
                return Err(error);
            }
            self.sw.hints.lock().unwrap().push((session, hint));
            Ok(())
        }
        fn key_delivered(&mut self, session: SessionHandle, key: KeyStroke) -> EngineResult<()> {
            self.up()?;
            if let Some(error) = self.sw.delivery_error.lock().unwrap().take() {
                return Err(error);
            }
            self.sw.delivered.lock().unwrap().push((session, key));
            Ok(())
        }
        fn text_discarded(&mut self, session: SessionHandle, text: &str) -> EngineResult<()> {
            self.up()?;
            if let Some(error) = self.sw.delivery_error.lock().unwrap().take() {
                return Err(error);
            }
            self.sw
                .discarded
                .lock()
                .unwrap()
                .push((session, text.to_owned()));
            Ok(())
        }
        fn create_session(&mut self) -> EngineResult<SessionHandle> {
            self.up()?;
            self.next += 1;
            Ok(SessionHandle(self.next))
        }
        fn delete_session(&mut self, session: SessionHandle) -> EngineResult<()> {
            self.up()?;
            self.sw.deleted.lock().unwrap().push(session);
            Ok(())
        }
        fn set_context(
            &mut self,
            session: SessionHandle,
            preceding: &str,
            following: &str,
        ) -> EngineResult<()> {
            self.sw.context_calls.fetch_add(1, Ordering::SeqCst);
            self.up()?;
            if let Some(error) = self.sw.context_error.lock().unwrap().take() {
                return Err(error);
            }
            self.contexts
                .insert(session.0, (preceding.into(), following.into()));
            Ok(())
        }
        fn send_key(
            &mut self,
            session: SessionHandle,
            key: KeyStroke,
        ) -> EngineResult<ConversionState> {
            self.up()?;
            let mut text = format!("jp:{:?}", key.key);
            if let Some((before, after)) = self.contexts.get(&session.0) {
                text = format!("{before}{text}{after}");
            }
            Ok(ConversionState {
                committed: Some(text),
                consumed: true,
                ..Default::default()
            })
        }
        fn send_action(
            &mut self,
            _: SessionHandle,
            action: EngineAction,
        ) -> EngineResult<ConversionState> {
            self.up()?;
            if let Some(error) = self.sw.action_error.lock().unwrap().take() {
                return Err(error);
            }
            if matches!(action, EngineAction::Submit)
                && self.sw.crash_on_submit.swap(false, Ordering::SeqCst)
            {
                *self.sw.up.lock().unwrap() = false;
                return Err(EngineError::Unavailable("down on submit".into()));
            }
            let committed = if matches!(action, EngineAction::SelectCandidate(_)) {
                self.sw.select_committed.lock().unwrap().take()
            } else {
                None
            };
            self.sw.actions.lock().unwrap().push(action);
            Ok(ConversionState {
                committed,
                ..ConversionState::default()
            })
        }
        fn next_async_delay(&self, _: SessionHandle) -> Option<AsyncDelay> {
            None
        }
        fn poll_async(&mut self, _: SessionHandle) -> EngineResult<Option<ConversionState>> {
            Ok(None)
        }
        fn clear_user_history(&mut self) -> EngineResult<()> {
            self.up()?;
            self.sw.clears.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }

    impl FakePrimary {
        fn up(&self) -> EngineResult<()> {
            if *self.sw.up.lock().unwrap() {
                Ok(())
            } else {
                Err(EngineError::Unavailable("down".into()))
            }
        }
    }

    fn setup() -> (ResilientEngine<FakeClock>, Switch, FakeClock) {
        let sw = Switch::default();
        *sw.allow_start.lock().unwrap() = true;
        let clock = sw.clock.clone();
        let engine = ResilientEngine::with_clock(
            Box::new(FakePrimary {
                sw: sw.clone(),
                next: 0,
                contexts: HashMap::new(),
            }),
            RestartPolicy::default(),
            clock.clone(),
        );
        (engine, sw, clock)
    }

    #[test]
    fn crash_degrades_to_ascii_without_dropping_the_key() {
        let (mut engine, sw, _clock) = setup();
        engine.start().unwrap();
        let s = engine.create_session().unwrap();
        assert_eq!(
            engine.send_key(s, 'a'.into()).unwrap().committed.as_deref(),
            Some("jp:Char('a')")
        );
        *sw.up.lock().unwrap() = false; // server crashed
        *sw.allow_start.lock().unwrap() = false;
        let out = engine.send_key(s, 'b'.into()).unwrap();
        assert_eq!(out.committed.as_deref(), Some("b"));
        assert!(matches!(engine.health(), EngineHealth::Degraded { .. }));
        assert_eq!(engine.flavor(), EngineFlavor::AsciiFallback);
    }

    #[test]
    fn restarts_with_backoff_then_gives_up() {
        let (mut engine, sw, clock) = setup();
        engine.start().unwrap();
        let s = engine.create_session().unwrap();
        *sw.up.lock().unwrap() = false;
        *sw.allow_start.lock().unwrap() = false;
        engine.send_key(s, 'a'.into()).unwrap();
        let starts_after_crash = sw.starts.load(Ordering::SeqCst);

        // Before the first backoff elapses, no restart is attempted.
        clock.advance(Duration::from_millis(100));
        engine.send_key(s, 'b'.into()).unwrap();
        assert_eq!(sw.starts.load(Ordering::SeqCst), starts_after_crash);

        // Three scheduled attempts, then none.
        for wait in [250, 1000, 4000] {
            assert!(!engine.needs_manual_restart());
            clock.advance(Duration::from_millis(wait));
            engine.send_key(s, 'c'.into()).unwrap();
        }
        assert_eq!(sw.starts.load(Ordering::SeqCst), starts_after_crash + 3);
        clock.advance(Duration::from_secs(60));
        engine.send_key(s, 'd'.into()).unwrap();
        assert_eq!(sw.starts.load(Ordering::SeqCst), starts_after_crash + 3);
        assert!(!engine.is_primary_active());

        assert!(engine.needs_manual_restart());
        // A manual restart works once the server can start again.
        *sw.allow_start.lock().unwrap() = true;
        engine.restart_now().unwrap();
        assert!(engine.is_primary_active());
        assert!(!engine.needs_manual_restart());
        assert_eq!(
            engine.send_key(s, 'e'.into()).unwrap().committed.as_deref(),
            Some("jp:Char('e')")
        );
    }

    #[test]
    fn failed_manual_start_rearms_automatic_retries_and_can_be_tried_again() {
        let (mut engine, sw, _) = setup();
        engine.policy.backoff = vec![Duration::ZERO];
        *sw.allow_start.lock().unwrap() = false;
        let mut shared = crate::SharedEngine::new(Box::new(engine));
        let field = shared.create_session().unwrap();
        shared.start().unwrap();
        for allow in [false, true] {
            // The automatic attempt still has priority.
            assert!(!shared.needs_manual_restart());
            assert!(!shared.restart_if_needed());
            let out = shared.send_key(field, 'x'.into()).unwrap();
            assert_eq!(out.committed.as_deref(), Some("x"));
            assert!(shared.needs_manual_restart());
            *sw.allow_start.lock().unwrap() = allow;
            assert!(shared.restart_if_needed());
            for _ in 0..500 {
                if !shared.is_starting() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            assert!(!shared.is_starting());
            assert_eq!(shared.capabilities().kana_kanji, allow);
        }
        assert_eq!(sw.starts.load(Ordering::SeqCst), 5);
        assert!(!shared.restart_if_needed());
        let out = shared.send_key(field, 'a'.into()).unwrap();
        assert_eq!(out.committed.as_deref(), Some("jp:Char('a')"));
    }

    #[test]
    fn only_a_failed_server_can_request_a_manual_restart() {
        let (mut engine, sw, _) = setup();
        engine.policy.backoff.clear();
        assert!(!engine.needs_manual_restart());
        *sw.allow_start.lock().unwrap() = false;
        engine.start().unwrap();
        assert!(engine.needs_manual_restart());
        engine.stop();
        assert!(!engine.needs_manual_restart());
        assert!(!AsciiFallbackEngine::new().needs_manual_restart());
    }

    #[test]
    fn gives_up_on_a_server_that_fails_again_after_every_restart() {
        for delay in [0, 10] {
            let (mut engine, sw, clock) = setup();
            *sw.delay.lock().unwrap() = Duration::from_secs(delay);
            engine.start().unwrap();
            let s = engine.create_session().unwrap();
            let type_key = |engine: &mut ResilientEngine<FakeClock>| {
                let state = engine.send_key(s, 'a'.into()).unwrap();
                state.committed.unwrap()
            };
            for wait in [250, 1000, 4000] {
                *sw.up.lock().unwrap() = false;
                assert_eq!(type_key(&mut engine), "a");
                clock.advance(Duration::from_millis(wait - 1));
                assert_eq!(type_key(&mut engine), "a", "{wait} ms are not over");
                clock.advance(Duration::from_millis(1));
                assert_eq!(type_key(&mut engine), "jp:Char('a')");
                // The next failure comes just before the restart counts as held.
                clock.advance(Duration::from_millis(9_999));
            }
            *sw.up.lock().unwrap() = false;
            assert_eq!(type_key(&mut engine), "a");
            clock.advance(Duration::from_secs(60));
            assert_eq!(type_key(&mut engine), "a");
            assert_eq!(sw.starts.load(Ordering::SeqCst), 4);

            // A manual restart gets all attempts again.
            engine.restart_now().unwrap();
            *sw.up.lock().unwrap() = false;
            assert_eq!(type_key(&mut engine), "a");
            clock.advance(Duration::from_millis(250));
            assert_eq!(type_key(&mut engine), "jp:Char('a')");
        }
    }

    #[test]
    fn a_restart_that_held_gives_all_attempts_again() {
        let (mut engine, sw, clock) = setup();
        engine.start().unwrap();
        let s = engine.create_session().unwrap();
        for _ in 0..5 {
            *sw.up.lock().unwrap() = false;
            let out = engine.send_key(s, 'a'.into()).unwrap();
            assert_eq!(out.committed.as_deref(), Some("a"));
            clock.advance(Duration::from_millis(250));
            let out = engine.send_key(s, 'a'.into()).unwrap();
            assert_eq!(out.committed.as_deref(), Some("jp:Char('a')"));
            clock.advance(Duration::from_secs(10));
        }
    }

    #[test]
    fn each_context_update_reaches_the_primary_once() {
        let (mut engine, sw, clock) = setup();
        engine.start().unwrap();
        let s = engine.create_session().unwrap();
        engine.set_context(s, "前", "").unwrap();
        assert_eq!(sw.context_calls.load(Ordering::SeqCst), 1);
        engine.set_context(s, "", "").unwrap();
        assert_eq!(sw.context_calls.load(Ordering::SeqCst), 2);

        engine.restart_now().unwrap();
        engine.set_context(s, "", "後").unwrap();
        let out = engine.send_key(s, 'a'.into()).unwrap();
        assert_eq!(out.committed.as_deref(), Some("jp:Char('a')後"));
        assert_eq!(sw.context_calls.load(Ordering::SeqCst), 3);

        *sw.up.lock().unwrap() = false;
        engine.send_key(s, 'b'.into()).unwrap();
        clock.advance(Duration::from_millis(250));
        engine.set_context(s, "復帰", "").unwrap();
        let out = engine.send_key(s, 'c'.into()).unwrap();
        assert_eq!(out.committed.as_deref(), Some("復帰jp:Char('c')"));
        assert_eq!(sw.context_calls.load(Ordering::SeqCst), 4);
    }

    #[test]
    fn reset_context_is_not_replayed_after_restart() {
        let (mut engine, _, _) = setup();
        engine.start().unwrap();
        let s = engine.create_session().unwrap();
        engine.set_context(s, "before", "after").unwrap();
        engine.send_action(s, EngineAction::ResetContext).unwrap();

        engine.restart_now().unwrap();
        let out = engine.send_key(s, 'a'.into()).unwrap();
        assert_eq!(out.committed.as_deref(), Some("jp:Char('a')"));
    }

    #[test]
    fn automatic_restart_recovers_and_recreates_sessions() {
        let (mut engine, sw, clock) = setup();
        engine.start().unwrap();
        let s = engine.create_session().unwrap();
        engine.set_context(s, "前の文", "").unwrap();
        *sw.up.lock().unwrap() = false;
        engine.send_key(s, 'a'.into()).unwrap();
        assert!(!engine.is_primary_active());
        engine.set_context(s, "新しい文。", "次の文。").unwrap();
        clock.advance(Duration::from_millis(250));
        let out = engine.send_key(s, 'b'.into()).unwrap();
        assert!(engine.is_primary_active());
        assert_eq!(
            out.committed.as_deref(),
            Some("新しい文。jp:Char('b')次の文。")
        );
    }

    #[test]
    fn rejected_context_replay_releases_the_new_session_before_retry() {
        let (mut engine, sw, _) = setup();
        engine.start().unwrap();
        let s = engine.create_session().unwrap();
        engine.set_context(s, "前", "後").unwrap();
        engine.restart_now().unwrap();
        *sw.context_error.lock().unwrap() = Some(EngineError::Rejected("context".into()));
        assert_eq!(
            engine.send_key(s, 'a'.into()),
            Err(EngineError::Rejected("context".into()))
        );
        assert_eq!(*sw.deleted.lock().unwrap(), [SessionHandle(2)]);
        assert!(engine.is_primary_active());

        let out = engine.send_key(s, 'b'.into()).unwrap();
        assert_eq!(out.committed.as_deref(), Some("前jp:Char('b')後"));
        engine.delete_session(s).unwrap();
        assert_eq!(
            *sw.deleted.lock().unwrap(),
            [SessionHandle(2), SessionHandle(3)]
        );
    }

    #[test]
    fn context_timeout_falls_back_without_another_backend_request() {
        let (mut engine, sw, _) = setup();
        engine.start().unwrap();
        let s = engine.create_session().unwrap();
        engine.set_context(s, "前", "後").unwrap();
        engine.restart_now().unwrap();
        *sw.context_error.lock().unwrap() = Some(EngineError::Timeout);
        let out = engine.send_key(s, 'a'.into()).unwrap();
        assert_eq!(out.committed.as_deref(), Some("a"));
        assert!(sw.deleted.lock().unwrap().is_empty());
        assert!(!engine.is_primary_active());
    }

    #[test]
    fn unrepresentable_backoff_keeps_ascii_and_allows_manual_restart() {
        let (mut engine, sw, clock) = setup();
        engine.policy.backoff = vec![Duration::MAX];
        *sw.allow_start.lock().unwrap() = false;
        engine.start().unwrap();
        let s = engine.create_session().unwrap();
        *sw.allow_start.lock().unwrap() = true;
        clock.advance(Duration::from_secs(60));
        let out = engine.send_key(s, 'x'.into()).unwrap();
        assert_eq!(out.committed.as_deref(), Some("x"));
        assert_eq!(sw.starts.load(Ordering::SeqCst), 1);
        engine.restart_now().unwrap();
        assert!(engine.is_primary_active());
    }

    #[test]
    fn failed_initial_start_still_accepts_typing() {
        let (mut engine, sw, _clock) = setup();
        *sw.allow_start.lock().unwrap() = false;
        engine.start().unwrap();
        let s = engine.create_session().unwrap();
        assert_eq!(
            engine.send_key(s, 'x'.into()).unwrap().committed.as_deref(),
            Some("x")
        );
    }

    #[test]
    fn clear_user_history_needs_the_primary() {
        let (mut engine, sw, _clock) = setup();
        *sw.allow_start.lock().unwrap() = false;
        engine.start().unwrap();
        assert!(matches!(
            engine.clear_user_history(),
            Err(EngineError::Unavailable(_))
        ));
        *sw.allow_start.lock().unwrap() = true;
        engine.restart_now().unwrap();
        engine.clear_user_history().unwrap();
        assert_eq!(sw.clears.load(Ordering::SeqCst), 1);
        // A crash during the call degrades to ASCII input.
        *sw.up.lock().unwrap() = false;
        *sw.allow_start.lock().unwrap() = false;
        assert!(engine.clear_user_history().is_err());
        assert!(!engine.is_primary_active());
    }

    #[test]
    fn ascii_fallback_has_nothing_to_clear() {
        assert_eq!(AsciiFallbackEngine::new().clear_user_history(), Ok(()));
    }

    #[test]
    fn deletion_during_a_crash_invalidates_only_that_session() {
        let (mut engine, sw, clock) = setup();
        engine.start().unwrap();
        let closed = engine.create_session().unwrap();
        let live = engine.create_session().unwrap();
        engine.send_key(closed, 'a'.into()).unwrap();
        *sw.up.lock().unwrap() = false;
        engine.delete_session(closed).unwrap();
        assert_eq!(
            engine.poll_async(closed),
            Err(EngineError::UnknownSession(closed))
        );
        assert_eq!(engine.poll_async(live), Ok(None));
        assert!(!engine.capabilities().kana_kanji);
        assert_eq!(
            engine.send_key(closed, 'x'.into()),
            Err(EngineError::UnknownSession(closed))
        );
        assert_eq!(
            engine
                .send_key(live, 'b'.into())
                .unwrap()
                .committed
                .as_deref(),
            Some("b")
        );
        clock.advance(Duration::from_millis(250));
        let starts = sw.starts.load(Ordering::SeqCst);
        assert_eq!(
            engine.send_key(closed, 'x'.into()),
            Err(EngineError::UnknownSession(closed))
        );
        assert_eq!(sw.starts.load(Ordering::SeqCst), starts);
        engine.send_key(live, 'c'.into()).unwrap();
        assert_eq!(
            engine.poll_async(closed),
            Err(EngineError::UnknownSession(closed))
        );
        assert_eq!(engine.poll_async(live), Ok(None));
        assert!(engine.capabilities().kana_kanji);
        assert_eq!(
            engine.delete_session(closed),
            Err(EngineError::UnknownSession(closed))
        );
    }

    #[test]
    fn stop_cancels_scheduled_restarts_and_invalidates_fallback_handles() {
        let (mut engine, sw, clock) = setup();
        *sw.allow_start.lock().unwrap() = false;
        engine.start().unwrap();
        let s = engine.create_session().unwrap();
        assert!(
            !engine
                .send_action(s, EngineAction::Convert)
                .unwrap()
                .consumed
        );
        engine.stop();
        *sw.allow_start.lock().unwrap() = true;
        clock.advance(Duration::from_secs(60));
        assert_eq!(
            engine.send_key(s, 'x'.into()),
            Err(EngineError::UnknownSession(s))
        );
        assert_eq!(sw.starts.load(Ordering::SeqCst), 1);
        engine.start().unwrap();
        assert_ne!(s, engine.create_session().unwrap());
        assert_eq!(
            engine.set_context(s, "old", ""),
            Err(EngineError::UnknownSession(s))
        );
    }

    #[test]
    fn is_private_forwards_to_the_primary_engine() {
        let (mut engine, sw, _) = setup();
        assert!(!engine.is_private());
        sw.private.store(true, Ordering::SeqCst);
        assert!(engine.is_private());
        engine.start().unwrap();
        assert!(engine.is_private());
    }

    #[test]
    fn field_hint_and_delivery_hooks_forward_and_survive_restart() {
        use crate::types::Key;

        let (mut engine, sw, clock) = setup();
        let unknown = SessionHandle(99);
        assert_eq!(
            engine.set_field_hint(unknown, FieldHint::AsciiPreferred),
            Err(EngineError::UnknownSession(unknown))
        );
        assert_eq!(
            engine.key_delivered(unknown, Key::Backspace.into()),
            Err(EngineError::UnknownSession(unknown))
        );
        assert_eq!(
            engine.text_discarded(unknown, "abc"),
            Err(EngineError::UnknownSession(unknown))
        );

        // Set hint while primary is down; delivery hooks do not start primary.
        *sw.allow_start.lock().unwrap() = false;
        engine.start().unwrap();
        let unused = engine.create_session().unwrap();
        let s = engine.create_session().unwrap();
        engine.set_field_hint(s, FieldHint::AsciiPreferred).unwrap();
        clock.advance(Duration::from_secs(1));
        let starts_before = sw.starts.load(Ordering::SeqCst);
        engine.key_delivered(s, Key::Backspace.into()).unwrap();
        engine.text_discarded(s, "abc").unwrap();
        assert_eq!(sw.starts.load(Ordering::SeqCst), starts_before);
        assert!(sw.hints.lock().unwrap().is_empty());

        // Once primary recovers, the saved non-default hint replays once on
        // first primary session creation (outer handle 2 -> inner handle 1),
        // and later updates forward directly including resetting to Chat.
        *sw.allow_start.lock().unwrap() = true;
        engine.send_key(s, 'a'.into()).unwrap();
        assert_eq!(
            *sw.hints.lock().unwrap(),
            vec![(SessionHandle(1), FieldHint::AsciiPreferred)]
        );
        engine.set_field_hint(s, FieldHint::Chat).unwrap();
        assert_eq!(
            *sw.hints.lock().unwrap(),
            vec![
                (SessionHandle(1), FieldHint::AsciiPreferred),
                (SessionHandle(1), FieldHint::Chat),
            ]
        );

        // Unopened session while primary is active skips delivery hooks.
        engine.key_delivered(unused, Key::Backspace.into()).unwrap();
        engine.text_discarded(unused, "skip").unwrap();
        assert!(sw.delivered.lock().unwrap().is_empty());
        assert!(sw.discarded.lock().unwrap().is_empty());

        // Active primary session receives key_delivered and text_discarded
        // with the mapped inner handle.
        engine.key_delivered(s, Key::Backspace.into()).unwrap();
        engine.text_discarded(s, "dropped").unwrap();
        assert_eq!(
            *sw.delivered.lock().unwrap(),
            vec![(SessionHandle(1), Key::Backspace.into())]
        );
        assert_eq!(
            *sw.discarded.lock().unwrap(),
            vec![(SessionHandle(1), "dropped".to_owned())]
        );

        // Non-backend error in delivery hook propagates without degrading.
        *sw.delivery_error.lock().unwrap() = Some(EngineError::Rejected("bad".into()));
        assert!(matches!(
            engine.key_delivered(s, Key::Left.into()),
            Err(EngineError::Rejected(_))
        ));
        assert!(engine.is_primary_active());

        // Setting a non-default hint on a fresh session while primary is active
        // sends set_field_hint exactly once (no duplicate after primary_session).
        sw.hints.lock().unwrap().clear();
        let s2 = engine.create_session().unwrap();
        engine.set_field_hint(s2, FieldHint::Password).unwrap();
        assert_eq!(
            *sw.hints.lock().unwrap(),
            vec![(SessionHandle(2), FieldHint::Password)]
        );

        // Non-backend error during hint replay cleans up the untracked primary handle.
        sw.deleted.lock().unwrap().clear();
        let s3 = engine.create_session().unwrap();
        *sw.hint_error.lock().unwrap() = Some(EngineError::Rejected("hint rejected".into()));
        assert!(matches!(
            engine.set_field_hint(s3, FieldHint::Url),
            Err(EngineError::Rejected(_))
        ));
        assert_eq!(sw.deleted.lock().unwrap().len(), 1);

        // Backend failure during text_discarded degrades cleanly to fallback.
        *sw.up.lock().unwrap() = false;
        *sw.allow_start.lock().unwrap() = false;
        engine.text_discarded(s, "lost").unwrap();
        assert!(!engine.is_primary_active());

        // After restart, stale-generation delivery hooks on `s` do not forward
        // to the restarted primary until `s` reopens; reopening `s` (reset to
        // Chat) does not replay the older AsciiPreferred, while reopening `s2`
        // replays Password once.
        sw.hints.lock().unwrap().clear();
        sw.delivered.lock().unwrap().clear();
        sw.discarded.lock().unwrap().clear();
        *sw.allow_start.lock().unwrap() = true;
        engine.restart_now().unwrap();
        engine.key_delivered(s, Key::Backspace.into()).unwrap();
        engine.text_discarded(s, "stale").unwrap();
        assert!(sw.delivered.lock().unwrap().is_empty());
        assert!(sw.discarded.lock().unwrap().is_empty());

        engine.send_key(s, 'y'.into()).unwrap();
        assert!(sw.hints.lock().unwrap().is_empty());
        engine.send_key(s2, 'x'.into()).unwrap();
        assert_eq!(sw.hints.lock().unwrap().len(), 1);
        assert_eq!(sw.hints.lock().unwrap()[0].1, FieldHint::Password);
    }

    #[test]
    fn commit_candidate_degrades_without_mid_call_restart() {
        let sw = Switch::default();
        *sw.allow_start.lock().unwrap() = true;
        let clock = sw.clock.clone();
        let mut engine = ResilientEngine::with_clock(
            Box::new(FakePrimary {
                sw: sw.clone(),
                next: 0,
                contexts: HashMap::new(),
            }),
            RestartPolicy {
                backoff: vec![Duration::ZERO, Duration::ZERO],
            },
            clock,
        );
        engine.start().unwrap();
        let s = engine.create_session().unwrap();
        // Open the primary session before crashing so commit_candidate fails
        // on an active session rather than during create_session.
        engine.send_key(s, 'a'.into()).unwrap();
        assert_eq!(sw.starts.load(Ordering::SeqCst), 1);

        // Primary goes down before commit_candidate; with zero backoff the
        // second half (Submit) must not restart primary onto an empty session.
        *sw.up.lock().unwrap() = false;
        let state = engine.commit_candidate(s, CandidateId(0)).unwrap();
        assert!(!engine.is_primary_active());
        assert_eq!(sw.starts.load(Ordering::SeqCst), 1);
        assert!(sw.actions.lock().unwrap().is_empty());
        assert_eq!(state, ConversionState::default());

        // The next call restarts primary cleanly, forwards both actions, and
        // preserves an early commit returned by SelectCandidate.
        *sw.select_committed.lock().unwrap() = Some("漢字".into());
        let state = engine.commit_candidate(s, CandidateId(2)).unwrap();
        assert!(engine.is_primary_active());
        assert_eq!(sw.starts.load(Ordering::SeqCst), 2);
        assert_eq!(
            *sw.actions.lock().unwrap(),
            vec![
                EngineAction::SelectCandidate(CandidateId(2)),
                EngineAction::Submit,
            ]
        );
        assert_eq!(state.committed.as_deref(), Some("漢字"));

        // A crash between SelectCandidate and Submit degrades cleanly without
        // restarting mid-call.
        sw.actions.lock().unwrap().clear();
        sw.crash_on_submit.store(true, Ordering::SeqCst);
        let state = engine.commit_candidate(s, CandidateId(3)).unwrap();
        assert!(!engine.is_primary_active());
        assert_eq!(sw.starts.load(Ordering::SeqCst), 2);
        assert_eq!(
            *sw.actions.lock().unwrap(),
            vec![EngineAction::SelectCandidate(CandidateId(3))]
        );
        assert_eq!(state, ConversionState::default());

        // Recover, then verify a non-backend error propagates without degrading.
        engine.send_key(s, 'b'.into()).unwrap();
        assert!(engine.is_primary_active());
        assert_eq!(sw.starts.load(Ordering::SeqCst), 3);
        *sw.action_error.lock().unwrap() = Some(EngineError::Rejected("bad candidate".into()));
        assert_eq!(
            engine.commit_candidate(s, CandidateId(4)),
            Err(EngineError::Rejected("bad candidate".into()))
        );
        assert!(engine.is_primary_active());
    }

    #[test]
    fn reset_degrades_without_mid_call_restart() {
        let sw = Switch::default();
        *sw.allow_start.lock().unwrap() = true;
        let clock = sw.clock.clone();
        let mut engine = ResilientEngine::with_clock(
            Box::new(FakePrimary {
                sw: sw.clone(),
                next: 0,
                contexts: HashMap::new(),
            }),
            RestartPolicy {
                backoff: vec![Duration::ZERO],
            },
            clock,
        );
        engine.start().unwrap();
        let s = engine.create_session().unwrap();
        engine.set_context(s, "前", "後").unwrap();
        assert_eq!(sw.starts.load(Ordering::SeqCst), 1);

        // Primary goes down before reset; with zero backoff the second half
        // (ResetContext) must not restart primary onto a fresh session.
        *sw.up.lock().unwrap() = false;
        let state = engine.reset(s).unwrap();
        assert!(!engine.is_primary_active());
        assert_eq!(sw.starts.load(Ordering::SeqCst), 1);
        assert!(sw.actions.lock().unwrap().is_empty());
        assert_eq!(state, ConversionState::default());

        // An unknown session while degraded must fail without triggering restart.
        let unknown = SessionHandle(99);
        assert_eq!(
            engine.reset(unknown),
            Err(EngineError::UnknownSession(unknown))
        );
        assert_eq!(sw.starts.load(Ordering::SeqCst), 1);

        // The next call restarts primary cleanly without replaying cleared context.
        let out = engine.send_key(s, 'a'.into()).unwrap();
        assert!(engine.is_primary_active());
        assert_eq!(sw.starts.load(Ordering::SeqCst), 2);
        assert_eq!(out.committed.as_deref(), Some("jp:Char('a')"));

        // A non-backend error during reset propagates without degrading.
        engine.set_context(s, "前2", "後2").unwrap();
        *sw.context_error.lock().unwrap() = Some(EngineError::Rejected("reset rejected".into()));
        assert_eq!(
            engine.reset(s),
            Err(EngineError::Rejected("reset rejected".into()))
        );
        assert!(engine.is_primary_active());

        // Healthy reset on an already-open session clears both the active
        // primary's context and saved context for future restarts.
        engine.set_context(s, "前3", "後3").unwrap();
        sw.actions.lock().unwrap().clear();
        engine.reset(s).unwrap();
        assert_eq!(
            *sw.actions.lock().unwrap(),
            vec![EngineAction::ResetContext]
        );
        assert_eq!(
            engine.send_key(s, 'b'.into()).unwrap().committed.as_deref(),
            Some("jp:Char('b')")
        );
        engine.restart_now().unwrap();
        assert_eq!(
            engine.send_key(s, 'c'.into()).unwrap().committed.as_deref(),
            Some("jp:Char('c')")
        );

        // On a stale session with saved context, reset does not replay the old
        // context before resetting the new primary session.
        engine.set_context(s, "前4", "後4").unwrap();
        engine.restart_now().unwrap();
        sw.context_calls.store(0, Ordering::SeqCst);
        sw.actions.lock().unwrap().clear();
        engine.reset(s).unwrap();
        assert_eq!(sw.context_calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            *sw.actions.lock().unwrap(),
            vec![EngineAction::ResetContext]
        );
        assert_eq!(
            engine.send_key(s, 'd'.into()).unwrap().committed.as_deref(),
            Some("jp:Char('d')")
        );
    }

    #[test]
    fn one_step_methods_preserve_primary_overrides() {
        struct CustomOneStep {
            inner: FakePrimary,
            commits: Arc<AtomicU32>,
            reverts: Arc<AtomicU32>,
            resets: Arc<AtomicU32>,
        }

        impl ConversionEngine for CustomOneStep {
            fn flavor(&self) -> EngineFlavor {
                self.inner.flavor()
            }
            fn start(&mut self) -> EngineResult<()> {
                self.inner.start()
            }
            fn stop(&mut self) {
                self.inner.stop()
            }
            fn health(&self) -> EngineHealth {
                self.inner.health()
            }
            fn capabilities(&self) -> EngineCapabilities {
                self.inner.capabilities()
            }
            fn create_session(&mut self) -> EngineResult<SessionHandle> {
                self.inner.create_session()
            }
            fn delete_session(&mut self, session: SessionHandle) -> EngineResult<()> {
                self.inner.delete_session(session)
            }
            fn set_context(
                &mut self,
                session: SessionHandle,
                preceding: &str,
                following: &str,
            ) -> EngineResult<()> {
                self.inner.set_context(session, preceding, following)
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
            fn next_async_delay(&self, session: SessionHandle) -> Option<AsyncDelay> {
                self.inner.next_async_delay(session)
            }
            fn poll_async(
                &mut self,
                session: SessionHandle,
            ) -> EngineResult<Option<ConversionState>> {
                self.inner.poll_async(session)
            }
            fn commit_candidate(
                &mut self,
                _: SessionHandle,
                candidate: CandidateId,
            ) -> EngineResult<ConversionState> {
                self.inner.up()?;
                self.commits.fetch_add(1, Ordering::SeqCst);
                Ok(ConversionState {
                    committed: Some(format!("custom:commit:{}", candidate.0)),
                    consumed: true,
                    ..ConversionState::default()
                })
            }
            fn revert(&mut self, _: SessionHandle) -> EngineResult<ConversionState> {
                self.inner.up()?;
                self.reverts.fetch_add(1, Ordering::SeqCst);
                Ok(ConversionState {
                    committed: Some("custom:revert".into()),
                    consumed: true,
                    ..ConversionState::default()
                })
            }
            fn reset(&mut self, _: SessionHandle) -> EngineResult<ConversionState> {
                self.inner.up()?;
                self.resets.fetch_add(1, Ordering::SeqCst);
                Ok(ConversionState {
                    committed: Some("custom:reset".into()),
                    consumed: true,
                    ..ConversionState::default()
                })
            }
        }

        let sw = Switch::default();
        *sw.allow_start.lock().unwrap() = true;
        let clock = sw.clock.clone();
        let commits = Arc::new(AtomicU32::new(0));
        let reverts = Arc::new(AtomicU32::new(0));
        let resets = Arc::new(AtomicU32::new(0));
        let mut engine = ResilientEngine::with_clock(
            Box::new(CustomOneStep {
                inner: FakePrimary {
                    sw: sw.clone(),
                    next: 0,
                    contexts: HashMap::new(),
                },
                commits: commits.clone(),
                reverts: reverts.clone(),
                resets: resets.clone(),
            }),
            RestartPolicy {
                backoff: vec![Duration::ZERO],
            },
            clock,
        );
        engine.start().unwrap();
        let s = engine.create_session().unwrap();
        engine.set_context(s, "前", "後").unwrap();

        assert_eq!(
            engine
                .commit_candidate(s, CandidateId(5))
                .unwrap()
                .committed
                .as_deref(),
            Some("custom:commit:5")
        );
        assert_eq!(
            engine.revert(s).unwrap().committed.as_deref(),
            Some("custom:revert")
        );
        assert_eq!(
            engine.reset(s).unwrap().committed.as_deref(),
            Some("custom:reset")
        );
        assert_eq!(commits.load(Ordering::SeqCst), 1);
        assert_eq!(reverts.load(Ordering::SeqCst), 1);
        assert_eq!(resets.load(Ordering::SeqCst), 1);
        assert!(sw.actions.lock().unwrap().is_empty());

        // Custom reset still clears ResilientEngine's saved context for future restarts.
        engine.restart_now().unwrap();
        assert_eq!(
            engine.send_key(s, 'x'.into()).unwrap().committed.as_deref(),
            Some("jp:Char('x')")
        );

        // Backend failure in revert degrades cleanly without restarting mid-call,
        // and unknown sessions while degraded do not trigger a restart.
        let starts_before = sw.starts.load(Ordering::SeqCst);
        *sw.up.lock().unwrap() = false;
        assert_eq!(engine.revert(s).unwrap(), ConversionState::default());
        assert!(!engine.is_primary_active());
        assert_eq!(sw.starts.load(Ordering::SeqCst), starts_before);
        let unknown = SessionHandle(99);
        assert_eq!(
            engine.revert(unknown),
            Err(EngineError::UnknownSession(unknown))
        );
        assert_eq!(sw.starts.load(Ordering::SeqCst), starts_before);
    }
}
