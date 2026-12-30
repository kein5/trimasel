//! `SharedEngine`: one conversion engine used by several owners.
//!
//! The keyboard (Generic mode) and the local protocol server (ASTAROT mode)
//! run on different threads and both type through the same conversion
//! server, so learning and the isolated profile stay in one place. Each
//! owner holds a clone of the handle; every call takes a short lock.
//!
//! The handle also covers the warm-up (design Section 3.7): it starts with
//! direct ASCII input and swaps in the real engine when the background
//! start finishes. Sessions opened before the swap stay valid: the handle
//! issues its own session numbers and opens the matching session of the
//! current engine on first use.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::ascii::AsciiFallbackEngine;
use crate::engine::{ConversionEngine, ZenzExtension};
use crate::types::{
    AsyncDelay, CandidateId, ConversionState, EngineAction, EngineCapabilities, EngineError,
    EngineFlavor, EngineHealth, EngineResult, FieldHint, KeyStroke, SessionHandle,
};

/// A session as its owner sees it.
#[derive(Debug, Default)]
struct Outer {
    /// Session of the current engine, with the engine generation it belongs
    /// to. `None` until the first use after an engine swap.
    inner: Option<(u64, SessionHandle)>,
    preceding: String,
    following: String,
    hint: FieldHint,
}

struct Inner {
    engine: Box<dyn ConversionEngine>,
    /// Counts engine swaps and stops; older sessions are opened again.
    generation: u64,
    /// The background thread may still install its engine.
    starting: bool,
    sessions: HashMap<u64, Outer>,
    next_session: u64,
}

impl Inner {
    fn replace_engine(&mut self, engine: Box<dyn ConversionEngine>) -> Box<dyn ConversionEngine> {
        self.generation += 1;
        self.starting = false;
        std::mem::replace(&mut self.engine, engine)
    }

    /// The current engine's session for `session`, opened when missing.
    fn resolve(&mut self, session: SessionHandle) -> EngineResult<SessionHandle> {
        let generation = self.generation;
        let outer = self
            .sessions
            .get_mut(&session.0)
            .ok_or(EngineError::UnknownSession(session))?;
        if let Some((g, h)) = outer.inner
            && g == generation
        {
            return Ok(h);
        }
        let h = self.engine.create_session()?;
        let setup = (|| {
            if outer.hint != FieldHint::default() {
                self.engine.set_field_hint(h, outer.hint)?;
            }
            if !outer.preceding.is_empty() || !outer.following.is_empty() {
                self.engine
                    .set_context(h, &outer.preceding, &outer.following)?;
            }
            Ok(())
        })();
        if let Err(error) = setup {
            let _ = self.engine.delete_session(h);
            return Err(error);
        }
        outer.inner = Some((generation, h));
        Ok(h)
    }

    fn current(&self, session: SessionHandle) -> Option<SessionHandle> {
        match self.sessions.get(&session.0)?.inner {
            Some((g, h)) if g == self.generation => Some(h),
            _ => None,
        }
    }
}

/// A cloneable handle to one conversion engine.
#[derive(Clone)]
pub struct SharedEngine {
    inner: Arc<Mutex<Inner>>,
}

impl std::fmt::Debug for SharedEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let inner = self.lock();
        f.debug_struct("SharedEngine")
            .field("flavor", &inner.engine.flavor())
            .field("starting", &inner.starting)
            .field("sessions", &inner.sessions.len())
            .finish()
    }
}

impl SharedEngine {
    /// A handle to `engine`. Start the engine before or after.
    pub fn new(engine: Box<dyn ConversionEngine>) -> Self {
        Self::with(engine, false)
    }

