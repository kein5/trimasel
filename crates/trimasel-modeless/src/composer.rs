//! `ModelessComposer`: TRIMASEL's no-mode-switch input controller above the
//! `ConversionEngine` boundary (design Section 3.6).
//!
//! The composer receives every key from the keyboard and decides, token by
//! token, whether the keys become Japanese (through the conversion engine)
//! or stay English (as typed). It never needs a global input mode:
//!
//! - Every key of the active token is also sent to the engine, so Mozc's
//!   Japanese reading and candidates stay intact and one press away even
//!   while the token is shown as English (non-destructive promotion).
//! - `Space` after an English token commits it with a half-width space;
//!   after a Japanese token it starts or continues conversion.
//! - `英 / あ` flips the active token; the choice is remembered in the
//!   local override store when the token is committed.
//! - An English word typed directly before Japanese (`githubno`) is split
//!   off while typing, so the engine only sees the Japanese part.
//! - In private mode (password fields or the manual toggle) and in direct
//!   fields (`ascii_only`, `url`), keys are typed as they are: nothing is
//!   sent to the engine and nothing is learned.

use std::io;
use std::time::Duration;

use trimasel_conversion::{
    CandidateId, ConversionEngine, ConversionState, EngineAction, EngineResult, Key, KeyStroke,
    Preedit, PreeditSegment, SegmentDirection, SegmentStyle, SessionHandle,
};

use crate::classify::{
    self, Context, Decision, FieldHint, Language, NoPreferences, Preferences, Reason, Stage,
    TokenLanguage,
};
use crate::lexicon::Lexicon;
use crate::romaji::{self, Completion};
use crate::store::OverrideStore;
use crate::syntax;

/// Settings of the composer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComposerConfig {
    /// Append committed text to the preceding context sent to the engine,
    /// so Mozc and Zenz see what was typed before in this session.
    pub track_context: bool,
    /// Longest preceding context kept, in characters including delivered line breaks.
    pub context_limit: usize,
}

impl Default for ComposerConfig {
    fn default() -> Self {
        Self {
            track_context: true,
            context_limit: 200,
        }
    }
}

/// Identifies an entry of the composer's candidate strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ViewCandidateId {
    /// A candidate of the conversion engine.
    Engine(CandidateId),
    /// The keys exactly as typed (half-width ASCII).
    RawAscii,
    /// The engine's current composition as shown (kana, or live-converted
    /// text).
    Composition,
    /// The mixed reading of the token (English runs as typed, Japanese runs
    /// as kana).
    Mixed,
}

/// One entry of the candidate strip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewCandidate {
    pub id: ViewCandidateId,
    pub text: String,
    pub annotation: Option<String>,
    /// Language the entry commits as (for the strip's label).
    pub language: Language,
}

/// What the keyboard UI shows after a key or command.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ComposerState {
    /// Text committed by this step; deliver it to the target field.
    pub committed: Option<String>,
    pub preedit: Preedit,
    /// Candidate strip, the primary interpretation first.
    pub candidates: Vec<ViewCandidate>,
    pub focused: Option<usize>,
    /// Language of the active token (for the `英 / あ` key label).
    pub language: Option<TokenLanguage>,
    /// Why the active token has that language.
    pub reason: Option<Reason>,
    /// `false` when the composer did not use the key; the caller sends it
    /// to the target field (for example `Enter` with nothing composed).
    pub consumed: bool,
    pub async_pending: bool,
    pub zenz_applied: bool,
    /// Private mode is on: nothing reaches the engine or the learning
    /// store.
    pub private: bool,
}

impl ComposerState {
    /// `true` when nothing is being composed.
    pub fn is_idle(&self) -> bool {
        self.preedit.segments.is_empty()
    }
}

/// Result of "Clear learning history".
#[derive(Debug)]
pub struct ClearReport {
    /// TRIMASEL's override store (memory and file).
    pub overrides: io::Result<()>,
    /// The engine's own learning data (Mozc user history and prediction).
    pub engine: EngineResult<()>,
}

impl ClearReport {
    pub fn is_complete(&self) -> bool {
        self.overrides.is_ok() && self.engine.is_ok()
    }
}

/// A run settled inside the current composition but not committed yet.
#[derive(Clone, Debug)]
struct Pinned {
    text: String,
    language: Language,
    /// Raw keys for English runs, so Backspace and `英 / あ` can reopen
    /// them.
    raw: Option<String>,
}

/// The token being typed.
#[derive(Clone, Debug)]
struct Token {
    raw: String,
    /// Language of the word before this token (across a word boundary).
    previous: Option<Language>,
    /// Language the user chose with `英 / あ`.
    forced: Option<Language>,
    /// The user chose the language (toggle or candidate); learn it.
    manual: bool,
    /// The composer resolved a mixed token down to this last run.
    settled: Option<(Language, Reason)>,
    /// The engine owns the composition (cursor editing); raw keys are no
    /// longer authoritative.
    managed: bool,
    /// The engine is converting (Japanese view after `Space`).
    converting: bool,
}

impl Token {
    fn candidate_language(&self, text: &str) -> Language {
        if text == self.raw && !classify::is_kana(&self.raw) {
            Language::English
        } else {
            Language::Japanese
        }
    }

    fn new(raw: String, previous: Option<Language>) -> Self {
        Self {
            raw,
            previous,
            forced: None,
            manual: false,
            settled: None,
            managed: false,
            converting: false,
        }
    }
}

/// Text committed and whether the key was used, for one step.
#[derive(Debug, Default)]
struct Step {
    committed: String,
    consumed: bool,
}

