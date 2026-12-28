//! Local override store: the language the user chose for a token with the
//! `英 / あ` key or by picking the other-language candidate.
//!
//! The store lives in one file on your PC (default
//! `%LOCALAPPDATA%\trimasel\profile\overrides.json`) and is never sent
//! anywhere. It is written only when you change a token's language
//! yourself, never in private mode, and `clear` deletes it completely.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::classify::{Language, Preferences};
use crate::json::{self, Value};

/// Identifier written into the file.
pub const FILE_FORMAT: &str = "trimasel-overrides";
/// Version of the file layout.
pub const FILE_VERSION: u64 = 1;
/// Entries kept; the least recently changed ones are dropped first.
pub const DEFAULT_CAPACITY: usize = 2000;
/// Longest token (in characters) that is remembered.
pub const MAX_TOKEN_CHARS: usize = 64;

/// One remembered choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub prefer: Language,
    /// How many times the user made this choice.
    pub count: u32,
    /// Order of the last change (larger is newer).
    pub seq: u64,
}

/// The user's per-token language choices.
///
/// A clone is another handle to the same store, so the keyboard and the
/// local protocol server (which type on different threads) learn into one
/// file and see each other's changes at once.
#[derive(Clone)]
pub struct OverrideStore {
    path: Option<PathBuf>,
    state: Arc<Mutex<State>>,
}

impl std::fmt::Debug for OverrideStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.lock().fmt(f)
    }
}

impl OverrideStore {
    fn from_state(state: State) -> Self {
        Self {
            path: state.path.clone(),
            state: Arc::new(Mutex::new(state)),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // A panic elsewhere must not stop typing or learning.
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// A store that is never written to disk (tests and private sessions).
    pub fn in_memory() -> Self {
        Self::from_state(State::in_memory())
    }

    /// Opens the store at `path`. A missing file means an empty store; the
    /// file is created on the first change. A damaged file is reported as
    /// `InvalidData` and left untouched.
    pub fn open(path: impl Into<PathBuf>) -> io::Result<Self> {
        State::open(path.into()).map(Self::from_state)
    }

    /// A store for a run in which the file at `path` could not be read.
    /// Choices stay in memory and the file is left as it is, until `clear`
    /// deletes it: clearing must not leave earlier choices on your PC.
    pub fn in_memory_instead_of(path: impl Into<PathBuf>) -> Self {
        Self::from_state(State {
            unread: Some(path.into()),
            ..State::in_memory()
        })
    }

    /// File backing this store, if any.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Sets how many entries are kept.
    pub fn set_capacity(&mut self, capacity: usize) {
        self.lock().set_capacity(capacity);
    }

    pub fn len(&self) -> usize {
        self.lock().len()
    }

    pub fn is_empty(&self) -> bool {
        self.lock().is_empty()
    }

    pub fn get(&self, token: &str) -> Option<Entry> {
        self.lock().get(token)
    }

    /// Number of times the file has been written since the store was
    /// opened (for diagnostics and tests).
    pub fn writes(&self) -> u64 {
        self.lock().writes()
    }

    /// Remembers that the user wants `token` in `prefer`, then saves.
    pub fn record(&mut self, token: &str, prefer: Language) -> io::Result<()> {
        self.lock().record(token, prefer)
    }

    /// Forgets `token`, retrying any removal that has not yet reached disk.
    pub fn forget(&mut self, token: &str) -> io::Result<bool> {
        self.lock().forget(token)
    }

    /// Deletes every entry and the file itself. A file that could not be
    /// read ([`OverrideStore::in_memory_instead_of`]) is deleted too.
    pub fn clear(&mut self) -> io::Result<()> {
        self.lock().clear()
    }

    /// The file contents for the current entries (sorted for stable
    /// output).
    pub fn to_json(&self) -> String {
        self.lock().to_json()
    }
}

impl Preferences for OverrideStore {
    fn preference(&self, token: &str) -> Option<Language> {
        self.lock().preference(token)
    }

    fn is_english_word(&self, word: &str) -> bool {
        self.lock().is_english_word(word)
    }

    fn is_english_prefix(&self, prefix: &str) -> bool {
        self.lock().is_english_prefix(prefix)
    }
}

/// The entries and the file behind every handle.
struct State {
    path: Option<PathBuf>,
    /// A file that could not be read. It is never written; `clear` deletes
    /// it.
    unread: Option<PathBuf>,
    entries: HashMap<String, Entry>,
    /// Lowercase letter-only tokens the user taught as English.
    english_words: HashSet<String>,
    next_seq: u64,
    capacity: usize,
    writes: u64,
    pending_removal: bool,
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Stored tokens are typed text; keep them out of debug output.
        f.debug_struct("OverrideStore")
            .field("path", &self.path)
            .field("entries", &self.entries.len())
            .field("writes", &self.writes)
            .finish_non_exhaustive()
    }
}

impl State {
    fn in_memory() -> Self {
        Self {
            path: None,
            unread: None,
            entries: HashMap::new(),
            english_words: HashSet::new(),
            next_seq: 1,
            capacity: DEFAULT_CAPACITY,
            writes: 0,
            pending_removal: false,
        }
    }

