//! The compact English lexicon (`data/english.txt`).
//!
//! The list is written for TRIMASEL and ships under its MIT License; no
//! third-party word list is bundled (see `docs/m3-modeless-romaji.md`).

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::romaji::{self, Completion};

const BUILTIN: &str = include_str!("../data/english.txt");

/// How a lexicon word competes with a Japanese reading of the same letters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LexClass {
    /// English. Either the letters do not read as natural romaji, or the
    /// kana reading is not a common Japanese word (`+` in the list).
    English,
    /// The kana reading is common Japanese too (`?` in the list). Japanese
    /// wins unless the previous word was English.
    Ambiguous,
}

/// A problem found while reading a lexicon file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LexiconError {
    pub line: usize,
    pub message: String,
}

impl std::fmt::Display for LexiconError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "lexicon line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for LexiconError {}

/// A set of lowercase English words.
#[derive(Clone, Debug, Default)]
pub struct Lexicon {
    words: HashMap<String, LexClass>,
    /// The same words in sorted order, for prefix queries.
    sorted: Vec<String>,
}

impl Lexicon {
    /// The lexicon built into TRIMASEL.
    pub fn builtin() -> &'static Lexicon {
        static LEXICON: OnceLock<Lexicon> = OnceLock::new();
        LEXICON.get_or_init(|| Lexicon::parse(BUILTIN).expect("built-in lexicon is valid"))
    }

    /// Reads a lexicon in the `data/english.txt` format. Every word must be
    /// lowercase ASCII letters, appear once, and carry a `+` or `?` marker
    /// exactly when its letters read as natural romaji.
    pub fn parse(text: &str) -> Result<Self, LexiconError> {
        let mut words = HashMap::new();
        for (index, line) in text.lines().enumerate() {
            let line_no = index + 1;
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let err = |message: String| LexiconError {
                line: line_no,
                message,
            };
            let (marker, word) = match line.as_bytes()[0] {
                b'+' | b'?' => (Some(line.as_bytes()[0]), &line[1..]),
                _ => (None, line),
            };
            if word.is_empty() || !word.bytes().all(|b| b.is_ascii_lowercase()) {
                return Err(err(format!("{word:?} is not lowercase ASCII letters")));
            }
            let natural = romaji::read(word, Completion::Complete).is_some();
            let class = match (marker, natural) {
                (None, false) | (Some(b'+'), true) => LexClass::English,
                (Some(b'?'), true) => LexClass::Ambiguous,
                (None, true) => {
                    return Err(err(format!(
                        "{word:?} reads as romaji; mark it with + or ?"
                    )));
                }
                (Some(_), false) => {
                    return Err(err(format!(
                        "{word:?} does not read as romaji; remove the marker"
                    )));
                }
                (Some(_), true) => unreachable!("markers are + or ?"),
            };
            if words.insert(word.to_owned(), class).is_some() {
                return Err(err(format!("{word:?} appears twice")));
            }
        }
        let mut sorted: Vec<String> = words.keys().cloned().collect();
        sorted.sort_unstable();
        Ok(Self { words, sorted })
    }

    /// `true` when `prefix` (lowercase) is the start of a longer lexicon
    /// word, so the token may still become that word (`vrcha` -> `vrchat`).
    pub fn is_proper_prefix(&self, prefix: &str) -> bool {
        let at = self.sorted.partition_point(|w| w.as_str() <= prefix);
        self.sorted
            .get(at)
            .is_some_and(|w| w.starts_with(prefix) && w.len() > prefix.len())
    }

    /// Class of `word` (compared in lowercase).
    pub fn get(&self, word: &str) -> Option<LexClass> {
        if word.bytes().all(|b| b.is_ascii_lowercase()) {
            self.words.get(word).copied()
        } else {
            self.words.get(&word.to_ascii_lowercase()).copied()
        }
    }

    pub fn len(&self) -> usize {
        self.words.len()
    }

    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_lexicon_is_consistent() {
        // Panics with the offending line if a marker is missing or wrong.
        let lexicon = Lexicon::parse(BUILTIN).unwrap_or_else(|e| panic!("{e}"));
        assert!(lexicon.len() > 500, "{}", lexicon.len());
        assert_eq!(lexicon.get("discord"), Some(LexClass::English));
        assert_eq!(lexicon.get("Discord"), Some(LexClass::English));
        assert_eq!(lexicon.get("game"), Some(LexClass::English));
        assert_eq!(lexicon.get("no"), Some(LexClass::Ambiguous));
        assert_eq!(lexicon.get("kyouha"), None);
        assert!(lexicon.is_proper_prefix("vrcha"));
        assert!(!lexicon.is_proper_prefix("vrchat"));
        assert!(!lexicon.is_proper_prefix("githubno"));
    }

    #[test]
    fn markers_are_checked() {
        assert!(Lexicon::parse("game").is_err());
        assert!(Lexicon::parse("+world").is_err());
        assert!(Lexicon::parse("world\nworld").is_err());
        assert!(Lexicon::parse("World").is_err());
        let l = Lexicon::parse("# c\n+game\n?no\nworld\n").unwrap();
        assert_eq!(l.len(), 3);
    }
}