impl Step {
    fn used() -> Self {
        Self {
            committed: String::new(),
            consumed: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Trigger {
    Space,
    Enter,
}

/// The no-mode-switch input controller.
pub struct ModelessComposer<E: ConversionEngine> {
    engine: E,
    store: OverrideStore,
    lexicon: &'static Lexicon,
    config: ComposerConfig,
    session: Option<SessionHandle>,
    /// The engine session remembers words that no longer stand before the
    /// cursor. The next word started with nothing composed gets a new one.
    session_outdated: bool,
    hint: FieldHint,
    private_toggle: bool,
    preceding: String,
    following: String,
    context_sent: Option<(String, String)>,
    previous: Option<Language>,
    pinned: Vec<Pinned>,
    token: Option<Token>,
    engine_state: ConversionState,
    storage_error: Option<io::Error>,
}

impl<E: ConversionEngine> std::fmt::Debug for ModelessComposer<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Typed text is deliberately left out of debug output.
        f.debug_struct("ModelessComposer")
            .field("hint", &self.hint)
            .field("private", &self.is_private())
            .field("composing", &self.has_composition())
            .finish_non_exhaustive()
    }
}

/// Stands for a delivered `Enter` in the preceding context, so `Backspace`
/// takes back the line break before any text. The engine never sees it. A
/// Unicode noncharacter, because the text of a real field cannot contain it.
const LINE_BREAK: char = '\u{fdd0}';

fn plain(c: char) -> KeyStroke {
    KeyStroke::plain(Key::Char(c))
}

fn japanese_letter(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{30ff}' | '\u{4e00}'..='\u{9fff}')
}

// Laughter is written with ASCII letters but does not make the Japanese
// word before it English. Whitespace separates a standalone "www".
fn japanese_laughter(word: &str) -> bool {
    word.ends_with('w') && word.trim_end_matches('w').ends_with(japanese_letter)
}

/// Language of the last word of `text`, if it is clearly one or the other.
fn language_of_text(text: &str) -> Option<Language> {
    let word = text.trim_end_matches(|c: char| {
        c == LINE_BREAK || c.is_whitespace() || syntax::is_edge_punctuation(c)
    });
    let c = word.chars().next_back()?;
    if japanese_letter(c) || japanese_laughter(word) {
        Some(Language::Japanese)
    } else if c.is_ascii_alphanumeric() {
        Some(Language::English)
    } else {
        None
    }
}

/// The runs of a mixed token as shown. Only the last run can still be in the
/// middle of a syllable, so `last` says whether it is shown as being typed
/// or as it would be committed.
fn mixed_texts(d: &Decision, last: Stage) -> Vec<String> {
    let end = d.runs.len().saturating_sub(1);
    d.runs
        .iter()
        .enumerate()
        .map(|(i, r)| classify::display_text(r, if i == end { last } else { Stage::Final }))
        .collect()
}

fn keep_last_chars(s: &mut String, limit: usize) {
    let n = s.chars().count();
    if n > limit {
        let cut = s.char_indices().nth(n - limit).map_or(s.len(), |(i, _)| i);
        s.drain(..cut);
    }
}

impl<E: ConversionEngine> ModelessComposer<E> {
    pub fn new(engine: E, store: OverrideStore) -> Self {
        Self::with_config(engine, store, ComposerConfig::default())
    }

    pub fn with_config(engine: E, store: OverrideStore, config: ComposerConfig) -> Self {
        Self {
            engine,
            store,
            lexicon: Lexicon::builtin(),
            config,
            session: None,
            session_outdated: false,
            hint: FieldHint::Chat,
            private_toggle: false,
            preceding: String::new(),
            following: String::new(),
            context_sent: None,
            previous: None,
            pinned: Vec::new(),
            token: None,
            engine_state: ConversionState::default(),
            storage_error: None,
        }
    }

    pub fn engine(&self) -> &E {
        &self.engine
    }

    pub fn engine_mut(&mut self) -> &mut E {
        &mut self.engine
    }

    pub fn store(&self) -> &OverrideStore {
        &self.store
    }

    /// The last error from writing the override store, if any. Typing is
    /// never interrupted by a storage error.
    pub fn take_storage_error(&mut self) -> Option<io::Error> {
        self.storage_error.take()
    }

    pub fn field_hint(&self) -> FieldHint {
        self.hint
    }

    /// `true` in private mode (password field or the manual toggle).
    pub fn is_private(&self) -> bool {
        self.private_toggle || self.hint == FieldHint::Password
    }

    /// `true` when keys are typed directly (private mode, `ascii_only`, or
    /// `url`).
    pub fn is_direct(&self) -> bool {
        self.private_toggle || self.hint.is_direct()
    }

    fn has_composition(&self) -> bool {
        self.token.is_some() || !self.pinned.is_empty()
    }

    /// Sets the kind of the target field. Entering a direct or private
    /// field discards any composition without committing it; call this when
    /// a new field opens.
    pub fn set_field_hint(&mut self, hint: FieldHint) -> EngineResult<ComposerState> {
        let was_direct = self.is_direct();
        self.hint = hint;
        self.enter_mode(was_direct)
    }

    /// Turns the manual private mode on or off.
    pub fn set_private(&mut self, on: bool) -> EngineResult<ComposerState> {
        let was_direct = self.is_direct();
        self.private_toggle = on;
        self.enter_mode(was_direct)
    }

    fn enter_mode(&mut self, was_direct: bool) -> EngineResult<ComposerState> {
        if self.is_private() {
            // Field context of a private field is never kept or sent.
            self.preceding.clear();
            self.following.clear();
            self.previous = None;
        }
        if self.is_direct() && !was_direct {
            self.discard()?;
        }
        Ok(self.view(Step::used()))
    }

    /// Text around the cursor of the target field. It reaches the engine
    /// with the next key (never in private mode).
    pub fn set_context(&mut self, preceding: &str, following: &str) {
        if self.is_private() {
            return;
        }
        self.preceding = preceding.to_owned();
        self.following = following.to_owned();
        keep_last_chars(&mut self.preceding, self.config.context_limit);
        self.previous = language_of_text(&self.preceding);
    }

    /// Follows a key the composer left unused once the target field received
    /// it, so deleted text, or text the cursor moved away from, no longer
    /// counts as context. Not needed by callers that report the field's
    /// real text with [`set_context`](Self::set_context).
    pub fn key_delivered(&mut self, key: Key) {
        if !self.config.track_context || self.is_private() {
            return;
        }
        match key {
            Key::Backspace => {
                self.preceding.pop();
                self.previous = language_of_text(&self.preceding);
            }
            // The earlier line stays useful for the next one.
            Key::Enter => {
                self.preceding.push(LINE_BREAK);
                let before = self.preceding.len();
                keep_last_chars(&mut self.preceding, self.config.context_limit);
                if self.preceding.len() < before {
                    self.previous = language_of_text(&self.preceding);
                }
            }
            // Other text, or none, stands before the cursor now.
            Key::Tab | Key::Left | Key::Right | Key::Up | Key::Down | Key::Home | Key::End => {
                self.preceding.clear();
                self.following.clear();
                self.previous = None;
            }
            Key::Char(_) | Key::Space | Key::Delete | Key::Escape => return,
        }
        self.check_session();
    }

