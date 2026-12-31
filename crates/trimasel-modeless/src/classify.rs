//! Language decision for one token of raw romaji keys.
//!
//! A *token* is the raw key sequence typed since the last commit or word
//! boundary (`Space`). The classifier decides whether the token is Japanese
//! (send it through kana-kanji conversion), English (keep the keys as
//! typed), or a mix of both (`githubno` -> `github` + `の`).
//!
//! Signals, strongest first:
//!
//! 1. Field hints (`ascii_only`, `url`, `password`).
//! 2. The user's own earlier choice for this token (local learning).
//! 3. Field hint `ascii_preferred`.
//! 4. Syntax: URLs, e-mail addresses, paths, mentions, tags, identifiers,
//!    versions, number blocks, contractions.
//! 5. Segmentation of the letters into Japanese runs (natural romaji) and
//!    English runs (lexicon words, learned English words, or letters that
//!    do not read as romaji), choosing the explanation with the lowest
//!    cost. Uppercase letters (typed with `Shift`) never belong to a
//!    Japanese run.
//!
//! A token whose letters all read as natural romaji is never split; it is
//! Japanese unless the whole token is a lexicon word that prefers English or
//! several words joined by hyphens (`game-time`).

/// Kind of text field. The type lives in `trimasel-conversion` so the
/// local protocol and this layer share one typed vocabulary; an unknown
/// protocol name is refused at the protocol boundary and never reaches
/// this crate.
pub use trimasel_conversion::FieldHint;

use crate::lexicon::{LexClass, Lexicon};
use crate::romaji::{self, Completion};
use crate::syntax::{self, Syntax};

/// Language of a run of keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    /// Kana-kanji conversion.
    Japanese,
    /// The keys as typed (half-width ASCII).
    English,
}

impl Language {
    pub fn other(self) -> Self {
        match self {
            Self::Japanese => Self::English,
            Self::English => Self::Japanese,
        }
    }
}

/// Language of a whole token.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TokenLanguage {
    Japanese,
    English,
    /// English and Japanese runs inside one token.
    Mixed,
}

impl From<Language> for TokenLanguage {
    fn from(l: Language) -> Self {
        match l {
            Language::Japanese => Self::Japanese,
            Language::English => Self::English,
        }
    }
}

/// Whether the token is still being typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stage {
    /// After each key: trailing letters may still become kana.
    Typing,
    /// At a decision point (`Space`, `Enter`).
    Final,
}

/// Why the classifier decided as it did (strongest signal).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reason {
    FieldHint,
    /// The user chose this language for this token before.
    Learned,
    Syntax(Syntax),
    /// The token contains uppercase letters (typed with `Shift`).
    Uppercase,
    /// The letters do not read as natural romaji.
    NotRomaji,
    /// Lexicon word(s).
    Lexicon,
    /// An ambiguous word after an English word.
    PreviousEnglish,
    /// The letters read as natural romaji.
    Romaji,
    /// A reading entered directly on the kana keyboard.
    Kana,
    /// Punctuation only; follows the previous word.
    Punctuation,
    /// The user chose the language of this token with `英 / あ` or by
    /// picking a candidate.
    Manual,
}

/// A run of the token in one language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    /// Raw keys of the run, including attached punctuation.
    pub text: String,
    pub language: Language,
}

/// The classifier's answer for one token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    pub language: TokenLanguage,
    /// Runs in order; one run unless `language` is `Mixed`.
    pub runs: Vec<Run>,
    pub reason: Reason,
}

impl Decision {
    pub(crate) fn whole(raw: &str, language: Language, reason: Reason) -> Self {
        Self {
            language: language.into(),
            runs: vec![Run {
                text: raw.to_owned(),
                language,
            }],
            reason,
        }
    }
}

/// The user's learned choices (implemented by the override store).
pub trait Preferences {
    /// Language the user chose for this token before, if any.
    fn preference(&self, token: &str) -> Option<Language>;
    /// `true` when the user taught that `word` (lowercase letters) is
    /// English, so segmentation may use it like a lexicon word.
    fn is_english_word(&self, word: &str) -> bool;
    /// `true` when `prefix` (lowercase) starts a longer learned English
    /// word.
    fn is_english_prefix(&self, _prefix: &str) -> bool {
        false
    }
}

/// No learned choices.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoPreferences;

impl Preferences for NoPreferences {
    fn preference(&self, _: &str) -> Option<Language> {
        None
    }
    fn is_english_word(&self, _: &str) -> bool {
        false
    }
}

/// Everything around the token that the decision may use.
#[derive(Clone, Copy)]
pub struct Context<'a> {
    /// Language of the word before this token, if known.
    pub previous: Option<Language>,
    pub hint: FieldHint,
    pub stage: Stage,
    pub lexicon: &'a Lexicon,
    pub preferences: &'a dyn Preferences,
}

impl std::fmt::Debug for Context<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Context")
            .field("previous", &self.previous)
            .field("hint", &self.hint)
            .field("stage", &self.stage)
            .finish_non_exhaustive()
    }
}

impl Context<'static> {
    /// Built-in lexicon, no learned choices, chat field, no previous word.
    pub fn new(stage: Stage) -> Self {
        Self {
            previous: None,
            hint: FieldHint::Chat,
            stage,
            lexicon: Lexicon::builtin(),
            preferences: &NoPreferences,
        }
    }
}

impl<'a> Context<'a> {
    pub fn with_previous(mut self, previous: Option<Language>) -> Self {
        self.previous = previous;
        self
    }

    pub fn with_hint(mut self, hint: FieldHint) -> Self {
        self.hint = hint;
        self
    }

    pub fn with_preferences<'b>(self, preferences: &'b dyn Preferences) -> Context<'b>
    where
        'a: 'b,
    {
        Context {
            previous: self.previous,
            hint: self.hint,
            stage: self.stage,
            lexicon: self.lexicon,
            preferences,
        }
    }
}

/// Key under which a token's learned choice is stored: the token without
/// edge punctuation, case kept.
pub fn learning_key(raw: &str) -> &str {
    syntax::trim_edges(raw).1
}

/// Costs of the segmentation (lower is better). Every run pays a fixed
/// cost plus a cost per character. Unknown English letters cost more per
/// character and per run, so a token splits only where lexicon words or
/// natural romaji explain it better than "one unknown English word".
/// Lexicon letters cost a little less than romaji letters so the longer
/// English word wins a tie (`loginshite` -> `login` + `して`, not `log` +
/// `いんして`); natural-romaji tokens are protected by the no-split rule.
const COST_RUN: u32 = 6;
const COST_CHAR: u32 = 2;
const COST_LEXICON_CHAR: u32 = 1;
/// Extra cost for a `-s` plural directly before a Japanese run that can take
/// the `s` (`friends` + `uru`), so the singular plus `s`-kana wins
/// (`friend` + `suru`) while keeping the plural before particles (`friendsga`,
/// `settingsha`) and English words (`friends-only`).
const COST_PLURAL_S_PENALTY: u32 = COST_CHAR - COST_LEXICON_CHAR + 1;
const COST_UNKNOWN_RUN: u32 = 16;
const COST_UNKNOWN_CHAR: u32 = 3;
/// Longest word looked up in the lexicon or the learned words.
const MAX_WORD: usize = 32;
/// Longest piece segmented; longer pieces are judged as a whole.
const MAX_SEGMENTED: usize = 64;

/// A literal ending on a complete romaji word. Keep the keys in the
/// token: another vowel may still turn the last `w` into a syllable.
fn chat_suffix<'a>(raw: &'a str, ctx: &Context<'_>) -> Option<(&'a str, &'a str)> {
    if raw.ends_with('w') {
        let stem = raw.trim_end_matches('w');
        // As in the composer's live split, wait for two morae. A shorter
        // stem can belong to an English word (saw, bow, awww).
        if !stem.bytes().any(|b| b.is_ascii_lowercase())
            || romaji::read(stem, Completion::Complete)?.morae < 2
        {
            return None;
        }
        // Include the first ASCII w so "rainbow" and "rainbowww" both
        // keep the known word, even though "rainbo" reads as romaji.
        if is_known_english(&raw[..stem.len() + 1], ctx) {
            return None;
        }
        return Some(raw.split_at(stem.len()));
    }

    let (prefix, face) = ["<3", "(^o^)"]
        .into_iter()
        .find_map(|face| raw.strip_suffix(face).map(|prefix| (prefix, face)))?;
    if face == "<3" && prefix.len() == 1 {
        return None;
    }
    let word = prefix.strip_suffix('~').unwrap_or(prefix);
    for part in word.split('~') {
        if !part.bytes().any(|b| b.is_ascii_lowercase()) {
            return None;
        }
        romaji::read(part, Completion::Complete)?;
    }
    Some((prefix, face))
}

fn with_chat_suffix(raw: &str, ctx: &Context<'_>) -> Option<Decision> {
    let (prefix, suffix) = chat_suffix(raw, ctx)?;
    // Each prefix is a complete reading, so this call cannot peel off
    // another suffix.
    let mut decision = classify(
        prefix,
        &Context {
            stage: Stage::Final,
            ..*ctx
        },
    );
    if decision.language != TokenLanguage::Japanese {
        return None;
    }
    decision.language = TokenLanguage::Mixed;
    decision.runs.push(Run {
        text: suffix.to_owned(),
        language: Language::English,
    });
    Some(decision)
}

pub(crate) fn is_kana(raw: &str) -> bool {
    !raw.is_empty()
        && raw
            .chars()
            .all(|c| matches!(c, 'ぁ'..='ゖ' | 'ー' | '、' | '。'))
}

