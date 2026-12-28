//! A clean-room romaji reader that decides whether a key sequence reads as
//! natural Japanese.
//!
//! The conversion engine has its own, much larger romaji table. This reader
//! only answers one question for the language decision: "would a Japanese
//! user type these letters to write Japanese?" It therefore accepts the
//! spellings used in everyday typing (Hepburn, Kunrei, and the usual
//! word-processor spellings such as `shi`, `tsu`, `nn`, and doubled
//! consonants) and leaves out spellings that exist only to reach rare or
//! small kana (`la`, `xtu`, `kwa`, `ca`, `wi`, `va`, `thu`, ...). A token
//! that needs them is read as "not natural Japanese". Only `wi` has
//! exceptions: a few everyday loanwords ([`WI_WORDS`]).

/// Syllables that read as natural Japanese, with their hiragana. The kana
/// is used only to show Japanese runs inside a mixed token; the engine
/// still produces the real reading.
const SYLLABLES: &[(&str, &str)] = &[
    ("a", "あ"),
    ("i", "い"),
    ("u", "う"),
    ("e", "え"),
    ("o", "お"),
    ("ka", "か"),
    ("ki", "き"),
    ("ku", "く"),
    ("ke", "け"),
    ("ko", "こ"),
    ("kya", "きゃ"),
    ("kyu", "きゅ"),
    ("kyo", "きょ"),
    ("sa", "さ"),
    ("si", "し"),
    ("shi", "し"),
    ("su", "す"),
    ("se", "せ"),
    ("so", "そ"),
    ("sha", "しゃ"),
    ("shu", "しゅ"),
    ("she", "しぇ"),
    ("sho", "しょ"),
    ("sya", "しゃ"),
    ("syu", "しゅ"),
    ("syo", "しょ"),
    ("ta", "た"),
    ("ti", "ち"),
    ("chi", "ち"),
    ("tu", "つ"),
    ("tsu", "つ"),
    ("te", "て"),
    ("to", "と"),
    ("cha", "ちゃ"),
    ("chu", "ちゅ"),
    ("che", "ちぇ"),
    ("cho", "ちょ"),
    ("tya", "ちゃ"),
    ("tyu", "ちゅ"),
    ("tyo", "ちょ"),
    ("thi", "てぃ"),
    ("dhi", "でぃ"),
    ("na", "な"),
    ("ni", "に"),
    ("nu", "ぬ"),
    ("ne", "ね"),
    ("no", "の"),
    ("nya", "にゃ"),
    ("nyu", "にゅ"),
    ("nyo", "にょ"),
    ("ha", "は"),
    ("hi", "ひ"),
    ("hu", "ふ"),
    ("fu", "ふ"),
    ("he", "へ"),
    ("ho", "ほ"),
    ("hya", "ひゃ"),
    ("hyu", "ひゅ"),
    ("hyo", "ひょ"),
    ("fa", "ふぁ"),
    ("fi", "ふぃ"),
    ("fe", "ふぇ"),
    ("fo", "ふぉ"),
    ("ma", "ま"),
    ("mi", "み"),
    ("mu", "む"),
    ("me", "め"),
    ("mo", "も"),
    ("mya", "みゃ"),
    ("myu", "みゅ"),
    ("myo", "みょ"),
    ("ya", "や"),
    ("yu", "ゆ"),
    ("yo", "よ"),
    ("ra", "ら"),
    ("ri", "り"),
    ("ru", "る"),
    ("re", "れ"),
    ("ro", "ろ"),
    ("rya", "りゃ"),
    ("ryu", "りゅ"),
    ("ryo", "りょ"),
    ("wa", "わ"),
    ("wo", "を"),
    ("ga", "が"),
    ("gi", "ぎ"),
    ("gu", "ぐ"),
    ("ge", "げ"),
    ("go", "ご"),
    ("gya", "ぎゃ"),
    ("gyu", "ぎゅ"),
    ("gyo", "ぎょ"),
    ("za", "ざ"),
    ("zi", "じ"),
    ("ji", "じ"),
    ("zu", "ず"),
    ("ze", "ぜ"),
    ("zo", "ぞ"),
    ("ja", "じゃ"),
    ("ju", "じゅ"),
    ("je", "じぇ"),
    ("jo", "じょ"),
    ("jya", "じゃ"),
    ("jyu", "じゅ"),
    ("jyo", "じょ"),
    ("zya", "じゃ"),
    ("zyu", "じゅ"),
    ("zyo", "じょ"),
    ("da", "だ"),
    ("di", "ぢ"),
    ("du", "づ"),
    ("de", "で"),
    ("do", "ど"),
    ("ba", "ば"),
    ("bi", "び"),
    ("bu", "ぶ"),
    ("be", "べ"),
    ("bo", "ぼ"),
    ("bya", "びゃ"),
    ("byu", "びゅ"),
    ("byo", "びょ"),
    ("pa", "ぱ"),
    ("pi", "ぴ"),
    ("pu", "ぷ"),
    ("pe", "ぺ"),
    ("po", "ぽ"),
    ("pya", "ぴゃ"),
    ("pyu", "ぴゅ"),
    ("pyo", "ぴょ"),
];