    /// Takes `text`, the end of the committed text, out of the context: it
    /// never reached the target field and will not be sent again. A word
    /// already being typed after it stays as it is. Not needed by callers
    /// that report the field's real text with
    /// [`set_context`](Self::set_context).
    pub fn text_discarded(&mut self, text: &str) {
        if !self.config.track_context || self.is_private() {
            return;
        }
        if let Some(rest) = self.preceding.strip_suffix(text) {
            self.preceding.truncate(rest.len());
        } else if text.ends_with(&self.preceding) {
            // Of a long text only the end was recorded.
            self.preceding.clear();
        }
        self.previous = language_of_text(&self.preceding);
        self.check_session();
    }

    /// Told nothing about the field, the engine would go on converting
    /// after the words it committed before. A new session does not know
    /// them.
    fn check_session(&mut self) {
        if self.preceding.chars().all(|c| c == LINE_BREAK) {
            self.session_outdated = true;
        }
    }

    /// The current view without committing anything.
    pub fn state(&self) -> ComposerState {
        self.view(Step::used())
    }

    /// Deletes TRIMASEL's override store and the engine's learning data.
    /// Ranking returns to the defaults.
    pub fn clear_learning_history(&mut self) -> ClearReport {
        let overrides = self.store.clear();
        let engine = self.engine.clear_user_history();
        ClearReport { overrides, engine }
    }

    /// The `取消` (Clear) key: discards the composition without committing
    /// anything. Learning is not touched.
    pub fn revert(&mut self) -> EngineResult<ComposerState> {
        self.discard()?;
        Ok(self.view(Step::used()))
    }

    /// `true` when the manual private mode is on (not counting password
    /// fields).
    pub fn private_toggle(&self) -> bool {
        self.private_toggle
    }

    /// Ends the engine session.
    pub fn close(&mut self) -> EngineResult<()> {
        self.token = None;
        self.pinned.clear();
        self.engine_state = ConversionState::default();
        self.context_sent = None;
        if let Some(s) = self.session.take() {
            self.engine.delete_session(s)?;
        }
        Ok(())
    }

    // ----- engine plumbing -------------------------------------------------

    fn session(&mut self) -> EngineResult<SessionHandle> {
        if self.session_outdated && !self.has_composition() {
            // A failing engine reports the failure again for the new session.
            let _ = self.close();
        }
        if let Some(s) = self.session {
            return Ok(s);
        }
        let s = self.engine.create_session()?;
        self.session = Some(s);
        self.session_outdated = false;
        self.context_sent = None;
        Ok(s)
    }

    fn engine_ready(&self) -> bool {
        self.engine.capabilities().kana_kanji
    }

    fn pinned_text(&self) -> String {
        self.pinned.iter().map(|p| p.text.as_str()).collect()
    }

    fn sync_context(&mut self, session: SessionHandle) -> EngineResult<()> {
        let mut preceding = self.preceding.replace(LINE_BREAK, "");
        preceding.push_str(&self.pinned_text());
        keep_last_chars(&mut preceding, self.config.context_limit);
        let desired = (preceding, self.following.clone());
        if self.context_sent.as_ref() != Some(&desired) {
            self.engine.set_context(session, &desired.0, &desired.1)?;
            self.context_sent = Some(desired);
        }
        Ok(())
    }

    fn send_char(&mut self, session: SessionHandle, c: char) -> EngineResult<ConversionState> {
        self.engine.send_key(session, plain(c.to_ascii_lowercase()))
    }

    /// Makes the engine composition equal to `raw` (revert, then type it
    /// again). The engine's own commits during the replay are ignored: the
    /// composer builds every committed string itself.
    fn replay(&mut self, raw: &str) -> EngineResult<()> {
        let s = self.session()?;
        self.sync_context(s)?;
        let mut state = if self.engine_ready() {
            self.engine.revert(s)?
        } else {
            ConversionState::default()
        };
        for c in raw.chars() {
            if !self.engine_ready() {
                self.engine_state = ConversionState::default();
                return Ok(());
            }
            state = self.send_char(s, c)?;
        }
        if !self.engine_ready() {
            self.engine_state = ConversionState::default();
            return Ok(());
        }
        if let Some(t) = self.token.as_mut() {
            t.converting = false;
        }
        self.engine_state = state;
        Ok(())
    }

    fn revert_engine(&mut self) -> EngineResult<()> {
        if let Some(s) = self.session {
            self.engine.revert(s)?;
        }
        self.engine_state = ConversionState::default();
        Ok(())
    }

    /// Discards the composition without committing.
    fn discard(&mut self) -> EngineResult<()> {
        let had = self.has_composition();
        self.token = None;
        self.pinned.clear();
        if had {
            self.revert_engine()?;
        }
        self.engine_state = ConversionState::default();
        Ok(())
    }

    /// The engine fell back to direct ASCII input in the middle of a
    /// composition: commit everything as typed so no key is lost.
    fn flush_degraded(&mut self, step: &mut Step) {
        let mut text = self.pinned_text();
        if let Some(t) = self.token.take() {
            text.push_str(&t.raw);
        }
        self.pinned.clear();
        self.engine_state = ConversionState::default();
        self.context_sent = None;
        self.previous = Some(Language::English);
        self.push_committed(step, &text);
    }

    fn push_committed(&mut self, step: &mut Step, text: &str) {
        if text.is_empty() {
            return;
        }
        step.committed.push_str(text);
        if self.config.track_context && !self.is_private() {
            self.preceding.push_str(text);
            keep_last_chars(&mut self.preceding, self.config.context_limit);
        }
    }

    // ----- decisions ---------------------------------------------------------

    fn context(&self, previous: Option<Language>, stage: Stage) -> Context<'_> {
        Context {
            previous,
            hint: self.hint,
            stage,
            lexicon: self.lexicon,
            preferences: &self.store,
        }
    }

    fn decide(&self, token: &Token, stage: Stage) -> Decision {
        if let Some(language) = token.forced {
            return Decision::whole(&token.raw, language, Reason::Manual);
        }
        if let Some((language, reason)) = token.settled {
            return Decision::whole(&token.raw, language, reason);
        }
        classify::classify(&token.raw, &self.context(token.previous, stage))
    }