    fn with(engine: Box<dyn ConversionEngine>, starting: bool) -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner {
                engine,
                generation: 0,
                starting,
                sessions: HashMap::new(),
                next_session: 0,
            })),
        }
    }

    /// Runs `make()` and the engine's `start` on a background thread. During
    /// warm-up, keys are typed directly and [`ConversionEngine::health`]
    /// reports `Starting`, so the keyboard opens at once and no key is
    /// dropped (design Section 3.7).
    /// If [`ConversionEngine::stop`] or [`Self::install`] cancels warm-up,
    /// the thread stops its engine when startup finishes without installing it.
    pub fn start_in_background<F>(make: F) -> Self
    where
        F: FnOnce() -> Box<dyn ConversionEngine> + Send + 'static,
    {
        let shared = Self::with(Self::direct(), true);
        let handle = shared.clone();
        let spawned = std::thread::Builder::new()
            .name("trimasel-engine-start".into())
            .spawn(move || handle.start_and_install(make(), 0));
        if spawned.is_err() {
            // No thread could be created: stay on direct input.
            shared.lock().starting = false;
        }
        shared
    }

    fn direct() -> Box<dyn ConversionEngine> {
        let mut fallback = AsciiFallbackEngine::new();
        let _ = fallback.start();
        Box::new(fallback)
    }

    fn start_and_install(&self, mut engine: Box<dyn ConversionEngine>, generation: u64) {
        // ResilientEngine::start never fails. Other engines report their
        // state through health(). Do not hold the typing lock during startup.
        let _ = engine.start();
        let mut unused = {
            let mut inner = self.lock();
            if inner.starting && inner.generation == generation {
                inner.replace_engine(engine)
            } else {
                engine
            }
        };
        unused.stop();
    }

    /// Start another round of recovery only after automatic retries ran out.
    /// A stale click or a second owner cannot restart a healthy or busy server.
    pub fn restart_if_needed(&self) -> bool {
        let mut inner = self.lock();
        if inner.starting || !inner.engine.needs_manual_restart() {
            return false;
        }

        // Take the engine only once the worker exists. If spawning fails the
        // stopped engine and its restart action are both still available.
        let generation = inner.generation;
        let handle = self.clone();
        inner.starting = std::thread::Builder::new()
            .name("trimasel-engine-restart".into())
            .spawn(move || {
                let (mut engine, generation) = {
                    let mut inner = handle.lock();
                    if !inner.starting || inner.generation != generation {
                        return;
                    }
                    let engine = inner.replace_engine(Self::direct());
                    inner.starting = true;
                    (engine, inner.generation)
                };
                // Only the outer sessions survive. They replay the current
                // field hints and context, including changes made during start.
                engine.stop();
                handle.start_and_install(engine, generation);
            })
            .is_ok();
        inner.starting
    }

    /// Replaces the engine. Sessions stay valid; each opens a session of
    /// the new engine on its next use. Call this only while no composition
    /// is open (direct input during warm-up never keeps one).
    pub fn install(&self, engine: Box<dyn ConversionEngine>) {
        let mut old = self.lock().replace_engine(engine);
        old.stop();
    }

    /// `true` until warm-up finishes or is cancelled.
    pub fn is_starting(&self) -> bool {
        self.lock().starting
    }

    /// Runs `f` on the engine itself, for calls outside the trait (for
    /// example the Zenz settings or a manual restart).
    pub fn with_engine<R>(&self, f: impl FnOnce(&mut dyn ConversionEngine) -> R) -> R {
        f(self.lock().engine.as_mut())
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // A panic in another owner must not take typing down with it.
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl ConversionEngine for SharedEngine {
    fn flavor(&self) -> EngineFlavor {
        self.lock().engine.flavor()
    }

    fn start(&mut self) -> EngineResult<()> {
        self.lock().engine.start()
    }

    fn stop(&mut self) {
        let mut inner = self.lock();
        inner.starting = false;
        inner.engine.stop();
        // The engine released its sessions; open them again on demand.
        inner.generation += 1;
    }

    fn health(&self) -> EngineHealth {
        let inner = self.lock();
        if inner.starting {
            EngineHealth::Starting
        } else {
            inner.engine.health()
        }
    }

    fn needs_manual_restart(&self) -> bool {
        let inner = self.lock();
        !inner.starting && inner.engine.needs_manual_restart()
    }

    fn capabilities(&self) -> EngineCapabilities {
        self.lock().engine.capabilities()
    }

    fn create_session(&mut self) -> EngineResult<SessionHandle> {
        let mut inner = self.lock();
        inner.next_session += 1;
        let handle = SessionHandle(inner.next_session);
        inner.sessions.insert(handle.0, Outer::default());
        Ok(handle)
    }

    fn delete_session(&mut self, session: SessionHandle) -> EngineResult<()> {
        let mut inner = self.lock();
        let current = inner.current(session);
        if inner.sessions.remove(&session.0).is_none() {
            return Err(EngineError::UnknownSession(session));
        }
        match current {
            Some(h) => inner.engine.delete_session(h),
            None => Ok(()),
        }
    }

    fn set_context(
        &mut self,
        session: SessionHandle,
        preceding_text: &str,
        following_text: &str,
    ) -> EngineResult<()> {
        let mut inner = self.lock();
        let outer = inner
            .sessions
            .get_mut(&session.0)
            .ok_or(EngineError::UnknownSession(session))?;
        outer.preceding = preceding_text.to_owned();
        outer.following = following_text.to_owned();
        // A session without an engine session gets the context when it is
        // opened (see `Inner::resolve`).
        match inner.current(session) {
            Some(h) => inner.engine.set_context(h, preceding_text, following_text),
            None => Ok(()),
        }
    }

    fn set_field_hint(&mut self, session: SessionHandle, hint: FieldHint) -> EngineResult<()> {
        let mut inner = self.lock();
        inner
            .sessions
            .get_mut(&session.0)
            .ok_or(EngineError::UnknownSession(session))?
            .hint = hint;
        match inner.current(session) {
            Some(h) => inner.engine.set_field_hint(h, hint),
            None => Ok(()),
        }
    }

    fn is_private(&self) -> bool {
        self.lock().engine.is_private()
    }

    fn key_delivered(&mut self, session: SessionHandle, key: KeyStroke) -> EngineResult<()> {
        let mut inner = self.lock();
        if !inner.sessions.contains_key(&session.0) {
            return Err(EngineError::UnknownSession(session));
        }
        match inner.current(session) {
            Some(h) => inner.engine.key_delivered(h, key),
            None => Ok(()),
        }
    }

    fn text_discarded(&mut self, session: SessionHandle, text: &str) -> EngineResult<()> {
        let mut inner = self.lock();
        if !inner.sessions.contains_key(&session.0) {
            return Err(EngineError::UnknownSession(session));
        }
        match inner.current(session) {
            Some(h) => inner.engine.text_discarded(h, text),
            None => Ok(()),
        }
    }

    fn send_key(
        &mut self,
        session: SessionHandle,
        key: KeyStroke,
    ) -> EngineResult<ConversionState> {
        let mut inner = self.lock();
        let h = inner.resolve(session)?;
        inner.engine.send_key(h, key)
    }

    fn send_action(
        &mut self,
        session: SessionHandle,
        action: EngineAction,
    ) -> EngineResult<ConversionState> {
        let mut inner = self.lock();
        if matches!(action, EngineAction::ResetContext) {
            let outer = inner
                .sessions
                .get_mut(&session.0)
                .ok_or(EngineError::UnknownSession(session))?;
            outer.preceding.clear();
            outer.following.clear();
        }
        let h = inner.resolve(session)?;
        inner.engine.send_action(h, action)
    }

    fn next_async_delay(&self, session: SessionHandle) -> Option<AsyncDelay> {
        let inner = self.lock();
        let h = inner.current(session)?;
        inner.engine.next_async_delay(h)
    }

    fn poll_async(&mut self, session: SessionHandle) -> EngineResult<Option<ConversionState>> {
        let mut inner = self.lock();
        match inner.current(session) {
            Some(h) => inner.engine.poll_async(h),
            None if inner.sessions.contains_key(&session.0) => Ok(None),
            None => Err(EngineError::UnknownSession(session)),
        }
    }

    /// Always `None`: a reference into the shared engine cannot outlive the
    /// lock. Use [`SharedEngine::with_engine`] for the Zenz settings.
    fn zenz(&mut self) -> Option<&mut dyn ZenzExtension> {
        None
    }

    fn clear_user_history(&mut self) -> EngineResult<()> {
        let mut inner = self.lock();
        if inner.starting {
            // Direct input stands in for the engine that owns the learning
            // data; reporting its `Ok` would claim a deletion that did not
            // happen.
            return Err(EngineError::Unavailable(
                "conversion is still starting".into(),
            ));
        }
        inner.engine.clear_user_history()
    }

    // The provided methods below take the lock once, so the two requests of
    // one step are not separated by another owner's request.

    fn commit_candidate(
        &mut self,
        session: SessionHandle,
        candidate: CandidateId,
    ) -> EngineResult<ConversionState> {
        let mut inner = self.lock();
        let h = inner.resolve(session)?;
        inner.engine.commit_candidate(h, candidate)
    }

    fn revert(&mut self, session: SessionHandle) -> EngineResult<ConversionState> {
        let mut inner = self.lock();
        let h = inner.resolve(session)?;
        inner.engine.revert(h)
    }

    fn reset(&mut self, session: SessionHandle) -> EngineResult<ConversionState> {
        let mut inner = self.lock();
        if let Some(outer) = inner.sessions.get_mut(&session.0) {
            outer.preceding.clear();
            outer.following.clear();
        }
        let h = inner.resolve(session)?;
        inner.engine.reset(h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Key, Preedit, PreeditSegment, SegmentStyle};
    use std::sync::mpsc;
    use std::time::Duration;

    /// Composes typed characters and records what it was told.
    #[derive(Default)]
    struct Recorder {
        log: Arc<Mutex<Vec<String>>>,
        next: u64,
        buffers: HashMap<u64, String>,
        delay: Option<AsyncDelay>,
        hint_error: Option<EngineError>,
        context_error: Option<EngineError>,
        restart: Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>,
        private: Arc<std::sync::atomic::AtomicBool>,
    }

    impl Recorder {
        fn new(log: &Arc<Mutex<Vec<String>>>) -> Self {
            Self {
                log: log.clone(),
                ..Self::default()
            }
        }

        fn note(&self, line: String) {
            self.log.lock().unwrap().push(line);
        }
    }

    impl ConversionEngine for Recorder {
        fn flavor(&self) -> EngineFlavor {
            EngineFlavor::Mozkey
        }
        fn needs_manual_restart(&self) -> bool {
            self.restart.is_some()
        }
        fn start(&mut self) -> EngineResult<()> {
            if let Some((entered, release)) = self.restart.take() {
                entered.send(()).unwrap();
                release.recv_timeout(Duration::from_secs(5)).unwrap();
            }
            Ok(())
        }
        fn stop(&mut self) {
            self.note("stop".into());
            self.buffers.clear();
        }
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
            self.buffers.insert(self.next, String::new());
            self.note(format!("create {}", self.next));
            Ok(SessionHandle(self.next))
        }
        fn delete_session(&mut self, session: SessionHandle) -> EngineResult<()> {
            self.note(format!("delete {}", session.0));
            self.buffers
                .remove(&session.0)
                .map(|_| ())
                .ok_or(EngineError::UnknownSession(session))
        }
        fn set_context(&mut self, session: SessionHandle, p: &str, f: &str) -> EngineResult<()> {
            self.note(format!("context {} {p:?} {f:?}", session.0));
            self.context_error.take().map_or(Ok(()), Err)
        }
        fn set_field_hint(&mut self, session: SessionHandle, hint: FieldHint) -> EngineResult<()> {
            self.note(format!("hint {} {}", session.0, hint.wire_name()));
            self.hint_error.take().map_or(Ok(()), Err)
        }
        fn is_private(&self) -> bool {
            self.private.load(std::sync::atomic::Ordering::SeqCst)
        }
        fn key_delivered(&mut self, session: SessionHandle, key: KeyStroke) -> EngineResult<()> {
            self.note(format!("delivered {} {:?}", session.0, key.key));
            Ok(())
        }
        fn text_discarded(&mut self, session: SessionHandle, text: &str) -> EngineResult<()> {
            self.note(format!("discarded {} {text:?}", session.0));
            Ok(())
        }
        fn send_key(
            &mut self,
            session: SessionHandle,
            key: KeyStroke,
        ) -> EngineResult<ConversionState> {
            let buffer = self
                .buffers
                .get_mut(&session.0)
                .ok_or(EngineError::UnknownSession(session))?;
            if let Key::Char(c) = key.key {
                buffer.push(c);
            }
            Ok(ConversionState {
                preedit: Preedit {
                    segments: vec![PreeditSegment {
                        text: buffer.clone(),
                        reading: None,
                        style: SegmentStyle::Underline,
                    }],
                    cursor: buffer.chars().count(),
                },
                consumed: true,
                ..ConversionState::default()
            })
        }
        fn send_action(
            &mut self,
            session: SessionHandle,
            action: EngineAction,
        ) -> EngineResult<ConversionState> {
            self.note(format!("action {} {action:?}", session.0));
            Ok(ConversionState::default())
        }
        fn next_async_delay(&self, _: SessionHandle) -> Option<AsyncDelay> {
            self.delay
        }
        fn poll_async(&mut self, _: SessionHandle) -> EngineResult<Option<ConversionState>> {
            Ok(self.delay.take().map(|_| ConversionState::default()))
        }
    }

    fn shared() -> (SharedEngine, Arc<Mutex<Vec<String>>>) {
        let log = Arc::new(Mutex::new(Vec::new()));
        (SharedEngine::new(Box::new(Recorder::new(&log))), log)
    }

    #[test]
    fn settling_an_idle_session_accepts_the_maximum_limit() {
        let mut engine = Recorder::default();
        let session = engine.create_session().unwrap();
        assert_eq!(engine.settle_async(session, Duration::MAX), Ok(None));
    }

    #[test]
    fn settling_skips_a_delay_that_exceeds_the_remaining_time() {
        let mut engine = Recorder {
            delay: Some(Duration::MAX),
            ..Recorder::default()
        };
        let session = engine.create_session().unwrap();
        let limit = Duration::from_millis(100);
        assert_eq!(engine.settle_async(session, limit), Ok(None));
        assert_eq!(engine.next_async_delay(session), Some(Duration::MAX));
    }

    #[test]
    fn two_owners_type_into_separate_sessions_of_one_engine() {
        let (mut a, log) = shared();
        let mut b = a.clone();
        let sa = a.create_session().unwrap();
        let sb = b.create_session().unwrap();
        assert_ne!(sa, sb);
        a.send_key(sa, 'k'.into()).unwrap();
        b.send_key(sb, 'x'.into()).unwrap();
        let state = a.send_key(sa, 'a'.into()).unwrap();
        assert_eq!(state.preedit.text(), "ka");
        assert_eq!(*log.lock().unwrap(), ["create 1", "create 2"]);
        // A handle of one owner is not a session of the engine itself.
        assert_eq!(
            a.send_key(SessionHandle(99), 'a'.into()),
            Err(EngineError::UnknownSession(SessionHandle(99)))
        );
    }

    #[test]
    fn failed_session_setup_is_reported_and_retried_before_input() {
        for fail_hint in [true, false] {
            let mut backend = Recorder::default();
            let log = backend.log.clone();
            let error = EngineError::Unavailable("setup failed".into());
            if fail_hint {
                backend.hint_error = Some(error.clone());
            } else {
                backend.context_error = Some(error.clone());
            }
            let mut engine = SharedEngine::new(Box::new(backend));
            let s = engine.create_session().unwrap();
            engine.set_field_hint(s, FieldHint::AsciiPreferred).unwrap();
            engine.set_context(s, "before", "after").unwrap();

            assert_eq!(engine.send_key(s, 'a'.into()), Err(error));
            let mut expected = vec!["create 1", "hint 1 ascii_preferred"];
            if !fail_hint {
                expected.push("context 1 \"before\" \"after\"");
            }
            expected.push("delete 1");
            assert_eq!(*log.lock().unwrap(), expected);

            assert_eq!(engine.send_key(s, 'b'.into()).unwrap().preedit.text(), "b");
            expected.extend([
                "create 2",
                "hint 2 ascii_preferred",
                "context 2 \"before\" \"after\"",
            ]);
            assert_eq!(*log.lock().unwrap(), expected);
        }
    }

    #[test]
    fn a_session_survives_an_engine_swap_with_its_context_and_hint() {
        let (mut a, _) = shared();
        let s = a.create_session().unwrap();
        a.set_context(s, "前の文", "").unwrap();
        a.set_field_hint(s, FieldHint::AsciiPreferred).unwrap();
        a.send_key(s, 'a'.into()).unwrap();

        let log = Arc::new(Mutex::new(Vec::new()));
        a.install(Box::new(Recorder::new(&log)));
        // The context is stored even before the new session exists.
        a.set_context(s, "前の文と次", "").unwrap();
        assert_eq!(a.poll_async(s), Ok(None));
        assert!(log.lock().unwrap().is_empty());
        let state = a.send_key(s, 'b'.into()).unwrap();
        assert_eq!(state.preedit.text(), "b", "the new engine starts empty");
        assert_eq!(
            *log.lock().unwrap(),
            [
                "create 1",
                "hint 1 ascii_preferred",
                "context 1 \"前の文と次\" \"\""
            ]
        );
        a.delete_session(s).unwrap();
        assert_eq!(log.lock().unwrap().last().unwrap(), "delete 1");
        assert_eq!(a.poll_async(s), Err(EngineError::UnknownSession(s)));
        assert_eq!(
            a.delete_session(s),
            Err(EngineError::UnknownSession(s)),
            "a deleted session is gone"
        );
    }

    #[test]
    fn reset_context_is_not_replayed_after_engine_swap() {
        let (mut engine, initial) = shared();
        let s = engine.create_session().unwrap();
        engine.set_context(s, "before", "after").unwrap();
        engine.send_action(s, EngineAction::ResetContext).unwrap();
        assert_eq!(
            *initial.lock().unwrap(),
            ["create 1", "action 1 ResetContext"]
        );

        let log = Arc::new(Mutex::new(Vec::new()));
        engine.install(Box::new(Recorder::new(&log)));
        engine.send_key(s, 'a'.into()).unwrap();
        assert_eq!(*log.lock().unwrap(), ["create 1"]);
    }

    #[test]
    fn stop_releases_engine_sessions_but_keeps_the_owners_handles() {
        let (mut a, log) = shared();
        let s = a.create_session().unwrap();
        a.send_key(s, 'a'.into()).unwrap();
        a.stop();
        let state = a.send_key(s, 'b'.into()).unwrap();
        assert_eq!(state.preedit.text(), "b");
        assert_eq!(*log.lock().unwrap(), ["create 1", "stop", "create 2"]);
    }

    fn blocked_restart() -> (Recorder, mpsc::Receiver<()>, mpsc::Sender<()>) {
        let (entered, started) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let recorder = Recorder {
            restart: Some((entered, wait)),
            ..Recorder::default()
        };
        (recorder, started, release)
    }

    #[test]
    fn manual_restart_allows_direct_typing_and_replays_only_current_context() {
        let (recorder, started, release) = blocked_restart();
        let log = recorder.log.clone();
        let mut engine = SharedEngine::new(Box::new(recorder));
        let s = engine.create_session().unwrap();
        engine.set_context(s, "before", "").unwrap();
        assert!(engine.needs_manual_restart());
        assert!(engine.restart_if_needed());
        started.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(!engine.needs_manual_restart());
        assert!(!engine.clone().restart_if_needed());
        assert_eq!(engine.health(), EngineHealth::Starting);
        assert_eq!(
            engine.send_key(s, 'a'.into()).unwrap().committed.as_deref(),
            Some("a")
        );
        engine.set_context(s, "after", "").unwrap();
        engine.set_field_hint(s, FieldHint::AsciiPreferred).unwrap();
        release.send(()).unwrap();
        wait_for_worker(&engine);
        assert!(!engine.restart_if_needed());
        assert_eq!(engine.send_key(s, 'k'.into()).unwrap().preedit.text(), "k");
        assert_eq!(
            *log.lock().unwrap(),
            [
                "stop",
                "create 1",
                "hint 1 ascii_preferred",
                "context 1 \"after\" \"\""
            ]
        );
    }

    #[test]
    fn a_late_manual_restart_cannot_undo_a_stop_or_another_restart() {
        for replace in [false, true] {
            let (old, started, release) = blocked_restart();
            let log = old.log.clone();
            let mut engine = SharedEngine::new(Box::new(old));
            assert!(engine.restart_if_needed());
            started.recv_timeout(Duration::from_secs(5)).unwrap();
            if replace {
                let (new, started_new, finish_new) = blocked_restart();
                engine.install(Box::new(new));
                assert!(engine.restart_if_needed());
                started_new.recv_timeout(Duration::from_secs(5)).unwrap();
                release.send(()).unwrap();
                for _ in 0..500 {
                    if log.lock().unwrap().len() == 2 {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
                assert_eq!(*log.lock().unwrap(), ["stop", "stop"]);
                assert!(engine.is_starting());
                finish_new.send(()).unwrap();
            } else {
                engine.stop();
                release.send(()).unwrap();
            }
            wait_for_worker(&engine);
            assert_eq!(*log.lock().unwrap(), ["stop", "stop"]);
            assert_eq!(engine.capabilities().kana_kanji, replace);
        }
    }

    fn wait_for_worker(engine: &SharedEngine) {
        for _ in 0..500 {
            if Arc::strong_count(&engine.inner) == 1 {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(Arc::strong_count(&engine.inner), 1);
        assert!(!engine.is_starting());
    }

    #[test]
    fn late_warm_up_cannot_undo_a_stop_or_replacement() {
        for replace in [false, true] {
            let (release, wait) = mpsc::channel::<()>();
            let late = Arc::new(Mutex::new(Vec::new()));
            let worker_log = late.clone();
            let mut engine = SharedEngine::start_in_background(move || {
                wait.recv().unwrap();
                Box::new(Recorder::new(&worker_log))
            });
            assert!(engine.is_starting());
            let replacement = Arc::new(Mutex::new(Vec::new()));
            if replace {
                engine.install(Box::new(Recorder::new(&replacement)));
            } else {
                engine.stop();
            }
            assert!(!engine.is_starting());
            release.send(()).unwrap();
            wait_for_worker(&engine);
            assert_eq!(*late.lock().unwrap(), ["stop"]);
            assert!(replacement.lock().unwrap().is_empty());
            assert_eq!(engine.capabilities().kana_kanji, replace);
        }
    }

    #[test]
    fn warm_up_types_directly_and_then_uses_the_started_engine() {
        let (release, wait) = mpsc::channel::<()>();
        let log = Arc::new(Mutex::new(Vec::new()));
        let engine_log = log.clone();
        let mut shared = SharedEngine::start_in_background(move || {
            let _ = wait.recv();
            Box::new(Recorder::new(&engine_log))
        });
        assert!(shared.is_starting());
        assert_eq!(shared.health(), EngineHealth::Starting);
        assert!(!shared.capabilities().kana_kanji);
        let s = shared.create_session().unwrap();
        let state = shared.send_key(s, 'a'.into()).unwrap();
        assert_eq!(state.committed.as_deref(), Some("a"), "typed directly");
        // The engine that owns the learning data is not there yet.
        assert!(matches!(
            shared.clear_user_history(),
            Err(EngineError::Unavailable(_))
        ));

        release.send(()).unwrap();
        for _ in 0..500 {
            if !shared.is_starting() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(!shared.is_starting());
        assert_eq!(shared.health(), EngineHealth::Ready);
        let state = shared.send_key(s, 'k'.into()).unwrap();
        assert_eq!(state.committed, None);
        assert_eq!(state.preedit.text(), "k", "the same session now composes");
    }

    #[test]
    fn one_step_methods_reach_the_engine_under_one_lock() {
        let (mut a, log) = shared();
        let s = a.create_session().unwrap();
        a.commit_candidate(s, CandidateId(3)).unwrap();
        a.revert(s).unwrap();
        assert_eq!(
            *log.lock().unwrap(),
            [
                "create 1",
                "action 1 SelectCandidate(CandidateId(3))",
                "action 1 Submit",
                "action 1 Revert"
            ]
        );
        assert!(a.zenz().is_none());
        assert_eq!(
            a.with_engine(|e| e.clear_user_history()),
            Err(EngineError::Unsupported("clear_user_history"))
        );
    }

    #[test]
    fn is_private_forwards_to_the_wrapped_engine() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let rec = Recorder::new(&log);
        let flag = rec.private.clone();
        let shared = SharedEngine::new(Box::new(rec));
        assert!(!shared.is_private());
        flag.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(shared.is_private());
    }

    #[test]
    fn key_delivered_and_text_discarded_forward_to_active_engine_session() {
        let (mut engine, log) = shared();
        let unknown = SessionHandle(99);
        assert_eq!(
            engine.key_delivered(unknown, Key::Backspace.into()),
            Err(EngineError::UnknownSession(unknown))
        );
        assert_eq!(
            engine.text_discarded(unknown, "abc"),
            Err(EngineError::UnknownSession(unknown))
        );

        // Before an inner session exists, hooks succeed without opening one.
        let unused = engine.create_session().unwrap();
        let s = engine.create_session().unwrap();
        engine.key_delivered(unused, Key::Backspace.into()).unwrap();
        engine.key_delivered(s, Key::Backspace.into()).unwrap();
        engine.text_discarded(s, "abc").unwrap();
        assert!(log.lock().unwrap().is_empty());

        // Once opened on the current engine, hooks forward with the inner
        // handle (outer SessionHandle(2) maps to inner SessionHandle(1)).
        engine.send_key(s, 'a'.into()).unwrap();
        engine.key_delivered(s, Key::Backspace.into()).unwrap();
        engine.text_discarded(s, "hi").unwrap();
        assert_eq!(
            *log.lock().unwrap(),
            ["create 1", "delivered 1 Backspace", "discarded 1 \"hi\""]
        );

        // After an engine swap, hooks wait until the session opens on the new
        // engine and then forward there.
        let log2 = Arc::new(Mutex::new(Vec::new()));
        engine.install(Box::new(Recorder::new(&log2)));
        engine.key_delivered(s, Key::Left.into()).unwrap();
        engine.text_discarded(s, "old").unwrap();
        assert!(log2.lock().unwrap().is_empty());

        engine.send_key(s, 'b'.into()).unwrap();
        engine.key_delivered(s, Key::Left.into()).unwrap();
        engine.text_discarded(s, "new").unwrap();
        assert_eq!(
            *log2.lock().unwrap(),
            ["create 1", "delivered 1 Left", "discarded 1 \"new\""]
        );
    }
}
