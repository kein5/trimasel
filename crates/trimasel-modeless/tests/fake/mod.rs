//! A small Mozc-like engine for composer tests. It reads romaji with the
//! crate's own reader, converts with a tiny dictionary, and records every
//! call so tests can prove what reached the engine.

#![allow(dead_code)]

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use trimasel_conversion::{
    AsyncDelay, Candidate, CandidateId, CandidateList, ConversionEngine, ConversionState,
    EngineAction, EngineCapabilities, EngineError, EngineFlavor, EngineHealth, EngineResult, Key,
    KeyStroke, Preedit, PreeditSegment, SegmentStyle, SessionHandle,
};
use trimasel_modeless::romaji::{self, Completion};

/// Everything the engine received.
#[derive(Debug, Default)]
pub struct Log {
    pub keys: Vec<KeyStroke>,
    pub actions: Vec<EngineAction>,
    pub contexts: Vec<(String, String)>,
    pub sessions_created: u32,
    pub clears: u32,
}

impl Log {
    /// Number of calls that carried typed text or context.
    pub fn text_calls(&self) -> usize {
        self.keys.len() + self.actions.len() + self.contexts.len()
    }
}

#[derive(Debug, Default)]
struct Session {
    keys: String,
    converting: bool,
    index: usize,
    half_ascii: bool,
}

/// The fake engine. `up` simulates a crash when set to `false`.
#[derive(Clone)]
pub struct FakeEngine {
    pub log: Arc<Mutex<Log>>,
    pub up: Arc<AtomicBool>,
    pub async_delay: Option<AsyncDelay>,
    pub async_result: Option<ConversionState>,
    pub allow_start: Arc<AtomicBool>,
    pub refuse_delete: Arc<AtomicBool>,
    pub refuse_revert: Arc<AtomicBool>,
    sessions: Arc<Mutex<HashMap<u64, Session>>>,
    next: Arc<Mutex<u64>>,
}

impl Default for FakeEngine {
    fn default() -> Self {
        Self {
            async_delay: None,
            async_result: None,
            log: Arc::default(),
            up: Arc::new(AtomicBool::new(true)),
            allow_start: Arc::new(AtomicBool::new(true)),
            refuse_delete: Arc::default(),
            refuse_revert: Arc::default(),
            sessions: Arc::default(),
            next: Arc::default(),
        }
    }
}

fn dictionary(kana: &str) -> Vec<String> {
    let words: &[(&str, &[&str])] = &[
        ("きょうは", &["今日は", "京は"]),
        ("にはいる", &["に入る", "には居る"]),
        ("で", &["で", "出"]),
        ("の", &["の", "野"]),
        ("を", &["を"]),
        ("をみる", &["を見る", "を診る"]),
        ("わかった", &["分かった", "わかった"]),
        ("まけ", &["負け", "まけ"]),
        ("あめ", &["雨", "飴"]),
        ("して", &["して"]),
        ("。", &["。", "．"]),
    ];
    words
        .iter()
        .find(|(k, _)| *k == kana)
        .map(|(_, v)| v.iter().map(|s| (*s).to_owned()).collect())
        .unwrap_or_else(|| vec![kana.to_owned()])
}

/// Kana shown for the composed keys (punctuation as Japanese punctuation;
/// letters that do not read as romaji stay as typed).
pub fn kana(keys: &str) -> String {
    let mut out = String::new();
    let mut letters = String::new();
    let flush = |letters: &mut String, out: &mut String| {
        if letters.is_empty() {
            return;
        }
        match romaji::read(letters, Completion::AllowPending) {
            Some(r) => out.push_str(&r.kana),
            None => out.push_str(letters),
        }
        letters.clear();
    };
    for c in keys.chars() {
        let p = match c {
            '.' => Some('。'),
            ',' => Some('、'),
            '!' => Some('！'),
            '?' => Some('？'),
            '~' => Some('～'),
            _ => None,
        };
        match p {
            Some(p) => {
                flush(&mut letters, &mut out);
                out.push(p);
            }
            None => letters.push(c),
        }
    }
    flush(&mut letters, &mut out);
    out
}

impl FakeEngine {
    pub fn open_sessions(&self) -> usize {
        self.sessions.lock().unwrap().len()
    }

    fn check(&self) -> EngineResult<()> {
        if self.up.load(Ordering::SeqCst) {
            Ok(())
        } else {
            Err(EngineError::Unavailable("fake server down".into()))
        }
    }

    fn state(&self, s: &Session) -> ConversionState {
        if s.keys.is_empty() {
            return ConversionState {
                consumed: true,
                ..ConversionState::default()
            };
        }
        let reading = kana(&s.keys);
        if s.converting {
            let words = dictionary(&reading);
            let text = words[s.index % words.len()].clone();
            ConversionState {
                preedit: Preedit {
                    cursor: text.chars().count(),
                    segments: vec![PreeditSegment {
                        text,
                        reading: Some(reading),
                        style: SegmentStyle::Highlight,
                    }],
                },
                candidates: Some(CandidateList {
                    candidates: words
                        .iter()
                        .enumerate()
                        .map(|(i, w)| Candidate {
                            id: CandidateId(i32::try_from(i).unwrap()),
                            text: w.clone(),
                            annotation: None,
                        })
                        .collect(),
                    focused: Some(s.index % words.len()),
                    total: words.len(),
                }),
                consumed: true,
                ..ConversionState::default()
            }
        } else {
            let text = if s.half_ascii {
                s.keys.clone()
            } else {
                reading
            };
            ConversionState {
                preedit: Preedit {
                    cursor: text.chars().count(),
                    segments: vec![PreeditSegment {
                        text,
                        reading: None,
                        style: SegmentStyle::Underline,
                    }],
                },
                consumed: true,
                ..ConversionState::default()
            }
        }
    }