    /// Commits pinned text plus `tail`, learns from the token, and ends the
    /// composition.
    fn finish(&mut self, step: &mut Step, tail: &str, language: Language) {
        let mut text = self.pinned_text();
        text.push_str(tail);
        if let Some(token) = self.token.take() {
            self.learn(&token, language);
        }
        let last = if japanese_laughter(text.trim_end()) {
            Some(Language::Japanese)
        } else if tail.trim().is_empty() {
            self.pinned.last().map(|p| p.language)
        } else {
            Some(language)
        };
        if last.is_some() {
            self.previous = last;
        }
        self.pinned.clear();
        self.engine_state = ConversionState::default();
        self.push_committed(step, &text);
    }

    /// Remembers a manual language choice (never in private mode).
    fn learn(&mut self, token: &Token, language: Language) {
        if self.is_private() || token.managed || !token.manual || classify::is_kana(&token.raw) {
            return;
        }
        let key = classify::learning_key(&token.raw);
        if key.is_empty() {
            return;
        }
        // Compare with the default decision for an ordinary chat field
        // without any learned choices.
        let ctx = Context {
            previous: token.previous,
            hint: FieldHint::Chat,
            stage: Stage::Final,
            lexicon: self.lexicon,
            preferences: &NoPreferences,
        };
        let default = classify::classify(&token.raw, &ctx).language;
        let result = if default == TokenLanguage::from(language) {
            self.store.forget(key).map(|_| ())
        } else {
            self.store.record(key, language)
        };
        if let Err(e) = result {
            self.storage_error = Some(e);
        }
    }

    // ----- keys ------------------------------------------------------------

    /// Handles one key from the keyboard.
    pub fn key(&mut self, stroke: KeyStroke) -> EngineResult<ComposerState> {
        let step = if self.is_direct() {
            self.direct_key(stroke)
        } else if stroke.modifiers.ctrl || stroke.modifiers.alt {
            Step::default()
        } else {
            match stroke.key {
                Key::Char(c) if !c.is_control() => self.printable(c)?,
                Key::Char(_) => Step::default(),
                Key::Space => self.space()?,
                Key::Enter => self.enter(Trigger::Enter)?,
                Key::Tab => {
                    let mut step = self.enter(Trigger::Enter)?;
                    step.consumed = false; // the caller still sends Tab
                    step
                }
                Key::Backspace => self.backspace()?,
                Key::Escape => self.escape()?,
                Key::Left
                | Key::Right
                | Key::Up
                | Key::Down
                | Key::Home
                | Key::End
                | Key::Delete => self.navigation(stroke)?,
            }
        };
        Ok(self.view(step))
    }

    fn direct_key(&mut self, stroke: KeyStroke) -> Step {
        let mut step = Step::default();
        if stroke.modifiers.ctrl || stroke.modifiers.alt {
            return step;
        }
        let text = match stroke.key {
            Key::Char(c) if self.hint == FieldHint::AsciiOnly && !c.is_ascii() => return step,
            Key::Char(c) if !c.is_control() => c.to_string(),
            Key::Space => " ".to_owned(),
            _ => return step,
        };
        step.consumed = true;
        self.push_committed(&mut step, &text);
        step
    }

    fn printable(&mut self, c: char) -> EngineResult<Step> {
        let mut step = Step::used();
        if !self.has_composition() && !self.engine_ready() {
            // Conversion is down: type the key as it is. The engine's
            // fallback commits it and gets the chance to restart.
            let s = self.session()?;
            self.sync_context(s)?;
            let state = self.engine.send_key(s, plain(c))?;
            if self.engine_ready() && !state.preedit.segments.is_empty() {
                self.token = Some(Token::new(c.to_string(), self.previous));
                self.engine_state = state;
                self.after_typing(&mut step)?;
            } else {
                let text = state.committed.unwrap_or_else(|| c.to_string());
                self.previous = Some(Language::English);
                self.push_committed(&mut step, &text);
            }
            return Ok(step);
        }
        let s = self.session()?;
        self.sync_context(s)?;
        if !self.engine_ready() {
            self.flush_degraded(&mut step);
            self.push_committed(&mut step, &c.to_string());
            return Ok(step);
        }

        let Some((managed, converting)) = self.token.as_ref().map(|t| (t.managed, t.converting))
        else {
            // A new token (after pinned runs, or a new composition).
            let previous = if self.pinned.is_empty() {
                self.previous
            } else {
                None
            };
            self.token = Some(Token::new(c.to_string(), previous));
            let state = self.send_char(s, c)?;
            return self.after_engine(state, step);
        };

        if managed || converting {
            let state = if managed {
                self.engine.send_key(s, plain(c))?
            } else {
                self.send_char(s, c)?
            };
            if !self.engine_ready() {
                self.flush_degraded(&mut step);
                self.push_committed(&mut step, &c.to_string());
                return Ok(step);
            }
            if managed {
                return self.after_managed(state, step);
            }
            if let Some(converted) = state.committed.clone() {
                self.finish(&mut step, &converted, Language::Japanese);
                if !state.preedit.segments.is_empty() {
                    if state.preedit.focused_segment().is_some() {
                        let mut t = Token::new(String::new(), self.previous);
                        t.managed = true;
                        self.token = Some(t);
                        self.engine_state = state;
                    } else {
                        self.token = Some(Token::new(c.to_string(), self.previous));
                        self.engine_state = state;
                        self.after_typing(&mut step)?;
                    }
                }
            } else if state.preedit.segments.is_empty() {
                self.token = None;
                self.engine_state = ConversionState::default();
            } else {
                if let Some(t) = self.token.as_mut() {
                    t.converting = state.preedit.focused_segment().is_some();
                    if !t.converting {
                        t.managed = true;
                    }
                }
                self.engine_state = state;
            }
            return Ok(step);
        }
        if let Some(t) = self.token.as_mut() {
            t.raw.push(c);
        }
        let state = self.send_char(s, c)?;
        self.after_engine(state, step)
    }

    /// Common handling after a mirrored key.
    fn after_engine(&mut self, state: ConversionState, mut step: Step) -> EngineResult<Step> {
        if !self.engine_ready() {
            self.flush_degraded(&mut step);
            return Ok(step);
        }
        if let Some(text) = state.committed.clone() {
            // The engine committed on its own; follow it.
            let raw_left = !state.preedit.segments.is_empty();
            self.finish(&mut step, &text, Language::Japanese);
            if raw_left {
                let mut t = Token::new(String::new(), self.previous);
                t.managed = true;
                self.token = Some(t);
            }
            self.engine_state = state;
            return Ok(step);
        }
        self.engine_state = state;
        self.after_typing(&mut step)?;
        Ok(step)
    }