    fn open(path: PathBuf) -> io::Result<Self> {
        let mut store = Self {
            path: Some(path.clone()),
            ..Self::in_memory()
        };
        let text = match fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(store),
            Err(e) => return Err(e),
        };
        let invalid = |m: String| io::Error::new(io::ErrorKind::InvalidData, m);
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        let doc = json::parse(text).map_err(|e| invalid(format!("{}: {e}", path.display())))?;
        if doc.get("format").and_then(Value::as_str) != Some(FILE_FORMAT) {
            return Err(invalid(format!(
                "{} is not an override file",
                path.display()
            )));
        }
        let version = doc.get("version").and_then(Value::as_u64);
        if version != Some(FILE_VERSION) {
            return Err(invalid(format!(
                "{}: unsupported version {version:?}",
                path.display()
            )));
        }
        let entries = doc
            .get("entries")
            .and_then(Value::as_array)
            .ok_or_else(|| invalid(format!("{}: missing entries", path.display())))?;
        for e in entries {
            let token = e.get("token").and_then(Value::as_str);
            let prefer = match e.get("prefer").and_then(Value::as_str) {
                Some("japanese") => Some(Language::Japanese),
                Some("english") => Some(Language::English),
                _ => None,
            };
            let (Some(token), Some(prefer)) = (token, prefer) else {
                return Err(invalid(format!("{}: damaged entry", path.display())));
            };
            if !valid_token(token) {
                continue;
            }
            let number = |field: &str, default| match e.get(field) {
                None => Ok(default),
                Some(value) => value
                    .as_u64()
                    .ok_or_else(|| invalid(format!("{}: invalid {field}", path.display()))),
            };
            let count = u32::try_from(number("count", 1)?).unwrap_or(u32::MAX);
            let seq = number("seq", 0)?;
            if store.entries.get(token).is_some_and(|old| old.seq > seq) {
                continue;
            }
            store.next_seq = store.next_seq.max(seq.saturating_add(1));
            store
                .entries
                .insert(token.to_owned(), Entry { prefer, count, seq });
        }
        store.evict();
        store.reindex();
        Ok(store)
    }

    fn set_capacity(&mut self, capacity: usize) {
        self.capacity = capacity.max(1);
        if self.entries.len() > self.capacity {
            self.evict();
            self.reindex();
        }
    }

    fn len(&self) -> usize {
        self.entries.len()
    }

    fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn get(&self, token: &str) -> Option<Entry> {
        self.entries.get(token).copied()
    }

    fn writes(&self) -> u64 {
        self.writes
    }