/// Consonants that form a small `っ` when doubled (`kk`, `tt`, `pp`, ...).
const SOKUON: &[char] = &['k', 's', 't', 'p', 'c', 'g', 'z', 'd', 'b', 'j', 'f', 'h'];

/// Everyday loanwords in which `wi` reads as natural Japanese, chosen by hand
/// for TRIMASEL. Longer words that contain one count too (`windouzu`).
/// A token with one of them in it is not split, so an entry must not
/// - be part of an English word or start like the end of one (`witchi` and
///   `bewitching`, `wingu` and `showing`),
/// - continue with common Japanese after its `w` or after `win` (`winta-` and
///   `newinta-netto`, `wi-ku` and `showi-kunai`, `winku` and `winkudasai`).
const WI_WORDS: &[&str] = &[
    "go-rudenwi-ku",
    "harowi-n",
    "harowin",
    "sandowicchi",
    "sandowitchi",
    "sandowitti",
    "suwi-to",
    "suwi-tsu",
    "suwi-tu",
    "wi-kuendo",
    "wi-kuri-",
    "wiggu",
    "wijetto",
    "windou",
    "winndou",
    "wirusu",
    "wisuki-",
    "wiza-do",
];

/// Whether letters still being typed may end the sequence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Completion {
    /// Every letter must already form kana (the token is finished).
    Complete,
    /// The last letters may be the start of a syllable that is still being
    /// typed (`k`, `ky`, `sh`, a trailing `n`).
    AllowPending,
}

/// How a key sequence reads as Japanese.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    /// Hiragana for the complete units, followed by the pending letters as
    /// typed.
    pub kana: String,
    /// Number of complete units (syllables, `ん`, `っ`, `ー`).
    pub morae: usize,
    /// Number of characters at the end that do not form kana yet.
    pub pending: usize,
    /// Character length of each unit in order; a pending tail is the last
    /// unit.
    pub units: Vec<usize>,
}

fn is_vowel(c: char) -> bool {
    matches!(c, 'a' | 'i' | 'u' | 'e' | 'o')
}

fn is_long_vowel_mark(c: char) -> bool {
    c == '-' || c == 'ー'
}

fn syllable(s: &[char]) -> Option<&'static str> {
    SYLLABLES
        .iter()
        .find(|(romaji, _)| romaji.len() == s.len() && romaji.chars().eq(s.iter().copied()))
        .map(|(_, kana)| *kana)
}

/// `true` when the `wi` at `at` belongs to one of [`WI_WORDS`]. While typing,
/// the end of the word may be missing, but fewer than four letters are no sign
/// of one yet (`win`, `wis`).
fn wi_is_natural(s: &[char], at: usize, completion: Completion) -> bool {
    WI_WORDS.iter().any(|word| {
        let start = word.find("wi").and_then(|before| at.checked_sub(before));
        start.is_some_and(|start| {
            let typed = &s[start..];
            let len = typed.len().min(word.len());
            let started = completion == Completion::AllowPending && len >= 4;
            (started || len == word.len())
                && word.chars().take(len).eq(typed[..len].iter().copied())
        })
    })
}

/// `true` when `s` is a proper start of some natural syllable.
fn is_syllable_start(s: &[char]) -> bool {
    SYLLABLES.iter().any(|(romaji, _)| {
        romaji.len() > s.len() && romaji.chars().take(s.len()).eq(s.iter().copied())
    })
}

#[derive(Clone, Copy, Debug)]
struct Step {
    len: usize,
    kana: &'static str,
    pending: bool,
}