    fn after_managed(&mut self, state: ConversionState, mut step: Step) -> EngineResult<Step> {
        if !self.engine_ready() {
            self.flush_degraded(&mut step);
            return Ok(step);
        }
        if let Some(text) = state.committed.clone() {
            self.finish(&mut step, &text, Language::Japanese);
        }
        if state.preedit.segments.is_empty() {
            self.token = None;
            if self.pinned.is_empty() {
                self.engine_state = ConversionState::default();
                return Ok(step);
            }
        } else if self.token.is_none() {
            let mut t = Token::new(String::new(), self.previous);
            t.managed = true;
            self.token = Some(t);
        }
        if let Some(t) = self.token.as_mut() {
            t.converting = state.preedit.focused_segment().is_some();
        }
        self.engine_state = state;
        Ok(step)
    }

    /// Follows an engine response while converting an unmanaged token
    /// (`Space`, `Backspace`, navigation, segment or candidate actions).
    fn after_converting(
        &mut self,
        state: ConversionState,
        step: &mut Step,
        hand_off_on_exit: bool,
    ) {
        if !self.engine_ready() {
            self.flush_degraded(step);
            return;
        }
        if let Some(text) = state.committed.clone() {
            self.finish(step, &text, Language::Japanese);
        }
        if state.preedit.segments.is_empty() {
            self.token = None;
            self.engine_state = ConversionState::default();
            return;
        }
        if let Some(t) = self.token.as_mut() {
            t.converting = state.preedit.focused_segment().is_some();
            if hand_off_on_exit && !t.converting {
                t.managed = true;
            }
        } else {
            let mut t = Token::new(String::new(), self.previous);
            t.managed = true;
            self.token = Some(t);
        }
        self.engine_state = state;
    }

    /// Splits a known English prefix off the token while typing (`githubno` ->
    /// `github` + `の`), so the engine composes only the Japanese part.
    fn after_typing(&mut self, step: &mut Step) -> EngineResult<()> {
        let Some(token) = self.token.as_ref() else {
            return Ok(());
        };
        if token.forced.is_some() || token.settled.is_some() || token.managed {
            return Ok(());
        }
        let d = self.decide(token, Stage::Typing);
        if d.language != TokenLanguage::Mixed || d.runs.len() < 2 {
            return Ok(());
        }
        let (first, second) = (&d.runs[0], &d.runs[1]);
        if first.language != Language::English
            || second.language != Language::Japanese
            || !classify::is_known_english(
                &first.text,
                &self.context(token.previous, Stage::Typing),
            )
        {
            return Ok(());
        }
        let after_hyphen = second.text.starts_with('-');
        if after_hyphen && first.text.contains('-') {
            return Ok(()); // `up-and-ru` may become `up-and-running`.
        }
        let letters: String = second
            .text
            .chars()
            // In a Japanese run, `:` and `%` are part of a number (`10:30`,
            // `50%`) or come last.
            .filter(|&c| !syntax::is_sentence_punctuation(c) && !c.is_ascii_digit())
            .filter(|c| !matches!(c, ':' | '%'))
            .collect();
        // Split only when the Japanese part is clearly under way (two kana
        // or more) and the token cannot still grow into a known English
        // word (`vrcha` may become `vrchat`, `friend-o` `friend-only`). A
        // hyphen inside the Japanese (`githubsa-ba`) starts no new word.
        let morae = romaji::read(&letters, Completion::AllowPending).map_or(0, |r| r.morae);
        let lower = token.raw.to_ascii_lowercase();
        let word = match lower.rsplit_once('-') {
            Some((_, last)) if after_hyphen || !second.text.contains('-') => last,
            _ => &lower,
        };
        if morae < 2 || self.lexicon.is_proper_prefix(word) || self.store.is_english_prefix(word) {
            return Ok(());
        }
        self.pinned.push(Pinned {
            text: first.text.clone(),
            language: Language::English,
            raw: Some(first.text.clone()),
        });
        let rest: String = d.runs[1..].iter().map(|r| r.text.as_str()).collect();
        if let Some(t) = self.token.as_mut() {
            t.raw = rest.clone();
            t.previous = None;
        }
        self.replay(&rest)?;
        if !self.engine_ready() {
            self.flush_degraded(step);
        }
        Ok(())
    }

    fn space(&mut self) -> EngineResult<Step> {
        let mut step = Step::used();
        if !self.has_composition() {
            self.push_committed(&mut step, " ");
            return Ok(step);
        }
        let Some(token) = self.token.clone() else {
            // Only pinned runs: commit them with the space.
            let language = self.pinned.last().map_or(Language::English, |p| p.language);
            self.finish(&mut step, " ", language);
            return Ok(step);
        };
        let s = self.session()?;
        if token.managed {
            let state = self.engine.send_key(s, KeyStroke::plain(Key::Space))?;
            return self.after_managed(state, step);
        }
        let d = self.decide(&token, Stage::Final);
        match d.language {
            TokenLanguage::English => {
                self.revert_engine()?;
                let mut tail = token.raw.clone();
                tail.push(' ');
                self.finish(&mut step, &tail, Language::English);
            }
            TokenLanguage::Japanese => self.convert(s, &token, &mut step)?,
            TokenLanguage::Mixed => self.resolve_mixed(&d, Trigger::Space, &mut step)?,
        }
        Ok(step)
    }

    /// `Space` on a Japanese token: start conversion, or move to the next
    /// candidate while converting.
    fn convert(&mut self, s: SessionHandle, token: &Token, step: &mut Step) -> EngineResult<()> {
        self.sync_context(s)?;
        if !self.engine_ready() {
            self.flush_degraded(step);
            return Ok(());
        }
        let state = if token.converting {
            self.engine.send_key(s, KeyStroke::plain(Key::Space))?
        } else {
            self.engine.send_action(s, EngineAction::Convert)?
        };
        self.after_converting(state, step, false);
        Ok(())
    }

    fn enter(&mut self, trigger: Trigger) -> EngineResult<Step> {
        let mut step = Step::used();
        if !self.has_composition() {
            return Ok(Step::default());
        }
        let Some(token) = self.token.clone() else {
            let language = self.pinned.last().map_or(Language::English, |p| p.language);
            self.finish(&mut step, "", language);
            return Ok(step);
        };
        let s = self.session()?;
        if token.managed {
            let state = self.engine.send_key(s, KeyStroke::plain(Key::Enter))?;
            return self.after_managed(state, step);
        }
        let d = self.decide(&token, Stage::Final);
        match d.language {
            TokenLanguage::English => {
                self.revert_engine()?;
                self.finish(&mut step, &token.raw, Language::English);
            }
            TokenLanguage::Japanese => self.commit_japanese(s, &mut step)?,
            TokenLanguage::Mixed => self.resolve_mixed(&d, trigger, &mut step)?,
        }
        Ok(step)
    }