/// Decides the language of `raw`.
pub fn classify(raw: &str, ctx: &Context<'_>) -> Decision {
    if ctx.hint.is_direct() {
        return Decision::whole(raw, Language::English, Reason::FieldHint);
    }
    if is_kana(raw) {
        return Decision::whole(raw, Language::Japanese, Reason::Kana);
    }
    let (lead, core, trail) = syntax::trim_edges(raw);
    if core.is_empty() || core.chars().all(|c| c == '-' || c == 'ー') {
        let language = ctx.previous.unwrap_or(Language::English);
        return Decision::whole(raw, language, Reason::Punctuation);
    }
    if let Some(language) = ctx.preferences.preference(core) {
        return Decision::whole(raw, language, Reason::Learned);
    }
    if ctx.hint == FieldHint::AsciiPreferred {
        return Decision::whole(raw, Language::English, Reason::FieldHint);
    }
    if let Some(decision) = with_chat_suffix(raw, ctx) {
        return decision;
    }
    if let Some((language, reason)) = numbered_reading(core, completion_for(ctx.stage), ctx) {
        return Decision::whole(raw, language, reason);
    }
    let chars: Vec<char> = core.chars().collect();
    let pieces = split_pieces(&chars, ctx);
    let syntax = syntax::detect(core);
    // `ashita9jini` and `quest3de` look like identifiers (`user123`) to the
    // syntax rules.
    let numbered =
        matches!(syntax, None | Some(Syntax::Identifier)) && has_numbered_piece(&pieces, ctx);
    let plain_alnum = syntax == Some(Syntax::Identifier) && syntax::is_plain_alnum_identifier(core);
    if !numbered {
        if let Some(s) = syntax
            && !plain_alnum
        {
            return Decision::whole(raw, Language::English, Reason::Syntax(s));
        }
        if core.starts_with(|c: char| c.is_ascii_digit()) {
            return Decision::whole(raw, Language::English, Reason::NotRomaji);
        }
    }

    let has_upper = core.chars().any(|c| c.is_ascii_uppercase());
    let mut spans: Vec<(usize, usize, Language)> = Vec::new();
    let mut english_reason = None;
    let mut start = 0;
    for piece in &pieces {
        let segments = if numbered {
            segment_with_numbers(piece, ctx)
        } else {
            segment(piece, ctx)
        };
        for seg in &segments {
            if seg.language == Language::English {
                english_reason = Some(weaker(english_reason, seg.reason));
            }
            spans.push((start + seg.start, start + seg.end, seg.language));
        }
        start += piece.chars.len() + piece.punctuation.len();
        if let Some(last) = spans.last_mut() {
            last.1 = start; // punctuation joins the run before it
        }
    }

    let mut runs: Vec<Run> = Vec::new();
    for (s, e, language) in spans {
        let text: String = chars[s..e].iter().collect();
        match runs.last_mut() {
            Some(last) if last.language == language => last.text.push_str(&text),
            _ => runs.push(Run { text, language }),
        }
    }
    if let Some(first) = runs.first_mut() {
        first.text.insert_str(0, lead);
    }
    if let Some(last) = runs.last_mut() {
        last.text.push_str(trail);
    }
    let language = match (
        runs.iter().any(|r| r.language == Language::Japanese),
        runs.iter().any(|r| r.language == Language::English),
    ) {
        (true, false) => TokenLanguage::Japanese,
        (false, true) => TokenLanguage::English,
        _ => TokenLanguage::Mixed,
    };
    let reason = match language {
        TokenLanguage::Japanese => Reason::Romaji,
        TokenLanguage::English if let Some(s) = syntax => Reason::Syntax(s),
        _ if has_upper => Reason::Uppercase,
        _ => english_reason.unwrap_or(Reason::NotRomaji),
    };
    Decision {
        language,
        runs,
        reason,
    }
}

/// Divides a token at its sentence punctuation. Punctuation between two
/// digits belongs to the number (`1,000`).
fn split_pieces<'c>(chars: &'c [char], ctx: &Context<'_>) -> Vec<Piece<'c>> {
    let is_mark = |i: usize| syntax::is_sentence_punctuation(chars[i]);
    let is_digit = |i: usize| chars.get(i).is_some_and(char::is_ascii_digit);
    let skip = |mut i: usize, mark: bool| {
        while i < chars.len() && is_mark(i) == mark {
            i += 1;
        }
        i
    };
    let mut pieces = Vec::new();
    let mut start = 0;
    while start < chars.len() {
        let mut end = skip(start, false);
        let mut next = skip(end, true);
        while end > start && is_digit(end - 1) && is_digit(next) {
            end = skip(next, false);
            next = skip(end, true);
        }
        pieces.push(Piece {
            chars: &chars[start..end],
            punctuation: &chars[end..next],
            pending_allowed: ctx.stage == Stage::Typing && end == chars.len(),
            // Later pieces follow punctuation, not a word boundary.
            previous: ctx.previous.filter(|_| start == 0),
            stretched: false,
        });
        start = next;
    }
    for word in pieces.chunk_by_mut(|p, _| p.punctuation.iter().all(|&c| c == '~')) {
        let stretched = word.len() > 1
            && word.iter().all(Piece::reads_as_romaji)
            && !word
                .iter()
                .all(|p| lex_class(&p.text(), ctx) == Some(LexClass::English));
        for piece in word {
            piece.stretched = stretched;
        }
    }
    pieces
}