    fn record(&mut self, token: &str, prefer: Language) -> io::Result<()> {
        if !valid_token(token) {
            return Ok(());
        }
        if self.next_seq == u64::MAX {
            let mut items: Vec<_> = self.entries.iter_mut().collect();
            items.sort_by(|a, b| a.1.seq.cmp(&b.1.seq).then_with(|| a.0.cmp(b.0)));
            self.next_seq = 1;
            for (_, entry) in items {
                entry.seq = self.next_seq;
                self.next_seq += 1;
            }
        }
        let seq = self.next_seq;
        self.next_seq += 1;
        let entry = self.entries.entry(token.to_owned()).or_insert(Entry {
            prefer,
            count: 0,
            seq,
        });
        if entry.prefer != prefer {
            entry.prefer = prefer;
            entry.count = 0;
        }
        entry.count = entry.count.saturating_add(1);
        entry.seq = seq;
        self.evict();
        self.reindex();
        self.save()
    }

    fn forget(&mut self, token: &str) -> io::Result<bool> {
        let removed = self.entries.remove(token).is_some();
        if removed {
            self.reindex();
            // A second choice of the default sees no entry in memory, even
            // when the old override is still on disk after a failed save.
            self.pending_removal = self.path.is_some();
        }
        if self.pending_removal {
            self.save()?;
        }
        Ok(removed)
    }

    fn clear(&mut self) -> io::Result<()> {
        self.pending_removal = false;
        self.entries.clear();
        self.english_words.clear();
        self.next_seq = 1;
        let mut result = Ok(());
        // The file of this store, or the one that could not be read.
        if let Some(path) = self.path.as_ref().or(self.unread.as_ref()) {
            for p in [path.clone(), temp_path(path)] {
                if let Err(e) = fs::remove_file(&p)
                    && e.kind() != io::ErrorKind::NotFound
                    && result.is_ok()
                {
                    result = Err(e);
                }
            }
        }
        result
    }

    fn reindex(&mut self) {
        self.english_words = self
            .entries
            .iter()
            .filter(|(k, e)| {
                e.prefer == Language::English && k.bytes().all(|b| b.is_ascii_alphabetic())
            })
            .map(|(k, _)| k.to_ascii_lowercase())
            .collect();
    }

    fn evict(&mut self) {
        let excess = self.entries.len().saturating_sub(self.capacity);
        if excess == 0 {
            return;
        }
        let ages = self
            .entries
            .iter()
            .map(|(token, e)| (e.seq, token.as_str()));
        if excess == 1 {
            if let Some((_, token)) = ages.min() {
                let oldest = token.to_owned();
                self.entries.remove(&oldest);
            }
            return;
        }
        let mut ages: Vec<_> = ages.collect();
        let (seq, token) = *ages.select_nth_unstable(excess).1;
        let token = token.to_owned();
        self.entries
            .retain(|k, e| (e.seq, k.as_str()) >= (seq, token.as_str()));
    }

    fn to_json(&self) -> String {
        let mut items: Vec<(&String, &Entry)> = self.entries.iter().collect();
        items.sort_by(|a, b| a.1.seq.cmp(&b.1.seq).then_with(|| a.0.cmp(b.0)));
        let mut out = String::new();
        out.push_str("{\n  \"format\": ");
        json::write_string(&mut out, FILE_FORMAT);
        out.push_str(&format!(
            ",\n  \"version\": {FILE_VERSION},\n  \"entries\": ["
        ));
        for (i, (token, e)) in items.iter().enumerate() {
            out.push_str(if i == 0 { "\n    " } else { ",\n    " });
            out.push_str("{\"token\": ");
            json::write_string(&mut out, token);
            let prefer = match e.prefer {
                Language::Japanese => "japanese",
                Language::English => "english",
            };
            out.push_str(&format!(
                ", \"prefer\": \"{prefer}\", \"count\": {}, \"seq\": {}}}",
                e.count, e.seq
            ));
        }
        out.push_str(if items.is_empty() {
            "]\n}\n"
        } else {
            "\n  ]\n}\n"
        });
        out
    }