    /// Commits the engine's composition (or conversion) as it is shown.
    fn commit_japanese(&mut self, s: SessionHandle, step: &mut Step) -> EngineResult<()> {
        self.sync_context(s)?;
        if !self.engine_ready() {
            self.flush_degraded(step);
            return Ok(());
        }
        let state = self.engine.send_key(s, KeyStroke::plain(Key::Enter))?;
        if !self.engine_ready() {
            self.flush_degraded(step);
            return Ok(());
        }
        let text = state
            .committed
            .clone()
            .unwrap_or_else(|| self.engine_state.preedit.text());
        self.finish(step, &text, Language::Japanese);
        Ok(())
    }

    /// Resolves a mixed token at `Space` or `Enter`: English runs are kept
    /// as typed; Japanese runs before the last one are converted with the
    /// engine's first candidate; the last run is left to the user (`Space`)
    /// or committed as shown (`Enter`).
    fn resolve_mixed(
        &mut self,
        d: &Decision,
        trigger: Trigger,
        step: &mut Step,
    ) -> EngineResult<()> {
        // Runs are pinned one by one; if the engine fails part way, the
        // pinned runs are taken back so the token's keys are committed or
        // kept exactly once.
        let base = self.pinned.len();
        let raw = self.token.as_ref().map(|t| t.raw.clone());
        let result = self.resolve_mixed_runs(d, trigger, step, base);
        if result.is_err()
            && let (Some(t), Some(raw)) = (self.token.as_mut(), raw)
        {
            t.raw = raw;
            t.settled = None;
            self.pinned.truncate(base);
        }
        result
    }

    fn resolve_mixed_runs(
        &mut self,
        d: &Decision,
        trigger: Trigger,
        step: &mut Step,
        base: usize,
    ) -> EngineResult<()> {
        let Some((last, before)) = d.runs.split_last() else {
            return Ok(());
        };
        for run in before {
            match run.language {
                Language::English => self.pinned.push(Pinned {
                    text: run.text.clone(),
                    language: Language::English,
                    raw: Some(run.text.clone()),
                }),
                Language::Japanese => {
                    self.replay(&run.text)?;
                    let s = self.session()?;
                    let converted = if self.engine_ready() {
                        self.engine.send_action(s, EngineAction::Convert)?
                    } else {
                        ConversionState::default()
                    };
                    let submitted = if self.engine_ready() {
                        self.engine.send_action(s, EngineAction::Submit)?
                    } else {
                        ConversionState::default()
                    };
                    if !self.engine_ready() {
                        // Commit everything as typed: drop the runs pinned
                        // from this token, keep its full keys.
                        self.pinned.truncate(base);
                        self.flush_degraded(step);
                        return Ok(());
                    }
                    let text = submitted
                        .committed
                        .or(converted.committed)
                        .unwrap_or_else(|| classify::display_text(run, Stage::Final));
                    self.pinned.push(Pinned {
                        text,
                        language: Language::Japanese,
                        raw: None,
                    });
                }
            }
        }
        if let Some(t) = self.token.as_mut() {
            t.raw = last.text.clone();
            t.previous = None;
            t.settled = Some((last.language, d.reason));
        }
        match (last.language, trigger) {
            (Language::English, Trigger::Space) => {
                self.revert_engine()?;
                let mut tail = last.text.clone();
                tail.push(' ');
                self.finish(step, &tail, Language::English);
            }
            (Language::English, Trigger::Enter) => {
                self.revert_engine()?;
                self.finish(step, &last.text, Language::English);
            }
            (Language::Japanese, Trigger::Space) => {
                self.replay(&last.text)?;
                if !self.engine_ready() {
                    self.flush_degraded(step);
                    return Ok(());
                }
                let s = self.session()?;
                let token = self.token.clone().expect("token is active");
                self.convert(s, &token, step)?;
            }
            (Language::Japanese, Trigger::Enter) => {
                self.replay(&last.text)?;
                if !self.engine_ready() {
                    self.flush_degraded(step);
                    return Ok(());
                }
                let s = self.session()?;
                self.commit_japanese(s, step)?;
            }
        }
        Ok(())
    }

    fn backspace(&mut self) -> EngineResult<Step> {
        let mut step = Step::used();
        if !self.has_composition() {
            return Ok(Step::default());
        }
        let Some(token) = self.token.clone() else {
            self.reopen_pinned(true)?;
            if !self.engine_ready() && self.has_composition() {
                self.flush_degraded(&mut step);
            }
            return Ok(step);
        };
        let s = self.session()?;
        if token.managed || token.converting {
            let state = self.engine.send_key(s, KeyStroke::plain(Key::Backspace))?;
            if token.managed {
                return self.after_managed(state, step);
            }
            self.after_converting(state, &mut step, false);
            return Ok(step);
        }
        let japanese_view = self.decide(&token, Stage::Typing).language == TokenLanguage::Japanese;
        let remove = if japanese_view {
            let raw = token.raw.trim_start_matches(syntax::is_edge_punctuation);
            let after_number = raw
                .rsplit_once(|c: char| c.is_ascii_digit() || c == '%')
                .map_or(raw, |(_, letters)| letters);
            romaji::last_unit_len(&after_number.to_ascii_lowercase())
        } else {
            1
        };
        let keep = token.raw.chars().count().saturating_sub(remove.max(1));
        let raw: String = token.raw.chars().take(keep).collect();
        if raw.is_empty() {
            self.token = None;
            self.revert_engine()?;
            if !self.engine_ready() && self.has_composition() {
                self.flush_degraded(&mut step);
            }
        } else {
            if let Some(t) = self.token.as_mut() {
                t.raw = raw.clone();
                t.settled = None;
            }
            self.replay(&raw)?;
            if !self.engine_ready() {
                self.flush_degraded(&mut step);
            }
        }
        Ok(step)
    }

