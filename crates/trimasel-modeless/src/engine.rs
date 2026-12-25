//! `ModelessEngine`: the no-mode-switch layer as a [`ConversionEngine`].
//!
//! The keyboard overlay and the local protocol server both talk to the
//! `ConversionEngine` trait. This adapter puts one [`ModelessComposer`]
//! behind every session, so both get the language decision, the two-way
//! `英 / あ` override, and local learning without knowing about this crate:
//!
//! - Keys go to the composer. `EngineAction::TransliterateHalfAscii`, which
//!   the `英 / あ` key sends, becomes the two-way toggle.
//! - The candidate strip of the composer (the typed keys, the kana, the
//!   mixed reading, and the engine's candidates) is returned as an ordinary
//!   candidate list. Entries that are not engine candidates use the reserved
//!   identifiers below.
//! - [`ConversionEngine::set_field_hint`] reaches the composer, so
//!   `ascii_preferred` and private fields behave as Issue #8 describes.
//! - [`ModelessControl`] carries the manual private mode and reports the
//!   language of the word being typed.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use trimasel_conversion::{
    AsyncDelay, Candidate, CandidateId, CandidateList, ConversionEngine, ConversionState,
    EngineAction, EngineCapabilities, EngineError, EngineFlavor, EngineHealth, EngineResult,
    FieldHint, Key, KeyStroke, SessionHandle, ZenzExtension,
};

use crate::classify::TokenLanguage;
use crate::composer::{
    ClearReport, ComposerConfig, ComposerState, ModelessComposer, ViewCandidateId,
};
use crate::store::OverrideStore;

/// Candidate identifier of the keys exactly as typed (half-width ASCII).
/// Mozc's own identifiers are small positive and negative numbers, so the
/// lowest values of `i32` never collide with them.
pub const RAW_ASCII_CANDIDATE: CandidateId = CandidateId(i32::MIN);
/// Candidate identifier of the composition as shown (kana).
pub const COMPOSITION_CANDIDATE: CandidateId = CandidateId(i32::MIN + 1);
/// Candidate identifier of the mixed reading (English runs as typed,
/// Japanese runs as kana).
pub const MIXED_CANDIDATE: CandidateId = CandidateId(i32::MIN + 2);

fn engine_id(id: ViewCandidateId) -> CandidateId {
    match id {
        ViewCandidateId::Engine(c) => c,
        ViewCandidateId::RawAscii => RAW_ASCII_CANDIDATE,
        ViewCandidateId::Composition => COMPOSITION_CANDIDATE,
        ViewCandidateId::Mixed => MIXED_CANDIDATE,
    }
}

fn view_id(id: CandidateId) -> ViewCandidateId {
    match id {
        RAW_ASCII_CANDIDATE => ViewCandidateId::RawAscii,
        COMPOSITION_CANDIDATE => ViewCandidateId::Composition,
        MIXED_CANDIDATE => ViewCandidateId::Mixed,
        other => ViewCandidateId::Engine(other),
    }
}

#[derive(Debug, Default)]
struct ControlState {
    private: AtomicBool,
    word: Mutex<Option<(Weak<()>, TokenLanguage)>>,
}

/// Switches and status shared between the keyboard and a
/// [`ModelessEngine`], which may run on another thread.
///
/// A clone is another handle to the same switches.
#[derive(Clone, Debug, Default)]
pub struct ModelessControl {
    state: Arc<ControlState>,
}

impl ModelessControl {
    pub fn new() -> Self {
        Self::default()
    }

    /// Turns the manual private mode on or off. It takes effect with the
    /// next key or action of each session: while it is on, keys are typed
    /// as they are, nothing reaches the conversion engine, and nothing is
    /// learned.
    pub fn set_private(&self, on: bool) {
        self.state.private.store(on, Ordering::SeqCst);
    }

    /// `true` while the manual private mode is on.
    pub fn is_private(&self) -> bool {
        self.state.private.load(Ordering::SeqCst)
    }

    /// Language of the word being typed in the session used last, for the
    /// `英 / あ` key. `None` when nothing is being typed or manual private
    /// mode is on.
    pub fn word_language(&self) -> Option<TokenLanguage> {
        if self.is_private() {
            return None;
        }
        let word = self.state.word.lock().unwrap_or_else(|e| e.into_inner());
        let (session, language) = word.as_ref()?;
        (session.strong_count() > 0).then_some(*language)
    }

    fn set_word(&self, session: &Arc<()>, language: Option<TokenLanguage>) {
        let mut word = self.state.word.lock().unwrap_or_else(|e| e.into_inner());
        *word = language.map(|language| (Arc::downgrade(session), language));
    }

    fn update_word_if(&self, session: &Arc<()>, language: Option<TokenLanguage>) {
        let mut word = self.state.word.lock().unwrap_or_else(|e| e.into_inner());
        if word
            .as_ref()
            .is_some_and(|(owner, _)| owner.ptr_eq(&Arc::downgrade(session)))
        {
            *word = language.map(|language| (Arc::downgrade(session), language));
        }
    }
}