/// Reads `raw` (lowercase letters, `'`, `-`, and `ー`) as natural romaji.
/// Returns `None` when it does not read as natural Japanese. Uppercase
/// letters, digits, and other symbols never read as romaji.
pub fn read(raw: &str, completion: Completion) -> Option<Reading> {
    let chars: Vec<char> = raw.chars().collect();
    let n = chars.len();
    if n == 0 {
        return None;
    }
    // best[i]: first viable step from position i to the end.
    let mut best: Vec<Option<Step>> = vec![None; n + 1];
    let mut reachable = vec![false; n + 1];
    reachable[n] = true;
    for i in (0..n).rev() {
        for step in steps(&chars, i, completion) {
            let j = i + step.len;
            if j <= n && reachable[j] && (!step.pending || j == n) {
                best[i] = Some(step);
                reachable[i] = true;
                break;
            }
        }
    }
    if !reachable[0] {
        return None;
    }
    let mut reading = Reading {
        kana: String::new(),
        morae: 0,
        pending: 0,
        units: Vec::new(),
    };
    let mut i = 0;
    while i < n {
        let step = best[i].expect("reachable positions have a step");
        reading.units.push(step.len);
        if step.pending {
            reading.pending = step.len;
            reading.kana.extend(&chars[i..i + step.len]);
        } else {
            reading.morae += 1;
            reading.kana.push_str(step.kana);
        }
        i += step.len;
    }
    Some(reading)
}

/// Candidate steps at `i`, in order of preference.
fn steps(s: &[char], i: usize, completion: Completion) -> Vec<Step> {
    let n = s.len();
    let c = s[i];
    let next = s.get(i + 1).copied();
    let mut out = Vec::new();
    if is_long_vowel_mark(c) {
        out.push(Step {
            len: 1,
            kana: "ー",
            pending: false,
        });
        return out;
    }
    if !c.is_ascii_lowercase() {
        return out;
    }
    if c == 'n' {
        match next {
            Some('\'') => out.push(Step {
                len: 2,
                kana: "ん",
                pending: false,
            }),
            Some('n') if s.get(i + 2).is_none_or(|&a| !is_vowel(a) && a != 'y') => {
                out.push(Step {
                    len: 2,
                    kana: "ん",
                    pending: false,
                });
            }
            Some(a) if a.is_ascii_lowercase() && !is_vowel(a) && a != 'y' => out.push(Step {
                len: 1,
                kana: "ん",
                pending: false,
            }),
            None if completion == Completion::Complete => out.push(Step {
                len: 1,
                kana: "ん",
                pending: false,
            }),
            _ => {}
        }
    }
    // Doubled consonant (`kk`, `tt`) and `tch` form a small `っ`.
    if SOKUON.contains(&c)
        && (next == Some(c) || (c == 't' && next == Some('c') && s.get(i + 2) == Some(&'h')))
    {
        out.push(Step {
            len: 1,
            kana: "っ",
            pending: false,
        });
    }
    for len in (1..=3).rev() {
        if i + len <= n
            && let Some(kana) = syllable(&s[i..i + len])
        {
            out.push(Step {
                len,
                kana,
                pending: false,
            });
        }
    }
    if c == 'w' && next == Some('i') && wi_is_natural(s, i, completion) {
        out.push(Step {
            len: 2,
            kana: "うぃ",
            pending: false,
        });
    }
    if completion == Completion::AllowPending {
        let rest = &s[i..];
        let doubled_start = rest.len() == 2 && SOKUON.contains(&rest[0]) && rest[0] == rest[1];
        if is_syllable_start(rest) || doubled_start || rest == ['t', 'c'] {
            out.push(Step {
                len: n - i,
                kana: "",
                pending: true,
            });
        }
    }
    out
}