    /// Reopens the last pinned run: an English run becomes the active token
    /// again (minus one character when `delete_one`); other text loses its
    /// last character.
    fn reopen_pinned(&mut self, delete_one: bool) -> EngineResult<()> {
        let Some(last) = self.pinned.pop() else {
            return Ok(());
        };
        match last.raw {
            Some(mut raw) if last.language == Language::English => {
                if delete_one {
                    raw.pop();
                }
                if !raw.is_empty() {
                    self.token = Some(Token::new(raw.clone(), None));
                    self.replay(&raw)?;
                }
            }
            _ => {
                let mut text = last.text;
                if delete_one {
                    text.pop();
                }
                if !text.is_empty() {
                    self.pinned.push(Pinned {
                        text,
                        language: last.language,
                        raw: None,
                    });
                }
            }
        }
        Ok(())
    }

    fn escape(&mut self) -> EngineResult<Step> {
        let mut step = Step::used();
        if !self.has_composition() {
            return Ok(Step::default());
        }
        match self.token.clone() {
            Some(token) if token.converting || token.managed => {
                let s = self.session()?;
                let state = self.engine.send_key(s, KeyStroke::plain(Key::Escape))?;
                if !self.engine_ready() {
                    self.flush_degraded(&mut step);
                    return Ok(step);
                }
                if state.preedit.segments.is_empty() {
                    self.discard()?;
                    return Ok(step);
                }
                if let Some(t) = self.token.as_mut() {
                    t.converting = state.preedit.focused_segment().is_some();
                }
                self.engine_state = state;
            }
            _ => self.discard()?,
        }
        Ok(step)
    }

    fn navigation(&mut self, stroke: KeyStroke) -> EngineResult<Step> {
        let mut step = Step::used();
        if !self.has_composition() {
            return Ok(Step::default());
        }
        let Some(token) = self.token.clone() else {
            return Ok(step); // nothing to move inside pinned text
        };
        let s = self.session()?;
        if !token.converting && !token.managed {
            // Cursor editing inside the composition: hand the token to the
            // engine. Show it as typed first when it was English.
            if self.decide(&token, Stage::Typing).language != TokenLanguage::Japanese {
                self.engine
                    .send_action(s, EngineAction::TransliterateHalfAscii)?;
                if !self.engine_ready() {
                    self.flush_degraded(&mut step);
                    return Ok(step);
                }
            }
            if let Some(t) = self.token.as_mut() {
                t.managed = true;
            }
        }
        let state = self.engine.send_key(s, stroke)?;
        if self.token.as_ref().is_some_and(|t| t.managed) {
            return self.after_managed(state, step);
        }
        self.after_converting(state, &mut step, true);
        Ok(step)
    }

    // ----- commands --------------------------------------------------------

    /// The `英 / あ` key: flips the active token between Japanese and
    /// English. With nothing being typed, it reopens the last English run.
    pub fn toggle_language(&mut self) -> EngineResult<ComposerState> {
        if self.is_direct() || !self.has_composition() {
            return Ok(self.view(Step::default()));
        }
        let mut step = Step::used();
        if self.token.is_none() {
            if self
                .pinned
                .last()
                .is_some_and(|p| p.language == Language::English && p.raw.is_some())
            {
                self.reopen_pinned(false)?;
                if !self.engine_ready() {
                    self.flush_degraded(&mut step);
                    return Ok(self.view(step));
                }
            } else {
                return Ok(self.view(step));
            }
        }
        let Some(token) = self.token.clone() else {
            return Ok(self.view(step));
        };
        if token.managed {
            let s = self.session()?;
            let state = self
                .engine
                .send_action(s, EngineAction::TransliterateHalfAscii)?;
            let step = self.after_managed(state, step)?;
            return Ok(self.view(step));
        }
        let target = match self.decide(&token, Stage::Typing).language {
            TokenLanguage::Japanese => Language::English,
            TokenLanguage::English => Language::Japanese,
            // A mixed token flips to "everything as typed" first.
            TokenLanguage::Mixed => Language::English,
        };
        if let Some(t) = self.token.as_mut() {
            t.forced = Some(target);
            t.manual = true;
            t.settled = None;
        }
        if token.converting {
            self.replay(&token.raw)?;
            if !self.engine_ready() {
                self.flush_degraded(&mut step);
            }
        }
        Ok(self.view(step))
    }

    /// Commits a candidate from the strip.
    pub fn select(&mut self, id: ViewCandidateId) -> EngineResult<ComposerState> {
        if self.is_direct() || !self.has_composition() {
            return Ok(self.view(Step::default()));
        }
        let mut step = Step::used();
        let Some(token) = self.token.clone() else {
            let language = self.pinned.last().map_or(Language::English, |p| p.language);
            self.finish(&mut step, "", language);
            return Ok(self.view(step));
        };
        let s = self.session()?;
        match id {
            ViewCandidateId::RawAscii => {
                self.revert_engine()?;
                self.mark_manual();
                self.finish(&mut step, &token.raw, Language::English);
            }
            ViewCandidateId::Composition => {
                let shown = self.engine_state.preedit.text();
                let state = self.engine.send_action(s, EngineAction::Submit)?;
                if !self.engine_ready() {
                    self.flush_degraded(&mut step);
                } else {
                    let text = state.committed.unwrap_or(shown);
                    self.mark_manual();
                    self.finish(&mut step, &text, Language::Japanese);
                }
            }
            ViewCandidateId::Engine(cid) => {
                let state = self.engine.commit_candidate(s, cid)?;
                if !self.engine_ready() {
                    self.flush_degraded(&mut step);
                } else {
                    let text = state.committed.unwrap_or_default();
                    let language = token.candidate_language(&text);
                    self.mark_manual();
                    self.finish(&mut step, &text, language);
                }
            }
            ViewCandidateId::Mixed => {
                // Commit the text of the entry on screen.
                let d = self.decide(&token, Stage::Typing);
                if d.language == TokenLanguage::Mixed {
                    let text = mixed_texts(&d, Stage::Final).concat();
                    // The next word follows the finished token, as after
                    // `Enter`.
                    let finished = self.decide(&token, Stage::Final);
                    let language = finished
                        .runs
                        .last()
                        .map_or(Language::Japanese, |r| r.language);
                    self.revert_engine()?;
                    self.finish(&mut step, &text, language);
                } else {
                    step = self.enter(Trigger::Enter)?;
                }
            }
        }
        Ok(self.view(step))
    }

    /// Call it only once the engine accepted the choice: after an error the
    /// token is still being typed and nothing was chosen.
    fn mark_manual(&mut self) {
        if let Some(t) = self.token.as_mut() {
            t.manual = true;
        }
    }