/// `true` when punctuation separates Japanese with a number or a minute unit from the
/// rest of the token (`hai,3ji`, `ok,3ji`). A period may also start a file
/// extension (`1nen.pdf`) and a `~` a revision (`1234abe~1`), so with one of
/// them every piece has to be Japanese.
fn has_numbered_piece(pieces: &[Piece<'_>], ctx: &Context<'_>) -> bool {
    pieces
        .iter()
        .any(|p| numbered_reading(&p.text(), p.completion(), ctx).is_some())
        && (!pieces
            .iter()
            .any(|p| p.punctuation.iter().any(|c| matches!(c, '.' | '~')))
            || pieces
                .iter()
                .flat_map(|p| segment_with_numbers(p, ctx))
                .all(|s| s.language == Language::Japanese))
}

/// Judges one piece of a token that has numbers in it by the same rules as
/// a token of its own.
fn segment_with_numbers(piece: &Piece<'_>, ctx: &Context<'_>) -> Vec<Segment> {
    let text = piece.text();
    if let Some(language) = ctx.preferences.preference(&text) {
        return piece.whole(language, Reason::Learned);
    }
    if let Some((language, reason)) = numbered_reading(&text, piece.completion(), ctx) {
        return piece.whole(language, reason);
    }
    if let Some(s) = syntax::detect(&text)
        && !(s == Syntax::Identifier && syntax::is_plain_alnum_identifier(&text))
    {
        return piece.whole(Language::English, Reason::Syntax(s));
    }
    if piece.chars[0].is_ascii_digit() {
        return piece.whole(Language::English, Reason::NotRomaji);
    }
    segment(piece, ctx)
}

fn numbered_reading(
    core: &str,
    completion: Completion,
    ctx: &Context<'_>,
) -> Option<(Language, Reason)> {
    if core.ends_with("min")
        && core.starts_with(|c: char| c.is_ascii_digit())
        && !core.contains([':', '%'])
        && strip_number(core) == Some("min")
    {
        return Some((Language::English, Reason::Syntax(Syntax::Number)));
    }
    reads_with_numbers(core, completion, ctx).then_some((Language::Japanese, Reason::Romaji))
}

/// `true` when `core` is Japanese text with numbers in it (`3ji`,
/// `ashita9jini`, `10ji20pun`, `3~4nin`): all the letters read as natural
/// romaji and some of them follow the last number. An English word
/// (`one2one`) or a single letter (`e2e`, `i18n`) before a number marks a
/// name or a term. An English word after a percentage (`100%sure`) is
/// English, but after other numbers its letters may be a counter
/// (`mou1done`).
fn reads_with_numbers(core: &str, completion: Completion, ctx: &Context<'_>) -> bool {
    let may_precede_number = |letters: &str| {
        let word = letters.trim_matches(['-', 'ー']);
        word.len() != 1
            && lex_class(word, ctx) != Some(LexClass::English)
            && romaji::read(letters, Completion::Complete).is_some()
    };
    let mut rest = core;
    loop {
        let (letters, number) = split_at_digit(rest);
        if number.is_empty() {
            let after_percent = core[..core.len() - letters.len()].ends_with('%');
            return rest.len() < core.len()
                && letters.contains(|c: char| c.is_ascii_alphabetic())
                && !(after_percent && lex_class(letters, ctx) == Some(LexClass::English))
                && romaji::read(letters, completion).is_some();
        }
        if !letters.is_empty() && !may_precede_number(letters) {
            return false;
        }
        let Some(after) = strip_number(number) else {
            return false;
        };
        // A range (`3~4nin`) goes on with its second number.
        rest = after
            .strip_prefix('~')
            .filter(|end| end.starts_with(|c: char| c.is_ascii_digit()))
            .unwrap_or(after);
    }
}

fn split_at_digit(s: &str) -> (&str, &str) {
    s.split_at(s.find(|c: char| c.is_ascii_digit()).unwrap_or(s.len()))
}

/// Removes the number that `s` starts with: a whole or decimal number, a
/// time (`10:30`, `1:23:45`), or a ratio (`16:9`), with a `%` after it unless
/// more digits follow (`10%20`). Commas are allowed in a single integer part
/// only, in groups of three digits.
fn strip_number(s: &str) -> Option<&str> {
    let mut rest = s.trim_start_matches(|c: char| c.is_ascii_digit() || c == ',');
    let integer = &s[..s.len() - rest.len()];
    let valid = match integer.split_once(',') {
        Some((first, groups)) => {
            first.len() <= 3 && groups.split(',').all(|group| group.len() == 3)
        }
        None => !integer.is_empty(),
    };
    if !integer.contains(',') {
        for _ in 0..2 {
            rest = strip_marked_digits(rest, ':');
        }
    }
    rest = strip_marked_digits(rest, '.');
    if let Some(after) = rest.strip_prefix('%')
        && !after.starts_with(|c: char| c.is_ascii_digit())
    {
        rest = after;
    }
    valid.then_some(rest)
}

/// Removes `mark` and the digits after it; `s` as it is without both.
fn strip_marked_digits(s: &str, mark: char) -> &str {
    match s.strip_prefix(mark) {
        Some(digits) if digits.starts_with(|c: char| c.is_ascii_digit()) => {
            digits.trim_start_matches(|c: char| c.is_ascii_digit())
        }
        _ => s,
    }
}

/// Class of `word` in the lexicon; a word the user taught is English.
fn lex_class(word: &str, ctx: &Context<'_>) -> Option<LexClass> {
    ctx.lexicon.get(word).or_else(|| {
        ctx.preferences
            .is_english_word(word)
            .then_some(LexClass::English)
    })
}

/// `true` when `word` (lowercase ASCII) is a `-s` plural of another English
/// word (`friends` -> `friend`), excluding words where the `s` is not a plural
/// (`https`, `thanks`).
fn is_plural_s(word: &str, ctx: &Context<'_>) -> bool {
    !matches!(word, "https" | "thanks")
        && word
            .strip_suffix('s')
            .is_some_and(|base| base.len() >= 2 && lex_class(base, ctx) == Some(LexClass::English))
}

/// `true` when `tail` starts a Japanese run whose first sound can take a
/// preceding `s` (`su`, `shi`, `sa`, `se`, `so`, `shu`, `sho`), leaving out
/// `ha` (`は`) and `he`-started words (`settingshenkou`) so plurals keep them
/// (`settingsha` -> `settings` + `は`).
fn takes_s_onset(tail: &[char]) -> bool {
    matches!(tail.first(), Some('a' | 'i' | 'u' | 'e' | 'o'))
        || (tail.first() == Some(&'h') && matches!(tail.get(1), Some('i' | 'u' | 'o')))
}

/// Everyday pronouns whose last two letters also start many English words.
const PRONOUNS: [&str; 7] = ["are", "dare", "dore", "kare", "kore", "ore", "sore"];

/// `true` when the English word `letters[from..to]` would take the `re` of a
/// pronoun that starts the token although an English word follows the
/// pronoun: `orequest` is `ore` + `quest`, not `o` + `request`.
fn cuts_a_pronoun(letters: &[char], from: usize, to: usize, ctx: &Context<'_>) -> bool {
    let after = from + "re".len();
    if from == 0 || after >= to {
        return false;
    }
    let pronoun: String = letters[..after].iter().collect();
    let rest: String = letters[after..to].iter().collect();
    PRONOUNS.contains(&pronoun.as_str()) && lex_class(&rest, ctx) == Some(LexClass::English)
}

/// `true` for lexicon words joined by hyphens (`friend-only`, `check-in`), at
/// least one of them marked as English. An ambiguous word at either end has
/// to end in `n` (`in`, `on`). The others are more likely a drawn-out sound
/// (`so-cool`) or a particle (`ok-yo`).
fn is_hyphenated_english(word: &str, ctx: &Context<'_>) -> bool {
    let words: Vec<&str> = word.split('-').collect();
    let is_english = |w: &str| lex_class(w, ctx) == Some(LexClass::English);
    words.len() > 1
        && [words[0], words[words.len() - 1]]
            .iter()
            .all(|w| is_english(w) || w.ends_with('n'))
        && words.iter().any(|w| is_english(w))
        && words.iter().all(|w| lex_class(w, ctx).is_some())
}

/// Splits `chars` into `(letters, digits)` when `chars` is one or more ASCII
/// lowercase letters followed by one or more ASCII digits.
fn split_numbered_word(chars: &[char]) -> Option<(&[char], &[char])> {
    let first_digit = chars.iter().position(char::is_ascii_digit)?;
    if first_digit == 0 {
        return None;
    }
    let (letters, digits) = chars.split_at(first_digit);
    (letters.iter().all(char::is_ascii_lowercase) && digits.iter().all(char::is_ascii_digit))
        .then_some((letters, digits))
}

/// `true` when `chars` is a known English word (in the lexicon as English or
/// learned as English) followed by one or more ASCII digits (`quest3`,
/// `windows11`).
fn is_numbered_english(chars: &[char], ctx: &Context<'_>) -> bool {
    let Some((letters, _)) = split_numbered_word(chars) else {
        return false;
    };
    let word: String = letters.iter().collect();
    lex_class(&word, ctx) == Some(LexClass::English)
}

/// `true` when `raw` (ignoring surrounding punctuation) is a known English
/// word: in the lexicon as English, learned as English, known words joined by
/// hyphens, or a known English word followed by digits (`quest3`). Unknown runs
/// (`anoc` in `anocondition`, `Inter` in `International`) return `false` so
/// typing does not split them off early.
pub(crate) fn is_known_english(raw: &str, ctx: &Context<'_>) -> bool {
    let (_, core, _) = syntax::trim_edges(raw);
    if core.is_empty() {
        return false;
    }
    let lower = core.to_ascii_lowercase();
    let chars: Vec<char> = lower.chars().collect();
    lex_class(&lower, ctx) == Some(LexClass::English)
        || is_hyphenated_english(&lower, ctx)
        || is_numbered_english(&chars, ctx)
}

fn completion_for(stage: Stage) -> Completion {
    match stage {
        Stage::Typing => Completion::AllowPending,
        Stage::Final => Completion::Complete,
    }
}

/// Keeps the weaker evidence when several English segments disagree, so a
/// token with any unknown letters reports `NotRomaji`.
fn weaker(a: Option<Reason>, b: Reason) -> Reason {
    let rank = |r: Reason| match r {
        Reason::NotRomaji => 0,
        Reason::PreviousEnglish => 1,
        _ => 2,
    };
    match a {
        Some(a) if rank(a) <= rank(b) => a,
        _ => b,
    }
}

/// A part of the token between sentence punctuation.
struct Piece<'c> {
    chars: &'c [char],
    /// The punctuation after it.
    punctuation: &'c [char],
    pending_allowed: bool,
    previous: Option<Language>,
    /// Part of a Japanese word that `~` stretches (`one~chan`), so not an
    /// English word of its own.
    stretched: bool,
}

impl Piece<'_> {
    fn text(&self) -> String {
        self.chars.iter().collect()
    }

    fn completion(&self) -> Completion {
        if self.pending_allowed {
            Completion::AllowPending
        } else {
            Completion::Complete
        }
    }

    fn reads_as_romaji(&self) -> bool {
        romaji::read(&self.text(), self.completion()).is_some()
    }

    fn whole(&self, language: Language, reason: Reason) -> Vec<Segment> {
        vec![Segment {
            start: 0,
            end: self.chars.len(),
            language,
            reason,
        }]
    }
}

#[derive(Clone, Copy, Debug)]
struct Segment {
    start: usize,
    end: usize,
    language: Language,
    reason: Reason,
}

#[derive(Clone, Copy)]
struct Cell {
    cost: u32,
    segments: u32,
    from: usize,
    from_state: usize,
    reason: Reason,
}

const STATE_START: usize = 0;
const STATE_JAPANESE: usize = 1;
const STATE_ENGLISH: usize = 2;
const STATE_PLURAL_S: usize = 3;
const STATE_ENGLISH_DIGIT: usize = 4;

fn better(new: (u32, u32), old: Option<&Cell>) -> bool {
    old.is_none_or(|c| new < (c.cost, c.segments))
}

/// Lowest-cost split of one piece.
fn segment(piece: &Piece<'_>, ctx: &Context<'_>) -> Vec<Segment> {
    let chars = piece.chars;
    let n = chars.len();
    if n == 0 {
        return Vec::new();
    }
    if piece.stretched {
        return piece.whole(Language::Japanese, Reason::Romaji);
    }
    let lower: String = chars.iter().map(|c| c.to_ascii_lowercase()).collect();
    let lower: Vec<char> = lower.chars().collect();
    let upper_prefix: Vec<usize> = std::iter::once(0)
        .chain(chars.iter().scan(0, |acc, c| {
            *acc += usize::from(c.is_ascii_uppercase());
            Some(*acc)
        }))
        .collect();
    let has_upper = |i: usize, j: usize| upper_prefix[j] > upper_prefix[i];
    let natural = |i: usize, j: usize| -> bool {
        if has_upper(i, j) {
            return false;
        }
        let completion = if j == n {
            piece.completion()
        } else {
            Completion::Complete
        };
        let s: String = lower[i..j].iter().collect();
        romaji::read(&s, completion).is_some()
    };

    if natural(0, n) {
        // Letters that read as natural romaji are never split: Japanese,
        // unless the whole piece is English in the lexicon.
        let word: String = lower.iter().collect();
        if is_hyphenated_english(&word, ctx) {
            return piece.whole(Language::English, Reason::Lexicon);
        }
        return match lex_class(&word, ctx) {
            Some(LexClass::English) => piece.whole(Language::English, Reason::Lexicon),
            Some(LexClass::Ambiguous) if piece.previous == Some(Language::English) => {
                piece.whole(Language::English, Reason::PreviousEnglish)
            }
            _ => piece.whole(Language::Japanese, Reason::Romaji),
        };
    }
    if n > MAX_SEGMENTED {
        return piece.whole(Language::English, Reason::NotRomaji);
    }

    // table[i][state]: best way to explain chars[..i] ending in `state`.
    let mut table: Vec<[Option<Cell>; 5]> = vec![[None; 5]; n + 1];
    table[0][STATE_START] = Some(Cell {
        cost: 0,
        segments: 0,
        from: 0,
        from_state: STATE_START,
        reason: Reason::Romaji,
    });
    for i in 0..n {
        for state in 0..5 {
            let Some(cell) = table[i][state] else {
                continue;
            };
            // "After an English word" means after a word boundary (`Space`)
            // only: `githubno` keeps its `no` Japanese.
            let previous_english =
                state == STATE_START && piece.previous == Some(Language::English);
            let mut relax = |j: usize, to: usize, add: u32, reason: Reason| {
                let new = (cell.cost + add, cell.segments + 1);
                if better(new, table[j][to].as_ref()) {
                    table[j][to] = Some(Cell {
                        cost: new.0,
                        segments: new.1,
                        from: i,
                        from_state: state,
                        reason,
                    });
                }
            };
            for j in i + 1..=n {
                let len = u32::try_from(j - i).unwrap_or(u32::MAX);
                if natural(i, j) && (state != STATE_ENGLISH_DIGIT || j - i >= 2) {
                    let plural_penalty = if state == STATE_PLURAL_S && takes_s_onset(&lower[i..j]) {
                        COST_PLURAL_S_PENALTY
                    } else {
                        0
                    };
                    relax(
                        j,
                        STATE_JAPANESE,
                        COST_RUN + COST_CHAR * len + plural_penalty,
                        Reason::Romaji,
                    );
                }
                if j - i <= MAX_WORD {
                    if lower[i..j].iter().all(char::is_ascii_lowercase)
                        && !cuts_a_pronoun(&lower, i, j, ctx)
                    {
                        let word: String = lower[i..j].iter().collect();
                        match lex_class(&word, ctx) {
                            Some(LexClass::English) => {
                                let to = if is_plural_s(&word, ctx) {
                                    STATE_PLURAL_S
                                } else {
                                    STATE_ENGLISH
                                };
                                relax(j, to, COST_RUN + COST_LEXICON_CHAR * len, Reason::Lexicon);
                            }
                            // Ambiguous words (`to`, `no`, `a`) are English only
                            // right after an English word; inside a token they
                            // would anchor false splits (`Tokyo` -> `To` + `kyo`).
                            Some(LexClass::Ambiguous) if previous_english => relax(
                                j,
                                STATE_ENGLISH,
                                COST_RUN + COST_LEXICON_CHAR * len,
                                Reason::PreviousEnglish,
                            ),
                            _ => {}
                        }
                    } else if let Some((letters, _)) = split_numbered_word(&lower[i..j])
                        && !cuts_a_pronoun(&lower, i, i + letters.len(), ctx)
                    {
                        let word: String = letters.iter().collect();
                        if lex_class(&word, ctx) == Some(LexClass::English) {
                            relax(
                                j,
                                STATE_ENGLISH_DIGIT,
                                COST_RUN + COST_LEXICON_CHAR * len,
                                Reason::Lexicon,
                            );
                        }
                    }
                }
                if !(i > 0
                    && lower[i].is_ascii_alphanumeric()
                    && lower[i..j].iter().any(char::is_ascii_digit))
                {
                    relax(
                        j,
                        STATE_ENGLISH,
                        COST_UNKNOWN_RUN + COST_UNKNOWN_CHAR * len,
                        Reason::NotRomaji,
                    );
                }
            }
        }
    }

    // Prefer the cheapest; on a tie, fewer segments, then Japanese.
    let end_state = [
        STATE_JAPANESE,
        STATE_ENGLISH,
        STATE_PLURAL_S,
        STATE_ENGLISH_DIGIT,
    ]
    .into_iter()
    .filter(|&s| table[n][s].is_some())
    .min_by_key(|&s| {
        let c = table[n][s].expect("filtered");
        (c.cost, c.segments, usize::from(s != STATE_JAPANESE))
    })
    .expect("an unknown English run always explains the piece");

    let mut segments = Vec::new();
    let (mut j, mut state) = (n, end_state);
    while j > 0 {
        let cell = table[j][state].expect("back pointers are valid");
        segments.push(Segment {
            start: cell.from,
            end: j,
            language: if state == STATE_JAPANESE {
                Language::Japanese
            } else {
                Language::English
            },
            reason: cell.reason,
        });
        j = cell.from;
        state = cell.from_state;
    }
    segments.reverse();
    join_hyphenated_english(&segments, &lower, ctx)
}