struct Session<E: ConversionEngine + Clone> {
    composer: ModelessComposer<E>,
    lifetime: Arc<()>,
}

/// The no-mode-switch layer over a shared conversion engine.
///
/// `E` is a cloneable handle to one engine (for example
/// `trimasel_conversion::SharedEngine`): every session's composer holds its
/// own clone and its own engine session.
pub struct ModelessEngine<E: ConversionEngine + Clone> {
    engine: E,
    store: OverrideStore,
    control: ModelessControl,
    config: ComposerConfig,
    sessions: HashMap<u64, Session<E>>,
    next_session: u64,
}

impl<E: ConversionEngine + Clone> std::fmt::Debug for ModelessEngine<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Typed text is deliberately left out of debug output.
        f.debug_struct("ModelessEngine")
            .field("flavor", &self.engine.flavor())
            .field("sessions", &self.sessions.len())
            .field("private", &self.control.is_private())
            .finish_non_exhaustive()
    }
}

impl<E: ConversionEngine + Clone> ModelessEngine<E> {
    /// A layer over `engine` that learns into `store`. Pass clones of one
    /// store and one engine handle to every layer of the application.
    pub fn new(engine: E, store: OverrideStore) -> Self {
        Self::with_control(engine, store, ModelessControl::new())
    }

    pub fn with_control(engine: E, store: OverrideStore, control: ModelessControl) -> Self {
        Self {
            engine,
            store,
            control,
            config: ComposerConfig::default(),
            sessions: HashMap::new(),
            next_session: 0,
        }
    }

    /// The switches of this layer.
    pub fn control(&self) -> ModelessControl {
        self.control.clone()
    }

    pub fn store(&self) -> &OverrideStore {
        &self.store
    }

    /// Deletes TRIMASEL's override store and the engine's learning data,
    /// and reports each part.
    pub fn clear_learning_history(&mut self) -> ClearReport {
        ClearReport {
            overrides: self.store.clear(),
            engine: self.engine.clear_user_history(),
        }
    }

    /// Applies the private switch to `session`'s composer. Returns the
    /// composer and, when enabling private mode discards a visible
    /// composition or candidate list, the resulting idle view.
    fn sync_private(
        &mut self,
        session: SessionHandle,
    ) -> EngineResult<(&mut ModelessComposer<E>, Option<ComposerState>)> {
        let private = self.control.is_private();
        let entry = self
            .sessions
            .get_mut(&session.0)
            .ok_or(EngineError::UnknownSession(session))?;
        let composer = &mut entry.composer;
        if composer.private_toggle() == private {
            return Ok((composer, None));
        }
        let before = composer.state();
        let had_ui = !before.is_idle() || !before.candidates.is_empty();
        let result = composer.set_private(private);
        if private {
            self.control.update_word_if(&entry.lifetime, None);
        }
        let state = result?;
        let discarded = (private && had_ui).then_some(state);
        Ok((composer, discarded))
    }

    /// The composer of `session`, with the private switch applied.
    fn composer(&mut self, session: SessionHandle) -> EngineResult<&mut ModelessComposer<E>> {
        Ok(self.sync_private(session)?.0)
    }

    fn finish(&self, session: SessionHandle, state: ComposerState) -> ConversionState {
        self.control
            .set_word(&self.sessions[&session.0].lifetime, state.language);
        conversion_state(state)
    }

    fn finish_result(
        &self,
        session: SessionHandle,
        result: EngineResult<ComposerState>,
    ) -> EngineResult<ConversionState> {
        match result {
            Ok(state) => Ok(self.finish(session, state)),
            Err(error) => {
                let entry = &self.sessions[&session.0];
                self.control
                    .update_word_if(&entry.lifetime, entry.composer.state().language);
                Err(error)
            }
        }
    }
}

/// The composer's view as engine-neutral state.
fn conversion_state(state: ComposerState) -> ConversionState {
    let candidates = (!state.candidates.is_empty()).then(|| CandidateList {
        total: state.candidates.len(),
        focused: state.focused,
        candidates: state
            .candidates
            .into_iter()
            .map(|c| Candidate {
                id: engine_id(c.id),
                text: c.text,
                annotation: c.annotation,
            })
            .collect(),
    });
    ConversionState {
        committed: state.committed,
        preedit: state.preedit,
        candidates,
        consumed: state.consumed,
        async_pending: state.async_pending,
        zenz_applied: state.zenz_applied,
    }
}

impl<E: ConversionEngine + Clone> ConversionEngine for ModelessEngine<E> {
    fn flavor(&self) -> EngineFlavor {
        self.engine.flavor()
    }

    fn start(&mut self) -> EngineResult<()> {
        self.engine.start()
    }

    fn stop(&mut self) {
        for (_, Session { mut composer, .. }) in self.sessions.drain() {
            let _ = composer.close();
        }
        self.engine.stop();
    }

    fn health(&self) -> EngineHealth {
        self.engine.health()
    }

    fn capabilities(&self) -> EngineCapabilities {
        self.engine.capabilities()
    }