    /// Moves the focus in the engine's candidate list (while converting).
    pub fn highlight(&mut self, candidate: CandidateId) -> EngineResult<ComposerState> {
        self.converting_action(EngineAction::HighlightCandidate(candidate))
    }

    /// Moves the focused conversion segment (while converting).
    pub fn move_segment(&mut self, direction: SegmentDirection) -> EngineResult<ComposerState> {
        self.converting_action(EngineAction::MoveSegment(direction))
    }

    /// Shrinks (negative) or extends (positive) the focused segment.
    pub fn resize_segment(&mut self, delta: i32) -> EngineResult<ComposerState> {
        if delta == 0 {
            return Ok(self.view(Step::default()));
        }
        self.converting_action(EngineAction::ResizeSegment(delta))
    }

    fn converting_action(&mut self, action: EngineAction) -> EngineResult<ComposerState> {
        if self.is_direct() {
            return Ok(self.view(Step::default()));
        }
        let Some(managed) = self
            .token
            .as_ref()
            .filter(|t| t.converting || t.managed)
            .map(|t| t.managed)
        else {
            return Ok(self.view(Step::default()));
        };
        let s = self.session()?;
        let state = self.engine.send_action(s, action)?;
        let mut step = Step::used();
        if managed {
            step = self.after_managed(state, step)?;
        } else {
            self.after_converting(state, &mut step, true);
        }
        Ok(self.view(step))
    }

    /// Time until a pending asynchronous engine update should be polled.
    pub fn next_async_delay(&self) -> Option<Duration> {
        if self.is_direct() || self.token.is_none() {
            return None;
        }
        self.engine.next_async_delay(self.session?)
    }

    /// Runs a pending asynchronous engine update (for example Zenz) and
    /// returns the new view when something changed.
    pub fn poll_async(&mut self) -> EngineResult<Option<ComposerState>> {
        if self.next_async_delay().is_none() {
            return Ok(None);
        }
        let Some(s) = self.session else {
            return Ok(None);
        };
        let state = self.engine.poll_async(s)?;
        let mut step = Step::used();
        if !self.engine_ready() {
            self.flush_degraded(&mut step);
        } else if let Some(state) = state {
            self.engine_state = state;
        } else {
            return Ok(None);
        }
        Ok(Some(self.view(step)))
    }

    // ----- view ------------------------------------------------------------

    fn view(&self, step: Step) -> ComposerState {
        let mut state = ComposerState {
            committed: Some(step.committed).filter(|c| !c.is_empty()),
            consumed: step.consumed,
            private: self.is_private(),
            ..ComposerState::default()
        };
        let underline = |text: String| PreeditSegment {
            text,
            reading: None,
            style: SegmentStyle::Underline,
        };
        let mut segments: Vec<PreeditSegment> = self
            .pinned
            .iter()
            .map(|p| underline(p.text.clone()))
            .collect();
        let pinned_chars: usize = segments.iter().map(|s| s.text.chars().count()).sum();
        let mut engine_cursor = None;
        if let Some(token) = &self.token {
            let engine = &self.engine_state;
            let raw_candidate = ViewCandidate {
                id: ViewCandidateId::RawAscii,
                text: token.raw.clone(),
                annotation: None,
                language: Language::English,
            };
            let composition = || {
                let text = engine.preedit.text();
                (!text.is_empty()).then_some(ViewCandidate {
                    id: ViewCandidateId::Composition,
                    text,
                    annotation: None,
                    language: Language::Japanese,
                })
            };
            let engine_candidates = || -> Vec<ViewCandidate> {
                engine
                    .candidates
                    .as_ref()
                    .map(|list| {
                        list.candidates
                            .iter()
                            .map(|c| ViewCandidate {
                                id: ViewCandidateId::Engine(c.id),
                                text: c.text.clone(),
                                annotation: c.annotation.clone(),
                                language: token.candidate_language(&c.text),
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            };
            state.async_pending = engine.async_pending;
            state.zenz_applied = engine.zenz_applied;
            if token.managed {
                segments.extend(engine.preedit.segments.iter().cloned());
                engine_cursor = Some(engine.preedit.cursor);
                state.candidates = engine_candidates();
                state.focused = engine.candidates.as_ref().and_then(|l| l.focused);
                state.language = Some(TokenLanguage::Japanese);
            } else {
                let d = self.decide(token, Stage::Typing);
                state.language = Some(d.language);
                state.reason = Some(d.reason);
                match d.language {
                    TokenLanguage::English => {
                        segments.push(underline(token.raw.clone()));
                        state.candidates.push(raw_candidate);
                        let others = engine_candidates();
                        if others.is_empty() {
                            state.candidates.extend(composition());
                        } else {
                            state
                                .candidates
                                .extend(others.into_iter().filter(|c| c.text != token.raw));
                        }
                        state.focused = Some(0);
                    }
                    TokenLanguage::Japanese => {
                        segments.extend(engine.preedit.segments.iter().cloned());
                        engine_cursor = Some(engine.preedit.cursor);
                        let mut list = engine_candidates();
                        if list.is_empty() {
                            list.extend(composition());
                            if d.reason != Reason::Kana && !list.iter().any(|c| c.text == token.raw)
                            {
                                list.push(raw_candidate);
                            }
                            state.focused = Some(0);
                        } else {
                            let mut focused = engine.candidates.as_ref().and_then(|l| l.focused);
                            if d.reason != Reason::Kana && !list.iter().any(|c| c.text == token.raw)
                            {
                                let at = list.len().min(1);
                                list.insert(at, raw_candidate);
                                focused = focused.map(|f| if f >= at { f + 1 } else { f });
                            }
                            state.focused = focused;
                        }
                        state.candidates = list;
                    }
                    TokenLanguage::Mixed => {
                        segments.extend(mixed_texts(&d, Stage::Typing).into_iter().map(underline));
                        state.candidates.push(ViewCandidate {
                            id: ViewCandidateId::Mixed,
                            text: mixed_texts(&d, Stage::Final).concat(),
                            annotation: None,
                            language: Language::Japanese,
                        });
                        state.candidates.push(raw_candidate);
                        state.candidates.extend(composition());
                        state.focused = Some(0);
                    }
                }
            }
        }
        let total_chars: usize = segments.iter().map(|s| s.text.chars().count()).sum();
        let cursor = match engine_cursor {
            Some(c) => pinned_chars + c.min(total_chars - pinned_chars),
            None => total_chars,
        };
        state.preedit = Preedit { segments, cursor };
        state
    }
}