/// Joins neighbouring segments that are hyphenated English together. The
/// costs read every `-` as a long vowel (`friend` + `ー` + `only`, `check` +
/// `ーいん`).
fn join_hyphenated_english(
    segments: &[Segment],
    letters: &[char],
    ctx: &Context<'_>,
) -> Vec<Segment> {
    let mut joined = Vec::new();
    let mut rest = segments;
    while let Some(&first) = rest.first() {
        let longest = rest.iter().rposition(|last| {
            let word: String = letters[first.start..last.end].iter().collect();
            is_hyphenated_english(&word, ctx)
        });
        joined.push(longest.map_or(first, |at| Segment {
            end: rest[at].end,
            language: Language::English,
            reason: Reason::Lexicon,
            ..first
        }));
        rest = &rest[longest.unwrap_or(0) + 1..];
    }
    joined
}

/// Text for showing a run while the token is mixed: Japanese runs as
/// hiragana (sentence punctuation as Japanese punctuation, numbers as
/// typed), English runs as typed. Pending letters that do not form kana
/// yet (`k`) stay as typed without reverting the kana before them, while
/// [`Stage::Final`] and punctuation turn a trailing `n` into `ん`.
pub fn display_text(run: &Run, stage: Stage) -> String {
    if run.language == Language::English {
        return run.text.clone();
    }
    let mut out = String::new();
    let mut letters = String::new();
    let flush = |letters: &mut String, out: &mut String, last: bool| {
        if letters.is_empty() {
            return;
        }
        let (lead, core, trail) = syntax::trim_edges(letters);
        out.push_str(lead);
        let completion = if last && trail.is_empty() {
            completion_for(stage)
        } else {
            Completion::Complete
        };
        let reading = romaji::read(core, completion).or_else(|| {
            (completion == Completion::Complete)
                .then(|| romaji::read(core, Completion::AllowPending))
                .flatten()
        });
        match reading {
            Some(r) => out.push_str(&r.kana),
            None => out.push_str(core),
        }
        out.push_str(trail);
        letters.clear();
    };
    let chars: Vec<char> = run.text.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        let in_number = c.is_ascii_digit()
            || (syntax::is_sentence_punctuation(c)
                && i > 0
                && chars[i - 1].is_ascii_digit()
                && chars.get(i + 1).is_some_and(char::is_ascii_digit));
        let mapped = match c {
            // U+FF5E, which Mozc also uses for this key on Windows.
            '~' => Some('～'),
            _ if in_number => Some(c),
            '.' => Some('。'),
            ',' => Some('、'),
            '!' => Some('！'),
            '?' => Some('？'),
            '%' => Some(c), // part of a number
            _ if syntax::is_sentence_punctuation(c) => Some(c),
            _ => None,
        };
        match mapped {
            Some(p) => {
                flush(&mut letters, &mut out, false);
                out.push(p);
            }
            None => letters.push(c),
        }
    }
    flush(&mut letters, &mut out, true);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn final_of(raw: &str, previous: Option<Language>) -> Decision {
        classify(raw, &Context::new(Stage::Final).with_previous(previous))
    }

    fn summary(d: &Decision) -> String {
        d.runs
            .iter()
            .map(|r| {
                let tag = match r.language {
                    Language::Japanese => "ja",
                    Language::English => "en",
                };
                format!("{tag}:{}", r.text)
            })
            .collect::<Vec<_>>()
            .join("|")
    }

    #[test]
    fn natural_romaji_is_japanese_and_never_split() {
        for raw in [
            "kyouha", "wakatta", "gamen", "nameraka", "kanojo", "node", "site",
        ] {
            let d = final_of(raw, None);
            assert_eq!(d.language, TokenLanguage::Japanese, "{raw}: {d:?}");
            assert_eq!(d.runs.len(), 1);
        }
    }

    #[test]
    fn english_words_are_english() {
        for raw in [
            "world", "discord", "vrchat", "github", "hello", "game", "time",
        ] {
            assert_eq!(
                final_of(raw, None).language,
                TokenLanguage::English,
                "{raw}"
            );
        }
    }

    #[test]
    fn everyday_romaji_english_words_and_pro_are_recognized() {
        for raw in [
            "audio", "button", "chase", "define", "domain", "donate", "entire", "erase", "fashion",
            "feature", "fedora", "figure", "future", "garage", "gauge", "gemini", "guide",
            "hidden", "horizon", "huge", "imagine", "inside", "joke", "magazine", "manage",
            "media", "mention", "message", "minute", "mission", "motion", "nation", "nature",
            "noise", "nope", "notion", "opinion", "orange", "origin", "pause", "pipe", "pose",
            "position", "potion", "pro", "radio", "rage", "range", "ratio", "reason", "region",
            "remain", "remote", "rename", "resume", "reuse", "rotate", "route", "routine",
            "season", "session", "shape", "suppose", "union", "usage", "zone",
        ] {
            assert_eq!(summary(&final_of(raw, None)), format!("en:{raw}"), "{raw}");
        }

        for (raw, expected) in [
            ("log-in-button", "en:log-in-button"),
            ("one-minute", "en:one-minute"),
            ("pro-mode", "en:pro-mode"),
            ("api-token", "en:api-token"),
            ("up-to-date", "en:up|ja:-to-date"),
            ("episode", "ja:episode"),
            ("quest2pro", "en:quest2pro"),
            ("iphone15pro", "en:iphone15pro"),
            ("macbookpro", "en:macbookpro"),
            ("prodesu", "en:pro|ja:desu"),
            ("quest2prode", "en:quest2pro|ja:de"),
            // Whole-token natural romaji and Japanese words stay Japanese.
            ("buttonda", "ja:buttonda"),
            ("nopperi", "ja:nopperi"),
            ("oremain", "ja:oremain"),
            ("oremote", "ja:oremote"),
            ("oremoteda", "ja:oremoteda"),
            ("sukinabutton", "ja:sukinabutton"),
            ("anomessage", "ja:anomessage"),
            ("messagesuru", "ja:messagesuru"),
            ("positionshita", "ja:positionshita"),
            // Newly activated plural pairs follow the existing `-s` rule.
            ("Messagesuru", "en:Message|ja:suru"),
            ("Messagesga", "en:Messages|ja:ga"),
        ] {
            assert_eq!(summary(&final_of(raw, None)), expected, "{raw}");
        }

        // Ambiguous additions stay Japanese alone or after Japanese, and
        // switch to English directly after an English word.
        for word in [
            "auto", "date", "demo", "engine", "human", "rate", "sense", "suite", "token", "zero",
        ] {
            assert_eq!(
                final_of(word, None).language,
                TokenLanguage::Japanese,
                "{word}"
            );
            assert_eq!(
                final_of(word, Some(Language::Japanese)).language,
                TokenLanguage::Japanese,
                "{word}"
            );
            let after_en = final_of(word, Some(Language::English));
            assert_eq!(after_en.language, TokenLanguage::English, "{word}");
            assert_eq!(after_en.reason, Reason::PreviousEnglish, "{word}");
        }
    }

    #[test]
    fn mixed_tokens_split_at_lexicon_words() {
        let cases = [
            (
                "vrchatdeworldnihairu",
                "en:vrchat|ja:de|en:world|ja:nihairu",
            ),
            ("githubno", "en:github|ja:no"),
            ("voicewoageru", "en:voice|ja:woageru"),
            ("screenshotwookuru", "en:screenshot|ja:wookuru"),
            ("offlinedetsukau", "en:offline|ja:detsukau"),
            ("batterygasukunai", "en:battery|ja:gasukunai"),
            ("okwakatta", "en:ok|ja:wakatta"),
            ("ok,wakatta", "en:ok,|ja:wakatta"),
            ("VRChatde", "en:VRChat|ja:de"),
        ];
        for (raw, expected) in cases {
            assert_eq!(summary(&final_of(raw, None)), expected, "{raw}");
        }
        // Ambiguous words before digits stay Japanese when all letters read as romaji.
        assert_eq!(final_of("no1de", None).language, TokenLanguage::Japanese);
        assert_eq!(final_of("go2de", None).language, TokenLanguage::Japanese);
    }

    #[test]
    fn english_words_joined_by_a_hyphen_are_one_word() {
        let cases = [
            ("friend-only", "en:friend-only"),
            ("check-in", "en:check-in"),
            ("face-to-face", "en:face-to-face"),
            ("Check-In", "en:Check-In"),
            // Both words also read as romaji.
            ("game-time", "en:game-time"),
            // An ambiguous word that ends in `n`.
            ("in-game", "en:in-game"),
            ("friend-onlyde", "en:friend-only|ja:de"),
            ("file-name.txt", "en:file-name.txt"),
            ("one-to-one", "en:one-to-one"),
            ("friend-only-world", "en:friend-only-world"),
            // Unlisted words stay whole: `proof`.
            ("proof-of-work", "en:proof-of-work"),
            // A drawn-out Japanese sound.
            ("so-cool", "ja:so-|en:cool"),
            ("so-desune", "ja:so-desune"),
            ("one-chan", "ja:one-chan"),
            ("game-no", "ja:game-no"),
            ("ok-", "en:ok|ja:-"),
            ("ok-desu", "en:ok|ja:-desu"),
            ("ok-yo", "en:ok|ja:-yo"),
            ("man-in", "ja:man-in"),
            // Not in the lexicon: `mo`.
            ("ok-mo-ok", "en:ok|ja:-mo-|en:ok"),
            // `one`, `i`, `his`, and `too` are only parts of Japanese words.
            ("ok-onegai", "en:ok|ja:-onegai"),
            ("ok-iiyo", "en:ok|ja:-iiyo"),
            ("ok-hisashiburi", "en:ok|ja:-hisashiburi"),
            ("ok-hisashiburi-", "en:ok|ja:-hisashiburi-"),
            ("ok-too-i", "en:ok|ja:-too-i"),
            ("anone-vrchat", "ja:anone-|en:vrchat"),
            ("githubnofriend-only", "en:github|ja:no|en:friend-only"),
        ];
        for (raw, expected) in cases {
            assert_eq!(summary(&final_of(raw, None)), expected, "{raw}");
        }
        // Ambiguous words before digits stay Japanese when all letters read as romaji.
        assert_eq!(final_of("no1de", None).language, TokenLanguage::Japanese);
        assert_eq!(final_of("go2de", None).language, TokenLanguage::Japanese);
        let d = final_of("in-game", Some(Language::English));
        assert_eq!(summary(&d), "en:in-game");
    }

    #[test]
    fn plural_english_words_yield_trailing_s_to_japanese_s_syllables() {
        let cases = [
            // `s` + vowel and `shi`/`shu`/`sho` belong to the Japanese word.
            ("friendsuru", "en:friend|ja:suru"),
            ("friendshita", "en:friend|ja:shita"),
            ("friendshite", "en:friend|ja:shite"),
            ("friendsan", "en:friend|ja:san"),
            ("friendsettei", "en:friend|ja:settei"),
            ("friendsou", "en:friend|ja:sou"),
            ("friendsita", "en:friend|ja:sita"),
            ("settingsuru", "en:setting|ja:suru"),
            ("settingshita", "en:setting|ja:shita"),
            ("filesakusei", "en:file|ja:sakusei"),
            ("fileshusei", "en:file|ja:shusei"),
            ("appsuru", "en:app|ja:suru"),
            ("modshita", "en:mod|ja:shita"),
            ("modshokai", "en:mod|ja:shokai"),
            ("avatarshita", "en:avatar|ja:shita"),
            ("trackersettei", "en:tracker|ja:settei"),
            ("statsuru", "en:stat|ja:suru"),
            ("ggsuru", "en:gg|ja:suru"),
            ("Friendsuru", "en:Friend|ja:suru"),
            // Uppercase `S` is kept in English.
            ("FRIENDSuru", "en:FRIENDS|ja:uru"),
            // Non-plural words ending in `s` keep their `s`.
            ("httpsaru", "en:https|ja:aru"),
            ("thanksarigatou", "en:thanks|ja:arigatou"),
            // Particles and non-combining starts stay after the plural.
            ("friendsha", "en:friends|ja:ha"),
            ("settingsha", "en:settings|ja:ha"),
            ("filesha", "en:files|ja:ha"),
            ("settingshenkou", "en:settings|ja:henkou"),
            ("fileshyouji", "en:files|ja:hyouji"),
            ("friendsga", "en:friends|ja:ga"),
            ("settingswo", "en:settings|ja:wo"),
            ("filesno", "en:files|ja:no"),
            ("appsga", "en:apps|ja:ga"),
            ("modswo", "en:mods|ja:wo"),
            ("filesya", "en:files|ja:ya"),
            ("friendsyo", "en:friends|ja:yo"),
            ("friendssuru", "en:friends|ja:suru"),
            // Plurals alone and in English compounds stay English.
            ("friends", "en:friends"),
            ("settings", "en:settings"),
            ("games", "en:games"),
            ("areas", "en:areas"),
            ("ideas", "en:ideas"),
            ("eyes", "en:eyes"),
            ("friends-only", "en:friends-only"),
            ("hands-on", "en:hands-on"),
            ("friendsuse", "en:friendsuse"),
            ("friendsonly", "en:friendsonly"),
            ("friendsok", "en:friendsok"),
        ];
        for (raw, expected) in cases {
            assert_eq!(summary(&final_of(raw, None)), expected, "{raw}");
        }
        // Ambiguous words before digits stay Japanese when all letters read as romaji.
        assert_eq!(final_of("no1de", None).language, TokenLanguage::Japanese);
        assert_eq!(final_of("go2de", None).language, TokenLanguage::Japanese);
        // Ambiguous singular (`?hi`) does not make `his` a plural.
        assert_eq!(
            summary(&final_of("Hisuru", Some(Language::English))),
            "en:His|ja:uru"
        );

        let typing = Context::new(Stage::Typing);
        for (raw, expected) in [
            ("friends", "en:friends"),
            ("friendsu", "en:friend|ja:su"),
            ("friendshi", "en:friend|ja:shi"),
            ("friendsha", "en:friends|ja:ha"),
        ] {
            assert_eq!(summary(&classify(raw, &typing)), expected, "{raw}");
        }

        struct LearnedPlural;
        impl Preferences for LearnedPlural {
            fn preference(&self, _: &str) -> Option<Language> {
                None
            }
            fn is_english_word(&self, w: &str) -> bool {
                matches!(w, "discords" | "x" | "xs")
            }
        }
        let learned = Context::new(Stage::Final).with_preferences(&LearnedPlural);
        assert_eq!(
            summary(&classify("discordsuru", &learned)),
            "en:discord|ja:suru"
        );
        assert_eq!(
            summary(&classify("discordsga", &learned)),
            "en:discords|ja:ga"
        );
        // A one-letter learned word (`x`) does not make `xs` a plural.
        assert_eq!(summary(&classify("Xsuru", &learned)), "en:Xs|ja:uru");
    }

    #[test]
    fn everyday_loanwords_with_wi_are_japanese() {
        let cases = [
            ("harowin", "ja:harowin"),
            ("harowinpa-thi-", "ja:harowinpa-thi-"),
            ("windouwohiraku", "ja:windouwohiraku"),
            ("wirusu", "ja:wirusu"),
            ("wisuki-", "ja:wisuki-"),
            ("vrchatnoharowin", "en:vrchat|ja:noharowin"),
            ("githubwindou", "en:github|ja:windou"),
            ("harowinworld", "ja:harowin|en:world"),
            ("harowin!", "ja:harowin!"),
            ("2harowin", "ja:2harowin"),
            // English words, also right before Japanese.
            ("wifiga", "en:wifi|ja:ga"),
            ("wikiwo", "en:wiki|ja:wo"),
            ("winshita", "en:win|ja:shita"),
            ("winkudasai", "en:win|ja:kudasai"),
            ("newinta-netto", "en:new|ja:inta-netto"),
            ("showi-kunai", "en:show|ja:i-kunai"),
            ("windowsde", "en:windows|ja:de"),
            ("wi-fi", "en:wi-fi"),
        ];
        for (raw, expected) in cases {
            assert_eq!(summary(&final_of(raw, None)), expected, "{raw}");
        }
        // Ambiguous words before digits stay Japanese when all letters read as romaji.
        assert_eq!(final_of("no1de", None).language, TokenLanguage::Japanese);
        assert_eq!(final_of("go2de", None).language, TokenLanguage::Japanese);
        for word in ["win", "wing", "with", "wind", "window", "unwitting"] {
            for previous in [None, Some(Language::Japanese)] {
                let d = final_of(word, previous);
                assert_eq!(d.language, TokenLanguage::English, "{word}");
            }
        }
    }

    #[test]
    fn ambiguous_words_follow_the_previous_word() {
        assert_eq!(final_of("no", None).language, TokenLanguage::Japanese);
        assert_eq!(
            final_of("no", Some(Language::Japanese)).language,
            TokenLanguage::Japanese
        );
        let d = final_of("no", Some(Language::English));
        assert_eq!(d.language, TokenLanguage::English);
        assert_eq!(d.reason, Reason::PreviousEnglish);
        // Inside a token the previous word does not count.
        assert_eq!(
            summary(&final_of("githubno", Some(Language::English))),
            "en:github|ja:no"
        );
        assert_eq!(
            summary(&final_of("hai,no", Some(Language::English))),
            "ja:hai,no"
        );
    }

    #[test]
    fn syntax_numbers_and_hints() {
        let d = final_of("https://example.com", None);
        assert_eq!(d.reason, Reason::Syntax(Syntax::Url));
        let contraction = final_of("don’t", None);
        assert_eq!(contraction.reason, Reason::Syntax(Syntax::Contraction));
        assert_eq!(contraction.runs[0].text, "don’t");
        assert_eq!(final_of("123", None).language, TokenLanguage::English);
        assert_eq!(final_of("3ji", None).language, TokenLanguage::Japanese);
        assert_eq!(final_of("Tokyo", None).reason, Reason::Uppercase);
        let ctx = Context::new(Stage::Final).with_hint(FieldHint::AsciiPreferred);
        for raw in ["kyouha", "ashita9jini"] {
            assert_eq!(classify(raw, &ctx).reason, Reason::FieldHint, "{raw}");
        }
        let ctx = Context::new(Stage::Final).with_hint(FieldHint::Password);
        assert_eq!(classify("kyouha", &ctx).reason, Reason::FieldHint);
    }

    #[test]
    fn grouped_numbers_accept_romaji_counters() {
        for raw in [
            "1000en",
            "1,000en",
            "12,345,678en",
            "1.5jikan",
            "0.5byou",
            "1,234.56en",
        ] {
            assert_eq!(
                final_of(raw, None).language,
                TokenLanguage::Japanese,
                "{raw}"
            );
        }
        for raw in [
            "1,000",
            "1,00en",
            "1234,567en",
            "1,,000en",
            "1,000EN",
            "1.5",
            "1.2.3",
            "1.2.3ji",
            "3.txt",
            "1.5EN",
            "1,00.5en",
            "1.5,000en",
            "1..5ji",
        ] {
            assert_eq!(
                final_of(raw, None).language,
                TokenLanguage::English,
                "{raw}"
            );
        }
    }

    #[test]
    fn numbers_among_romaji_are_japanese() {
        for raw in [
            "ashita9jini",
            "10ji20pun",
            "5gatsu3nichi",
            "kin3ji",
            "2-3nin",
            "ato1.5jikan",
            "zenbude1,000en",
            "(ima3ji)",
        ] {
            let d = final_of(raw, None);
            assert_eq!(summary(&d), format!("ja:{raw}"));
            assert_eq!(d.reason, Reason::Romaji, "{raw}");
        }
        let typing = Context::new(Stage::Typing);
        assert_eq!(
            classify("ashita9j", &typing).language,
            TokenLanguage::Japanese
        );
    }

    #[test]
    fn times_and_ratios_count_as_one_number() {
        for raw in [
            "10:30kara",
            "9:00made",
            "25:00goro",
            "1:23:45de",
            "1:23.45de",
            "16:9no",
            "3:2de",
            "10:30-11:30made",
            "ashitano21:00kara",
            "10:30kara11:30made",
            "10:30kara,ikou",
            "ashita,10:30kara",
        ] {
            let d = final_of(raw, None);
            assert_eq!(summary(&d), format!("ja:{raw}"));
            assert_eq!(d.reason, Reason::Romaji, "{raw}");
        }
        for (raw, expected) in [
            ("ok,10:30kara", "en:ok,|ja:10:30kara"),
            ("10:30kara,ok", "ja:10:30kara,|en:ok"),
            ("ashita,10:30", "ja:ashita,|en:10:30"),
            ("ashita,10:30am", "ja:ashita,|en:10:30am"),
            ("3ji,sakura-1:22", "ja:3ji,|en:sakura-1:22"),
            ("ashita,10:30-11:30", "ja:ashita,|en:10:30-11:30"),
        ] {
            assert_eq!(summary(&final_of(raw, None)), expected);
        }
        for raw in [
            "10:30",
            "10:30am",
            "10:30pm",
            "10:30-",
            "10:kara",
            "10::30kara",
            ":30:kara",
            "1:2:3:4kara",
            "10:20:30:40:50:6a",
            "1.5:1de",
            "1,000:1de",
            "1:1,000de",
            "localhost:8080",
            "main:10kara",
            "sakura-1:8080",
            "tokyo-server-1:443",
            "discord-sakura-1:8080",
            "ssh,sakura-1:22",
            "user1:30kara",
            "kara:10",
            "re:zero",
            "10:30/kara",
        ] {
            assert_eq!(summary(&final_of(raw, None)), format!("en:{raw}"));
        }
        let typing = Context::new(Stage::Typing);
        for (raw, expected) in [
            ("10:3", "en:10:3"),
            ("10:30", "en:10:30"),
            ("10:30k", "ja:10:30k"),
            ("10:30kara1", "en:10:30kara1"),
            ("10:30kara11:30m", "ja:10:30kara11:30m"),
        ] {
            assert_eq!(summary(&classify(raw, &typing)), expected);
        }
    }

    #[test]
    fn a_percentage_counts_as_one_number() {
        for raw in [
            "50%kurai",
            "1.5%ijou",
            "1,000%da",
            "10-20%no",
            "10%-20%no",
            "ato20%de",
            "80%kara90%made",
            "50%made",
            "50%kurai,kana",
            "hai,50%kurai",
        ] {
            let d = final_of(raw, None);
            assert_eq!(summary(&d), format!("ja:{raw}"));
            assert_eq!(d.reason, Reason::Romaji, "{raw}");
        }
        for (raw, expected) in [
            ("ok,50%kurai", "en:ok,|ja:50%kurai"),
            ("50%kurai,ok", "ja:50%kurai,|en:ok"),
            ("ashita,50%", "ja:ashita,|en:50%"),
            ("ashita,50%-60%", "ja:ashita,|en:50%-60%"),
            ("ashita,50%off", "ja:ashita,|en:50%off"),
        ] {
            assert_eq!(summary(&final_of(raw, None)), expected);
        }
        for raw in [
            "50%",
            "50%off",
            "100%sure",
            "100%OK",
            "50%%kurai",
            "%kurai",
            "kurai%",
            "a%b",
            "sakura%no",
            "hello%20world",
            "user1%no",
            "2024%20nen",
            "50%/kurai",
        ] {
            assert_eq!(summary(&final_of(raw, None)), format!("en:{raw}"));
        }
        let typing = Context::new(Stage::Typing);
        for (raw, expected) in [
            ("50%", "en:50%"),
            ("50%k", "ja:50%k"),
            ("50%off", "en:50%off"),
        ] {
            assert_eq!(summary(&classify(raw, &typing)), expected);
        }
    }

    #[test]
    fn minutes_stay_english_while_typing_and_on_commit() {
        for stage in [Stage::Typing, Stage::Final] {
            let ctx = Context::new(stage);
            for raw in [
                "5min",
                "10min",
                "0.5min",
                "1.5min",
                "1,000.25min",
                "(5min)!",
                "ok,5min",
            ] {
                assert_eq!(
                    summary(&classify(raw, &ctx)),
                    format!("en:{raw}"),
                    "{stage:?}"
                );
            }
            for (raw, expected) in [
                ("ato,5min", "ja:ato,|en:5min"),
                ("1.5min,ikou", "en:1.5min,|ja:ikou"),
                ("3ji、5min", "ja:3ji、|en:5min"),
            ] {
                assert_eq!(summary(&classify(raw, &ctx)), expected, "{stage:?}");
            }
        }
    }

    #[test]
    fn only_min_after_a_plain_number_gets_the_unit_reading() {
        for stage in [Stage::Typing, Stage::Final] {
            let ctx = Context::new(stage);
            for raw in [
                "min", "5minami", "1minna", "ato5min", "5-10min", "5~10min", "10:30min", "50%min",
                "100en", "5fun", "2page", "3sun", "mou1done",
            ] {
                assert_eq!(
                    summary(&classify(raw, &ctx)),
                    format!("ja:{raw}"),
                    "{stage:?}"
                );
            }
        }
    }

    #[test]
    fn an_english_word_after_a_percentage_stays_english() {
        for raw in ["100%safe", "100%done", "ashita50%off"] {
            assert_eq!(summary(&final_of(raw, None)), format!("en:{raw}"));
        }
        // After other numbers the same letters may be a counter (`度ね`).
        for raw in ["mou1done", "3sun", "80%kara1done"] {
            assert_eq!(summary(&final_of(raw, None)), format!("ja:{raw}"));
        }
    }

    #[test]
    fn punctuation_separates_numbers_from_other_parts() {
        for raw in [
            "3ji,ikou",
            "3ji.ikou",
            "3ji!ikou",
            "3ji、ikou",
            "hai,3ji",
            "hai.3ji",
            "10ji,20pun",
            "ashita9jini,ikou",
            "hai,ashita9jini",
            "1,000en,kudasai",
            "hai,1,000en",
            "1.5jikan?nagai",
            "hai,ikou,3ji",
        ] {
            assert_eq!(summary(&final_of(raw, None)), format!("ja:{raw}"));
        }
        for (raw, expected) in [
            ("ok,3ji", "en:ok,|ja:3ji"),
            ("ok,ashita9jini", "en:ok,|ja:ashita9jini"),
            ("3ji,ok", "ja:3ji,|en:ok"),
            ("3ji。ok", "ja:3ji。|en:ok"),
            ("3ji,githubde", "ja:3ji,|en:github|ja:de"),
            ("3ji,user123", "ja:3ji,|en:user123"),
            ("3ji,@sakuranbo", "ja:3ji,|en:@sakuranbo"),
            ("3ji,1,00enkudasai", "ja:3ji,|en:1,00enkudasai"),
            ("3ji,20", "ja:3ji,|en:20"),
            ("hai,3", "ja:hai,|en:3"),
        ] {
            assert_eq!(summary(&final_of(raw, None)), expected, "{raw}");
        }
        // A period may also start a file extension or a host name, so every
        // part has to be Japanese.
        for raw in [
            "1nen.pdf",
            "3sai.txt",
            "neko.mp3",
            "3ji.ok",
            "3ji.de",
            "3ji,1nen.pdf",
            "3ji@example.com",
            "@neko,3ji",
        ] {
            assert_eq!(summary(&final_of(raw, None)), format!("en:{raw}"));
        }
        // Letters may still become kana only at the end of the token.
        let typing = Context::new(Stage::Typing);
        assert_eq!(summary(&classify("3ji,ik", &typing)), "ja:3ji,ik");
        assert_eq!(summary(&classify("hai,3j", &typing)), "ja:hai,3j");
        assert_eq!(summary(&classify("3j,ikou", &typing)), "en:3j,ikou");
        assert_eq!(summary(&classify("1nen.pd", &typing)), "en:1nen.pd");
    }

    #[test]
    fn laughter_requires_a_complete_japanese_stem_and_respects_english_words() {
        for stage in [Stage::Typing, Stage::Final] {
            let ctx = Context::new(stage);
            for (raw, expected) in [
                ("sugoiw", "ja:sugoi|en:w"),
                ("sugoiwww", "ja:sugoi|en:www"),
                ("arigatouww", "ja:arigatou|en:ww"),
                ("sugoiwa", "ja:sugoiwa"),
                ("sugoiW", "en:sugoiW"),
                ("www", "en:www"),
                ("rainbowww", "en:rainbowww"),
                ("www.example.com", "en:www.example.com"),
                ("@sugoiwww", "en:@sugoiwww"),
                (
                    "https://example.com/sugoiw",
                    "en:https://example.com/sugoiw",
                ),
            ] {
                assert_eq!(summary(&classify(raw, &ctx)), expected, "{raw} {stage:?}");
            }
            for raw in [
                "now", "how", "wow", "rainbow", "anew", "renew", "shadow", "meadow", "somehow",
            ] {
                assert_eq!(
                    summary(&classify(raw, &ctx)),
                    format!("en:{raw}"),
                    "{raw} {stage:?}"
                );
            }
            for hint in [FieldHint::AsciiPreferred, FieldHint::Password] {
                assert_eq!(
                    summary(&classify("sugoiwww", &ctx.with_hint(hint))),
                    "en:sugoiwww"
                );
            }
        }
        for raw in ["w", "saw", "bow", "awww", "helloaww", "gamew", "sugoiwwk"] {
            assert_eq!(summary(&final_of(raw, None)), format!("en:{raw}"), "{raw}");
        }
    }

    #[test]
    fn punctuation_before_a_face_does_not_inherit_a_japanese_reading() {
        for raw in ["--<3", "-(^o^)", "ー~<3"] {
            assert_eq!(
                summary(&final_of(raw, Some(Language::Japanese))),
                format!("en:{raw}")
            );
        }
    }

    #[test]
    fn a_wave_dash_belongs_to_the_word_before_it() {
        for (raw, expected, shown) in [
            ("sugoi~", "ja:sugoi~", "すごい～"),
            ("arigatou~!!", "ja:arigatou~!!", "ありがとう～！！"),
            ("un~", "ja:un~", "うん～"),
            ("n~", "ja:n~", "ん～"),
            ("e~to", "ja:e~to", "え～と"),
            ("ne~ne~", "ja:ne~ne~", "ね～ね～"),
            // `one` alone is an English word.
            ("one~chandayo", "ja:one~chandayo", "おね～ちゃんだよ"),
            ("sou~,demo", "ja:sou~,demo", "そう～、でも"),
            ("~kawaii~", "ja:~kawaii~", "～かわいい～"),
            ("githubdesu~", "en:github|ja:desu~", "githubです～"),
            ("sugoi~www", "ja:sugoi~|en:www", "すごい～www"),
            // English keeps the key as typed.
            ("hello~", "en:hello~", "hello~"),
            ("game~time", "en:game~time", "game~time"),
            ("game~,desu", "en:game~,|ja:desu", "game~,です"),
            ("nice~desu", "en:nice~|ja:desu", "nice~です"),
            ("Tokyo~", "en:Tokyo~", "Tokyo~"),
            // It may also follow a number.
            ("3ji~", "ja:3ji~", "3じ～"),
            ("3ji~4ji", "ja:3ji~4ji", "3じ～4じ"),
            ("ashita~3ji", "ja:ashita~3ji", "あした～3じ"),
            ("3~4nin", "ja:3~4nin", "3～4にん"),
            ("10%~20%gurai", "ja:10%~20%gurai", "10%～20%ぐらい"),
            ("10:00~11:30ni", "ja:10:00~11:30ni", "10:00～11:30に"),
        ] {
            let d = final_of(raw, None);
            assert_eq!(summary(&d), expected, "{raw}");
            let text: String = d
                .runs
                .iter()
                .map(|r| display_text(r, Stage::Final))
                .collect();
            assert_eq!(text, shown, "{raw}");
        }
        // Paths, revisions, and ranges without a counter stay as typed.
        for raw in [
            "~",
            "~/",
            "~/notes",
            "~/nihon",
            "a/~neko",
            "https://example.com/~neko",
            "10~20",
            "~10",
            "10:00~",
            "HEAD~1",
            "main~2",
            "1234abe~1",
            "ashita~3",
            "3ji~4",
            "1~n",
            "100%~sure",
        ] {
            assert_eq!(
                final_of(raw, None).language,
                TokenLanguage::English,
                "{raw}"
            );
        }
        assert_eq!(
            final_of("~", Some(Language::Japanese)).language,
            TokenLanguage::Japanese
        );
        // `so`, `go`, and `me` follow the previous word only on their own.
        let after_english = Some(Language::English);
        for raw in ["so~desune", "go~men", "me~ccha", "hai,so~desune"] {
            let d = final_of(raw, after_english);
            assert_eq!(d.language, TokenLanguage::Japanese, "{raw}");
        }
        for raw in ["so~", "no~problem"] {
            let d = final_of(raw, after_english);
            assert_eq!(d.language, TokenLanguage::English, "{raw}");
        }
        // The word is Japanese at every key, also in the middle of `to`.
        for raw in ["e~", "e~t", "e~to", "3~4n"] {
            let d = classify(raw, &Context::new(Stage::Typing));
            assert_eq!(d.language, TokenLanguage::Japanese, "{raw}");
        }
        assert_eq!(learning_key("sugoi~!"), "sugoi");
    }

    #[test]
    fn mixed_preview_reads_the_letters_around_numbers() {
        for (raw, expected) in [
            ("ok,3ji", "ok,3じ"),
            ("ok,ashita9jini,ikou", "ok,あした9じに、いこう"),
            ("ok,1,000en", "ok,1,000えん"),
            ("ok,1.5jikan.", "ok,1.5じかん。"),
            ("ok,10:30kara11:30made", "ok,10:30から11:30まで"),
            ("ok,80%kara90%made", "ok,80%から90%まで"),
        ] {
            let shown: String = final_of(raw, None)
                .runs
                .iter()
                .map(|r| display_text(r, Stage::Final))
                .collect();
            assert_eq!(shown, expected, "{raw}");
        }
    }

    #[test]
    fn names_and_terms_with_digits_stay_english() {
        for raw in [
            "user123",
            "mario64",
            "1on1",
            "e2e",
            "i18n",
            "one2one",
            "e-2-e",
            "one-2-one",
            "5a3e",
            "10-",
            "090-",
            "1,000-",
            "ch3de",
            "1h30de",
            "quest3",
            "iphone16e",
            "test1a",
            "room101a",
            "unity3d",
            "mp3wo",
            "takeshi1",
            "yamamoto12",
            "arigatou1",
            "arigatou1x",
            "konnichiha1",
            "ruby3",
            "saas2",
            "zeus1",
            "nekobot1",
            "sakuracat1",
            "no1",
            "test-server1",
            "test-server1de",
            "oculus-quest3",
            "friend-only2",
            "quest3-only",
            "quest3-mini",
            "quest3-desu",
            "quest3-desukedo",
            "server1-hokkaido",
            "user1@hokkaido",
            "issue1#arigatou",
            "fooBar3de",
            "iPhone16wo",
            "quest3:8080",
            "quest3.txt",
            "quest3_de",
            "quest3to2",
            "ashita9j",
            "Ashita9jini",
            "ato1,00en",
            "kana2.de",
            "kana2@example.com",
        ] {
            assert_eq!(
                final_of(raw, None).language,
                TokenLanguage::English,
                "{raw}"
            );
        }
        assert_eq!(
            final_of("user123", None).reason,
            Reason::Syntax(Syntax::Identifier)
        );
        assert_eq!(
            final_of("quest3", None).reason,
            Reason::Syntax(Syntax::Identifier)
        );
        assert_eq!(
            final_of("iphone16e", None).reason,
            Reason::Syntax(Syntax::Identifier)
        );
    }

    #[test]
    fn numbered_english_words_split_before_japanese() {
        let cases = [
            ("quest3de", "en:quest3|ja:de"),
            ("quest2no", "en:quest2|ja:no"),
            ("windows11ni", "en:windows11|ja:ni"),
            ("iphone16wo", "en:iphone16|ja:wo"),
            ("unity6de", "en:unity6|ja:de"),
            ("switch2wo", "en:switch2|ja:wo"),
            ("base64de", "en:base64|ja:de"),
            ("Quest3de", "en:Quest3|ja:de"),
            ("VRChat2de", "en:VRChat2|ja:de"),
            ("kyouhaquest3de", "ja:kyouha|en:quest3|ja:de"),
            ("orequest3de", "ja:ore|en:quest3|ja:de"),
            ("ok,quest3de", "en:ok,quest3|ja:de"),
            ("quest3de,asobu", "en:quest3|ja:de,asobu"),
            ("quest3de,3ji", "en:quest3|ja:de,3ji"),
            ("windows11niupdate", "en:windows11|ja:ni|en:update"),
            ("quest3dequest2no", "en:quest3|ja:de|en:quest2|ja:no"),
            ("quest3de.", "en:quest3|ja:de."),
            ("quest3toasobu", "en:quest3|ja:toasobu"),
        ];
        for (raw, expected) in cases {
            assert_eq!(summary(&final_of(raw, None)), expected, "{raw}");
        }
        // Ambiguous words before digits stay Japanese when all letters read as romaji.
        assert_eq!(final_of("no1de", None).language, TokenLanguage::Japanese);
        assert_eq!(final_of("go2de", None).language, TokenLanguage::Japanese);

        // While typing, one trailing letter stays English (`quest3d`), and two
        // letters switch to mixed (`quest3de`).
        let typing = Context::new(Stage::Typing);
        assert_eq!(summary(&classify("quest3", &typing)), "en:quest3");
        assert_eq!(summary(&classify("quest3d", &typing)), "en:quest3d");
        assert_eq!(summary(&classify("quest3de", &typing)), "en:quest3|ja:de");
        assert_eq!(summary(&classify("quest3-", &typing)), "en:quest3-");

        // User-learned English words with digits also split before Japanese.
        struct LearnedMp;
        impl Preferences for LearnedMp {
            fn preference(&self, _: &str) -> Option<Language> {
                None
            }
            fn is_english_word(&self, w: &str) -> bool {
                w == "mp"
            }
        }
        let learned = Context::new(Stage::Final).with_preferences(&LearnedMp);
        assert_eq!(summary(&classify("mp3wo", &learned)), "en:mp3|ja:wo");
        assert_eq!(summary(&classify("mp3", &learned)), "en:mp3");
    }

    #[test]
    fn curly_quotes_are_ignored_only_at_word_edges() {
        for raw in ["“wakatta”", "‘wakatta’"] {
            assert_eq!(learning_key(raw), "wakatta");
            let decision = final_of(raw, None);
            assert_eq!(decision.language, TokenLanguage::Japanese);
            assert_eq!(decision.runs[0].text, raw);
        }
        assert_eq!(learning_key("“don’t”"), "don’t");
    }

    #[test]
    fn japanese_brackets_stay_out_of_learning_keys_and_language_detection() {
        assert_eq!(final_of("【wakatta】", None).runs[0].text, "【wakatta】");
        assert_eq!(learning_key("【VRChat】"), "VRChat");
        assert_eq!(learning_key("【】"), "");
        assert_eq!(learning_key("a【b】c"), "a【b】c");
        assert_eq!(
            final_of("【wakatta】", None).language,
            TokenLanguage::Japanese
        );
        assert_eq!(final_of("【hello】", None).language, TokenLanguage::English);
    }

    #[test]
    fn punctuation_follows_the_previous_word() {
        assert_eq!(
            final_of(".", Some(Language::Japanese)).language,
            TokenLanguage::Japanese
        );
        assert_eq!(
            final_of("!", Some(Language::English)).language,
            TokenLanguage::English
        );
        assert_eq!(final_of("?", None).language, TokenLanguage::English);
        assert_eq!(final_of("wakatta.", None).language, TokenLanguage::Japanese);
        assert_eq!(final_of("hello!", None).language, TokenLanguage::English);
    }

    #[test]
    fn typing_stage_allows_pending_letters() {
        let typing = Context::new(Stage::Typing);
        assert_eq!(classify("kak", &typing).language, TokenLanguage::Japanese);
        assert_eq!(final_of("kak", None).language, TokenLanguage::English);
    }

    #[test]
    fn typing_tch_keeps_the_japanese_reading_until_completion() {
        let typing = Context::new(Stage::Typing);
        for raw in ["yat", "yatc", "yatch", "yatcha", "yatchatta"] {
            assert_eq!(
                classify(raw, &typing).language,
                TokenLanguage::Japanese,
                "{raw}"
            );
        }
        assert_eq!(final_of("yatc", None).language, TokenLanguage::English);
        assert_eq!(final_of("match", None).language, TokenLanguage::English);
    }

    #[test]
    fn learned_choice_wins_over_segmentation() {
        struct Learned;
        impl Preferences for Learned {
            fn preference(&self, token: &str) -> Option<Language> {
                if token == "5min" {
                    return Some(Language::Japanese);
                }
                matches!(token, "kein" | "ima3ji" | "me2you").then_some(Language::English)
            }
            fn is_english_word(&self, w: &str) -> bool {
                matches!(w, "kein" | "trimasel" | "en")
            }
        }
        let ctx = Context::new(Stage::Final).with_preferences(&Learned);
        for (raw, key) in [
            ("'kein'", "kein"),
            ("('kein')!", "kein"),
            ("'kan''", "kan'"),
            ("kan'", "kan'"),
        ] {
            assert_eq!(learning_key(raw), key);
        }
        assert_eq!(classify("'kein'", &ctx).reason, Reason::Learned);
        let d = classify("kein", &ctx);
        assert_eq!(
            (d.language, d.reason),
            (TokenLanguage::English, Reason::Learned)
        );
        // Learned English words split tokens that do not read as romaji...
        assert_eq!(summary(&classify("trimaselde", &ctx)), "en:trimasel|ja:de");
        // ...but never tokens that do.
        assert_eq!(classify("keinde", &ctx).language, TokenLanguage::Japanese);
        // A percentage has no counter that a learned word could take over.
        assert_eq!(classify("50%en", &ctx).language, TokenLanguage::English);
        // Numbers do not weaken the learned choice or the learned word...
        assert_eq!(classify("ima3ji", &ctx).reason, Reason::Learned);
        assert_eq!(summary(&classify("kein3de", &ctx)), "en:kein3|ja:de");
        assert_eq!(classify("kein2kein", &ctx).language, TokenLanguage::English);
        assert_eq!(
            summary(&classify("hai,me2you,3ji", &ctx)),
            "ja:hai,|en:me2you,|ja:3ji"
        );
        assert_eq!(summary(&classify("kein~<3", &ctx)), "en:kein~<3");
        assert_eq!(summary(&classify("5min", &ctx)), "ja:5min");
        assert_eq!(summary(&classify("ok,5min", &ctx)), "en:ok,|ja:5min");
        // ...and a learned word does not take over a counter.
        assert_eq!(classify("100en", &ctx).language, TokenLanguage::Japanese);
    }

    #[test]
    fn mixed_preview_keeps_japanese_punctuation_between_kana_runs() {
        for mark in ['、', '。', '！', '？'] {
            let d = final_of(&format!("githubno{mark}kyouha"), None);
            let shown: String = d
                .runs
                .iter()
                .map(|r| display_text(r, Stage::Final))
                .collect();
            assert_eq!(shown, format!("githubの{mark}きょうは"));
        }
        let run = Run {
            text: "kan、ky".into(),
            language: Language::Japanese,
        };
        assert_eq!(display_text(&run, Stage::Typing), "かん、ky");
    }

    #[test]
    fn mixed_preview_preserves_wrappers_around_kana() {
        for (raw, expected) in [
            ("「githubno」", "「githubの」"),
            ("(githubno!)", "(githubの！)"),
            ("『githubkan'i』", "『githubかんい』"),
        ] {
            for stage in [Stage::Typing, Stage::Final] {
                let d = classify(raw, &Context::new(stage));
                assert_eq!(d.language, TokenLanguage::Mixed, "{raw}");
                let shown: String = d.runs.iter().map(|r| display_text(r, stage)).collect();
                assert_eq!(shown, expected, "{raw}");
            }
        }
    }

    #[test]
    fn mixed_runs_display_as_kana_and_ascii() {
        let d = final_of("githubno", None);
        let shown: String = d
            .runs
            .iter()
            .map(|r| display_text(r, Stage::Final))
            .collect();
        assert_eq!(shown, "githubの");
        let run = Run {
            text: "sou,demo".into(),
            language: Language::Japanese,
        };
        assert_eq!(display_text(&run, Stage::Final), "そう、でも");
    }

    #[test]
    fn mixed_preview_keeps_kana_before_pending_letters_and_punctuation() {
        let typing = Context::new(Stage::Typing);
        for (raw, expected) in [
            ("kyouhagithubsorekak!", "きょうはgithubそれかk！"),
            ("kyouhagithubsorekak.", "きょうはgithubそれかk。"),
            ("kyouhagithubsorekak?", "きょうはgithubそれかk？"),
            ("kyouhagithubsorekak,", "きょうはgithubそれかk、"),
            ("kyouhagithubsorekak~", "きょうはgithubそれかk～"),
            ("kyouhagithubsorekk!", "きょうはgithubそれっk！"),
            ("kyouhagithubsoreky!", "きょうはgithubそれky！"),
            ("kyouhagithubsoretc!", "きょうはgithubそれtc！"),
            ("kyouhagithubharow!", "きょうはgithubはろw！"),
            ("kyouhagithubharowi!", "きょうはgithubはろうぃ！"),
            ("ok,3jik!", "ok,3じk！"),
            ("kyouhagithubsorekak)", "きょうはgithubそれかk)"),
            ("kyouhagithubsorekak」", "きょうはgithubそれかk」"),
            ("kyouhagithubsorekak!）", "きょうはgithubそれかk！）"),
            ("「githubsorekak」", "「githubそれかk」"),
            // A trailing `n` before punctuation still turns into `ん`.
            ("kyouhagithubsoren!", "きょうはgithubそれん！"),
            ("kyouhagithubsoren)", "きょうはgithubそれん)"),
            ("kyouhagithubsorekak", "きょうはgithubそれかk"),
        ] {
            let d = classify(raw, &typing);
            assert_eq!(d.language, TokenLanguage::Mixed, "{raw}");
            for stage in [Stage::Typing, Stage::Final] {
                let shown: String = d.runs.iter().map(|r| display_text(r, stage)).collect();
                assert_eq!(shown, expected, "{raw} ({stage:?})");
            }
        }
        // Without trailing punctuation, `n` stays pending while typing and
        // becomes `ん` at `Stage::Final`.
        let d = classify("kyouhagithubsoren", &typing);
        assert_eq!(d.language, TokenLanguage::Mixed);
        let typing_text: String = d
            .runs
            .iter()
            .map(|r| display_text(r, Stage::Typing))
            .collect();
        let final_text: String = d
            .runs
            .iter()
            .map(|r| display_text(r, Stage::Final))
            .collect();
        assert_eq!(typing_text, "きょうはgithubそれn");
        assert_eq!(final_text, "きょうはgithubそれん");
    }
}