    fn create_session(&mut self) -> EngineResult<SessionHandle> {
        let mut composer = ModelessComposer::with_config(
            self.engine.clone(),
            self.store.clone(),
            self.config.clone(),
        );
        if self.control.is_private() {
            composer.set_private(true)?;
        }
        self.next_session += 1;
        self.sessions.insert(
            self.next_session,
            Session {
                composer,
                lifetime: Arc::new(()),
            },
        );
        Ok(SessionHandle(self.next_session))
    }

    fn delete_session(&mut self, session: SessionHandle) -> EngineResult<()> {
        let Session { mut composer, .. } = self
            .sessions
            .remove(&session.0)
            .ok_or(EngineError::UnknownSession(session))?;
        composer.close()
    }

    fn set_context(
        &mut self,
        session: SessionHandle,
        preceding_text: &str,
        following_text: &str,
    ) -> EngineResult<()> {
        // The composer drops the context of a private field by itself.
        self.composer(session)?
            .set_context(preceding_text, following_text);
        Ok(())
    }

    fn set_field_hint(&mut self, session: SessionHandle, hint: FieldHint) -> EngineResult<()> {
        let result = self.composer(session)?.set_field_hint(hint);
        let entry = &self.sessions[&session.0];
        self.control
            .update_word_if(&entry.lifetime, entry.composer.state().language);
        result?;
        Ok(())
    }

    fn is_private(&self) -> bool {
        self.control.is_private() || self.engine.is_private()
    }

    fn key_delivered(&mut self, session: SessionHandle, key: KeyStroke) -> EngineResult<()> {
        self.composer(session)?.key_delivered(key.key);
        Ok(())
    }

    fn text_discarded(&mut self, session: SessionHandle, text: &str) -> EngineResult<()> {
        self.composer(session)?.text_discarded(text);
        Ok(())
    }

    fn send_key(
        &mut self,
        session: SessionHandle,
        key: KeyStroke,
    ) -> EngineResult<ConversionState> {
        let result = self.composer(session)?.key(key);
        self.finish_result(session, result)
    }

    fn send_action(
        &mut self,
        session: SessionHandle,
        action: EngineAction,
    ) -> EngineResult<ConversionState> {
        let composer = self.composer(session)?;
        let result = match action {
            EngineAction::Convert => composer.key(KeyStroke::plain(Key::Space)),
            EngineAction::Submit => composer.key(KeyStroke::plain(Key::Enter)).map(|mut state| {
                // `Enter` with nothing composed belongs to the target field;
                // as an action it is simply done.
                state.consumed = true;
                state
            }),
            EngineAction::Revert => composer.revert(),
            EngineAction::SelectCandidate(id) => composer.select(view_id(id)),
            EngineAction::HighlightCandidate(id) => match view_id(id) {
                ViewCandidateId::Engine(c) => composer.highlight(c),
                // The other entries have no focus of their own to move.
                _ => Ok(composer.state()),
            },
            EngineAction::MoveSegment(direction) => composer.move_segment(direction),
            EngineAction::ResizeSegment(delta) => composer.resize_segment(delta),
            // The `英 / あ` key: the two-way override instead of a one-way
            // transliteration.
            EngineAction::TransliterateHalfAscii => composer.toggle_language(),
            // The romaji keyboard has no katakana key; the engine's
            // candidates already offer katakana.
            EngineAction::TransliterateKatakana => Ok(composer.state()),
            EngineAction::ResetContext => {
                // Ending the engine session forgets its conversion history.
                composer.revert().and_then(|_| composer.close()).map(|()| {
                    composer.set_context("", "");
                    composer.state()
                })
            }
        };
        self.finish_result(session, result)
    }

    fn next_async_delay(&self, session: SessionHandle) -> Option<AsyncDelay> {
        if self.control.is_private() {
            return None;
        }
        self.sessions.get(&session.0)?.composer.next_async_delay()
    }

    fn poll_async(&mut self, session: SessionHandle) -> EngineResult<Option<ConversionState>> {
        let (composer, discarded) = self.sync_private(session)?;
        if let Some(discarded) = discarded {
            return Ok(Some(conversion_state(discarded)));
        }
        let Some(state) = composer.poll_async()? else {
            return Ok(None);
        };
        self.control
            .update_word_if(&self.sessions[&session.0].lifetime, state.language);
        Ok(Some(conversion_state(state)))
    }

    fn zenz(&mut self) -> Option<&mut dyn ZenzExtension> {
        self.engine.zenz()
    }

    /// Deletes the override store and the engine's learning data. The first
    /// failure is reported; use [`ModelessEngine::clear_learning_history`]
    /// to see both parts.
    fn clear_user_history(&mut self) -> EngineResult<()> {
        let report = self.clear_learning_history();
        if let Err(e) = report.overrides {
            return Err(EngineError::Rejected(format!(
                "the learned word choices could not be deleted: {e}"
            )));
        }
        report.engine
    }

    fn commit_candidate(
        &mut self,
        session: SessionHandle,
        candidate: CandidateId,
    ) -> EngineResult<ConversionState> {
        // The composer's `select` already commits the whole composition.
        self.send_action(session, EngineAction::SelectCandidate(candidate))
    }
}