    /// Writes the file atomically (temporary file, then rename).
    fn save(&mut self) -> io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        if let Some(dir) = path.parent()
            && !dir.as_os_str().is_empty()
        {
            fs::create_dir_all(dir)?;
        }
        let tmp = temp_path(path);
        if let Err(e) = fs::remove_file(&tmp)
            && e.kind() != io::ErrorKind::NotFound
        {
            return Err(e);
        }
        let mut f = fs::File::create_new(&tmp)?;
        let result = f
            .write_all(self.to_json().as_bytes())
            .and_then(|_| f.sync_all());
        drop(f);
        if let Err(e) = result.and_then(|_| fs::rename(&tmp, path)) {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        self.pending_removal = false;
        self.writes += 1;
        Ok(())
    }
}

fn temp_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    path.with_file_name(name)
}

fn valid_token(token: &str) -> bool {
    !token.is_empty()
        && token.chars().count() <= MAX_TOKEN_CHARS
        && !token.chars().any(char::is_control)
}

impl Preferences for State {
    fn preference(&self, token: &str) -> Option<Language> {
        self.entries.get(token).map(|e| e.prefer)
    }

    fn is_english_word(&self, word: &str) -> bool {
        // Learned letter-only English tokens act as lexicon words in
        // segmentation (compared in lowercase).
        self.english_words.contains(word)
    }

    fn is_english_prefix(&self, prefix: &str) -> bool {
        self.english_words
            .iter()
            .any(|w| w.len() > prefix.len() && w.starts_with(prefix))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_and_forgets_in_memory() {
        let mut s = OverrideStore::in_memory();
        s.record("discord", Language::English).unwrap();
        s.record("discord", Language::English).unwrap();
        assert_eq!(s.get("discord").unwrap().count, 2);
        s.record("discord", Language::Japanese).unwrap();
        let e = s.get("discord").unwrap();
        assert_eq!((e.prefer, e.count), (Language::Japanese, 1));
        assert!(s.forget("discord").unwrap());
        assert!(s.is_empty());
        assert_eq!(s.writes(), 0, "in-memory stores never write");
    }

    #[test]
    fn evicts_the_oldest_entries() {
        let mut s = OverrideStore::in_memory();
        s.set_capacity(2);
        s.record("a1", Language::English).unwrap();
        s.record("b2", Language::English).unwrap();
        s.record("a1", Language::English).unwrap();
        s.record("c3", Language::English).unwrap();
        assert!(s.get("b2").is_none());
        assert!(s.get("a1").is_some() && s.get("c3").is_some());
    }

    #[test]
    fn rejects_unusable_tokens() {
        let mut s = OverrideStore::in_memory();
        s.record("", Language::English).unwrap();
        s.record(&"x".repeat(MAX_TOKEN_CHARS + 1), Language::English)
            .unwrap();
        s.record("a\nb", Language::English).unwrap();
        assert!(s.is_empty());
    }

    #[test]
    fn learned_english_words_help_segmentation() {
        let mut s = OverrideStore::in_memory();
        s.record("Kein", Language::English).unwrap();
        assert!(s.is_english_word("kein"));
        assert!(!s.is_english_word("kei"));
        s.record("new", Language::English).unwrap();
        s.set_capacity(1);
        assert!(!s.is_english_word("kein"));
        assert!(s.is_english_word("new"));
    }

    #[test]
    fn a_clone_is_another_handle_to_the_same_store() {
        let mut a = OverrideStore::in_memory();
        let mut b = a.clone();
        a.record("discord", Language::English).unwrap();
        assert_eq!(b.get("discord").unwrap().prefer, Language::English);
        assert!(b.is_english_word("discord"));
        b.clear().unwrap();
        assert!(a.is_empty());
    }
}