    fn commit(&self, s: &mut Session) -> Option<String> {
        if s.keys.is_empty() {
            return None;
        }
        let shown = self.state(s).preedit.text();
        *s = Session::default();
        Some(shown)
    }

    fn with_session<T>(
        &self,
        h: SessionHandle,
        f: impl FnOnce(&Self, &mut Session) -> T,
    ) -> EngineResult<T> {
        self.check()?;
        let mut sessions = self.sessions.lock().unwrap();
        let s = sessions
            .get_mut(&h.0)
            .ok_or(EngineError::UnknownSession(h))?;
        Ok(f(self, s))
    }
}

impl ConversionEngine for FakeEngine {
    fn flavor(&self) -> EngineFlavor {
        EngineFlavor::Mozkey
    }
    fn start(&mut self) -> EngineResult<()> {
        if self.allow_start.load(Ordering::SeqCst) {
            self.up.store(true, Ordering::SeqCst);
            Ok(())
        } else {
            Err(EngineError::Unavailable("cannot start".into()))
        }
    }
    fn stop(&mut self) {
        self.up.store(false, Ordering::SeqCst);
        self.sessions.lock().unwrap().clear();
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
        self.check()?;
        self.log.lock().unwrap().sessions_created += 1;
        let mut next = self.next.lock().unwrap();
        *next += 1;
        self.sessions
            .lock()
            .unwrap()
            .insert(*next, Session::default());
        Ok(SessionHandle(*next))
    }
    fn delete_session(&mut self, h: SessionHandle) -> EngineResult<()> {
        self.check()?;
        if self.refuse_delete.load(Ordering::SeqCst) {
            return Err(EngineError::Rejected("cannot delete".into()));
        }
        self.sessions.lock().unwrap().remove(&h.0);
        Ok(())
    }
    fn set_context(&mut self, h: SessionHandle, p: &str, f: &str) -> EngineResult<()> {
        self.log
            .lock()
            .unwrap()
            .contexts
            .push((p.to_owned(), f.to_owned()));
        self.with_session(h, |_, _| ())
    }
    fn send_key(&mut self, h: SessionHandle, key: KeyStroke) -> EngineResult<ConversionState> {
        self.log.lock().unwrap().keys.push(key);
        self.with_session(h, |e, s| match key.key {
            Key::Char(c) => {
                let committed = if s.converting { e.commit(s) } else { None };
                s.half_ascii = false;
                s.keys.push(c);
                let mut st = e.state(s);
                st.committed = committed;
                st
            }
            Key::Space if !s.keys.is_empty() => {
                if s.converting {
                    s.index += 1;
                } else {
                    s.converting = true;
                    s.index = 0;
                }
                e.state(s)
            }
            Key::Enter if !s.keys.is_empty() => {
                let committed = e.commit(s);
                ConversionState {
                    committed,
                    consumed: true,
                    ..ConversionState::default()
                }
            }
            Key::Backspace if !s.keys.is_empty() => {
                if s.converting {
                    s.converting = false;
                } else {
                    s.keys.pop();
                }
                e.state(s)
            }
            Key::Escape if !s.keys.is_empty() => {
                if s.converting {
                    s.converting = false;
                } else {
                    *s = Session::default();
                }
                e.state(s)
            }
            _ if !s.keys.is_empty() => e.state(s),
            _ => ConversionState::default(),
        })
    }
    fn send_action(&mut self, h: SessionHandle, a: EngineAction) -> EngineResult<ConversionState> {
        self.log.lock().unwrap().actions.push(a.clone());
        match a {
            EngineAction::Convert => self.send_key_unlogged(h, Key::Space),
            EngineAction::Submit => self.with_session(h, |e, s| ConversionState {
                committed: e.commit(s),
                consumed: true,
                ..ConversionState::default()
            }),
            EngineAction::Revert if self.refuse_revert.load(Ordering::SeqCst) => {
                Err(EngineError::Rejected("cannot revert".into()))
            }
            EngineAction::Revert | EngineAction::ResetContext => self.with_session(h, |_, s| {
                *s = Session::default();
                ConversionState::default()
            }),
            EngineAction::SelectCandidate(id) | EngineAction::HighlightCandidate(id) => self
                .with_session(h, |e, s| {
                    s.index = usize::try_from(id.0).unwrap();
                    e.state(s)
                }),
            EngineAction::TransliterateHalfAscii => self.with_session(h, |e, s| {
                s.converting = false;
                s.half_ascii = true;
                e.state(s)
            }),
            _ => self.with_session(h, |e, s| e.state(s)),
        }
    }
    fn next_async_delay(&self, _: SessionHandle) -> Option<AsyncDelay> {
        self.async_delay
    }
    fn poll_async(&mut self, _: SessionHandle) -> EngineResult<Option<ConversionState>> {
        self.check()?;
        Ok(self.async_result.take())
    }
    fn clear_user_history(&mut self) -> EngineResult<()> {
        self.check()?;
        self.log.lock().unwrap().clears += 1;
        Ok(())
    }
}

impl FakeEngine {
    fn send_key_unlogged(&mut self, h: SessionHandle, key: Key) -> EngineResult<ConversionState> {
        let before = self.log.lock().unwrap().keys.len();
        let out = self.send_key(h, KeyStroke::plain(key));
        self.log.lock().unwrap().keys.truncate(before);
        out
    }
}

/// A fresh folder for store files under Cargo's test temp directory.
pub fn temp_dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("modeless-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