/// Backspace in Japanese view removes the last syllable (such as `sha`) or
/// pending tail after the last sentence punctuation. Returns its length in
/// characters, one for trailing punctuation or unreadable text, and zero for
/// empty input.
pub fn last_unit_len(raw: &str) -> usize {
    let tail = raw
        .rsplit_once(crate::syntax::is_sentence_punctuation)
        .map_or(raw, |(_, tail)| tail);
    read(tail, Completion::AllowPending)
        .and_then(|r| r.units.last().copied())
        .unwrap_or_else(|| usize::from(!raw.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kana(raw: &str) -> Option<String> {
        read(raw, Completion::Complete).map(|r| r.kana)
    }

    #[test]
    fn everyday_spellings_read_as_japanese() {
        assert_eq!(kana("kyouha").as_deref(), Some("きょうは"));
        assert_eq!(kana("konnichiha").as_deref(), Some("こんにちは"));
        assert_eq!(kana("konnnichiha").as_deref(), Some("こんにちは"));
        assert_eq!(kana("wakatta").as_deref(), Some("わかった"));
        assert_eq!(kana("matcha").as_deref(), Some("まっちゃ"));
        assert_eq!(kana("kan'i").as_deref(), Some("かんい"));
        assert_eq!(kana("ra-men").as_deref(), Some("らーめん"));
        assert_eq!(kana("tsukue").as_deref(), Some("つくえ"));
        assert_eq!(kana("pa-thi-").as_deref(), Some("ぱーてぃー"));
        assert_eq!(kana("in").as_deref(), Some("いん"));
        assert_eq!(kana("kannna").as_deref(), Some("かんな"));
    }

    #[test]
    fn english_spellings_do_not_read_as_japanese() {
        for raw in [
            "world", "discord", "vrchat", "github", "https", "hello", "ok", "str", "ctrl", "pdf",
            "tsx", "lol", "wifi", "case", "www",
        ] {
            assert_eq!(kana(raw), None, "{raw}");
        }
    }

    #[test]
    fn wi_reads_as_japanese_only_in_listed_loanwords() {
        for (raw, expected) in [
            ("harowin", "はろうぃん"),
            ("harowi-nno", "はろうぃーんの"),
            ("sandowicchi", "さんどうぃっち"),
            ("sandowitchi", "さんどうぃっち"),
            ("sandowitti", "さんどうぃっち"),
            ("suwi-to", "すうぃーと"),
            ("suwi-tsu", "すうぃーつ"),
            ("suwi-tu", "すうぃーつ"),
            ("go-rudenwi-ku", "ごーるでんうぃーく"),
            ("wi-kuendo", "うぃーくえんど"),
            ("wi-kuri-", "うぃーくりー"),
            ("wiggu", "うぃっぐ"),
            ("wijetto", "うぃじぇっと"),
            ("windouzu", "うぃんどうず"),
            ("winndou", "うぃんどう"),
            ("wirusutowirusu", "うぃるすとうぃるす"),
            ("wisuki-", "うぃすきー"),
            ("wiza-do", "うぃざーど"),
        ] {
            assert_eq!(kana(raw).as_deref(), Some(expected), "{raw}");
        }
        for raw in [
            "wi", "win", "wind", "window", "wing", "wink", "wifi", "wiki", "kiwi", "wide", "wine",
            "harowi", "arowin", "wi-fi", "wirusuwi", "witchi", "wingu", "winku", "wi-ku",
        ] {
            assert_eq!(kana(raw), None, "{raw}");
        }

        let typing =
            |raw: &str| read(raw, Completion::AllowPending).map(|r| (r.kana, r.morae, r.pending));
        assert_eq!(typing("harow"), Some(("はろw".into(), 2, 1)));
        assert_eq!(typing("harowi"), Some(("はろうぃ".into(), 3, 0)));
        assert_eq!(typing("wiru"), Some(("うぃる".into(), 2, 0)));
        assert_eq!(typing("wisuk"), Some(("うぃすk".into(), 2, 1)));
        assert_eq!(typing("wir"), None);
        assert_eq!(typing("wif"), None);
        assert_eq!(typing("windoz"), None);
        assert_eq!(last_unit_len("harowi"), 2);
    }

    #[test]
    fn wi_words_need_only_the_listed_syllable() {
        for word in WI_WORDS {
            assert_eq!(word.matches("wi").count(), 1, "{word}");
            assert!(kana(word).is_some(), "{word}");
            // The rest of the word reads as romaji without the list.
            assert!(kana(&word.replace("wi", "wa")).is_some(), "{word}");
        }
    }

    #[test]
    fn pending_letters_are_allowed_only_while_typing() {
        assert_eq!(read("kak", Completion::Complete), None);
        let r = read("kak", Completion::AllowPending).unwrap();
        assert_eq!(r.kana, "かk");
        assert_eq!((r.morae, r.pending), (1, 1));
        let r = read("kitt", Completion::AllowPending).unwrap();
        assert_eq!(r.kana, "きっt");
        assert_eq!(read("yatc", Completion::Complete), None);
        let r = read("yatc", Completion::AllowPending).unwrap();
        assert_eq!(r.kana, "やtc");
        assert_eq!((r.morae, r.pending), (1, 2));
        let r = read("kan", Completion::AllowPending).unwrap();
        assert_eq!((r.morae, r.pending), (1, 1));
        assert_eq!(read("kan", Completion::Complete).unwrap().kana, "かん");
    }

    #[test]
    fn uppercase_and_digits_never_read_as_romaji() {
        assert_eq!(kana("Tokyo"), None);
        assert_eq!(kana("ka1"), None);
    }

    #[test]
    fn last_unit_follows_syllables() {
        for mark in ['.', ',', '!', '?', '。', '、', '！', '？'] {
            assert_eq!(last_unit_len(&format!("sou{mark}kisha")), 3);
            assert_eq!(last_unit_len(&format!("sou{mark}ky")), 2);
            assert_eq!(last_unit_len(&format!("sou{mark}")), 1);
        }
        assert_eq!(last_unit_len("kisha"), 3);
        assert_eq!(last_unit_len("kak"), 1);
        assert_eq!(last_unit_len("kyouha"), 2);
        assert_eq!(last_unit_len("xyz"), 1);
        assert_eq!(last_unit_len(""), 0);
    }
}
