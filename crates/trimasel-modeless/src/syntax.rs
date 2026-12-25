//! Syntactic ASCII signals: URLs, e-mail addresses, paths, mentions, tags,
//! identifiers, version strings, and number blocks.

/// A syntax pattern that marks a token as ASCII.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Syntax {
    /// `https://...`, `www.example.com`, `example.co.jp/path`.
    Url,
    /// `name@example.com`.
    Email,
    /// `C:\Users`, `/usr/bin`, `./file`, `~/notes`.
    Path,
    /// `@name`.
    Mention,
    /// `#tag`.
    Tag,
    /// `snake_case`, `camelCase`, letters followed by digits (`user123`), or
    /// letters joined by programming symbols (`a=b`, `x+y`).
    Identifier,
    /// `v1.2`, `1.2.3`.
    Version,
    /// Digits with number punctuation only (`123`, `1,000`, `10:30`,
    /// `50%`).
    Number,
    /// English contraction (`let's`, `don't`).
    Contraction,
}

/// Top-level domains that mark `label.label` as a host name. Kept short on
/// purpose: Japanese sentences typed without spaces (`hai.sorede`) must not
/// look like host names.
const TLDS: &[&str] = &[
    "com", "net", "org", "io", "jp", "dev", "app", "gg", "tv", "info", "edu", "gov", "uk", "us",
    "de", "fr", "kr", "tw", "cn", "ai", "xyz", "moe",
];

/// Punctuation that may surround a word (`"hello,"`, `(ok)`) without being
/// part of it.
pub fn is_edge_punctuation(c: char) -> bool {
    matches!(
        c,
        '.' | ','
            | '!'
            | '?'
            | ';'
            | ':'
            | '('
            | ')'
            | '['
            | ']'
            | '{'
            | '}'
            | '"'
            | '\''
            | '‘'
            | '’'
            | '“'
            | '”'
            | '。'
            | '、'
            | '！'
            | '？'
            | '「'
            | '」'
            | '『'
            | '』'
            | '【'
            | '】'
            | '（'
            | '）'
            | '~'
            | '〜'
            | '～'
    )
}

/// Sentence punctuation that may also appear inside a Japanese composition
/// typed without spaces (`sou,demo` -> `そう、でも`). The wave dash counts as
/// such, because it can follow any syllable (`e~to` -> `え～と`).
pub fn is_sentence_punctuation(c: char) -> bool {
    matches!(c, '.' | ',' | '!' | '?' | '~' | '。' | '、' | '！' | '？')
}

/// Removes edge punctuation, returning `(leading, core, trailing)`.
pub fn trim_edges(token: &str) -> (&str, &str, &str) {
    let start = token
        .char_indices()
        .find(|&(_, c)| !is_edge_punctuation(c))
        .map_or(token.len(), |(i, _)| i);
    let end = token
        .char_indices()
        .rev()
        .find(|&(_, c)| !is_edge_punctuation(c))
        .map_or(start, |(i, c)| i + c.len_utf8());
    let end = end.max(start);
    let has_unpaired_final_n_apostrophe = token[start..end].ends_with('n')
        && token[end..].starts_with('\'')
        && token[end..].matches('\'').count() > token[..start].matches('\'').count();
    let end = if has_unpaired_final_n_apostrophe {
        end + 1
    } else {
        end
    };
    (&token[..start], &token[start..end], &token[end..])
}

fn is_host_label(label: &str) -> bool {
    !label.is_empty()
        && label
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn looks_like_host(host: &str) -> bool {
    let labels: Vec<&str> = host.split('.').collect();
    labels.len() >= 2
        && labels.iter().all(|l| is_host_label(l))
        && TLDS.contains(&labels[labels.len() - 1].to_ascii_lowercase().as_str())
}

fn is_number_block(core: &str) -> bool {
    core.bytes().any(|b| b.is_ascii_digit())
        && core.bytes().all(|b| {
            b.is_ascii_digit() || matches!(b, b'.' | b',' | b':' | b'/' | b'%' | b'+' | b'-')
        })
}

fn is_version(core: &str) -> bool {
    let body = core
        .strip_prefix('v')
        .or_else(|| core.strip_prefix('V'))
        .unwrap_or(core);
    let parts: Vec<&str> = body.split('.').collect();
    let prefixed = body.len() < core.len();
    let numeric = parts
        .iter()
        .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    // `1.5` is a number; `1.2.3` and `v1.2` are versions.
    numeric && (parts.len() >= 3 || prefixed)
}

fn is_contraction(core: &str) -> bool {
    let chars: Vec<char> = core.chars().collect();
    chars.windows(3).any(|w| {
        matches!(w[1], '\'' | '\u{2019}')
            && w[0].is_ascii_alphabetic()
            && w[2].is_ascii_alphabetic()
            // `n'a` and `n'ya` are romaji (`んあ`, `んや`).
            && !(w[0].eq_ignore_ascii_case(&'n') && matches!(w[2].to_ascii_lowercase(), 'a' | 'i' | 'u' | 'e' | 'o' | 'y'))
    })
}

/// Programming or markup symbols that never occur inside romaji.
fn is_code_symbol(c: char) -> bool {
    matches!(
        c,
        '_' | '='
            | '&'
            | '+'
            | '*'
            | '<'
            | '>'
            | '|'
            | '^'
            | '$'
            | ';'
            | '"'
            | '`'
            | '{'
            | '}'
            | '['
            | ']'
            | '%'
    )
}

/// `true` when `chars` ends with a number that no name leads into, so a `:`
/// after it belongs to a time or a ratio (`hai,10:30`, `10:30-11:30`,
/// `wakatta(10:30)`) and not to a port (`sakura-1:8080`), and a `%` is a
/// percent sign (`hai,50%`, `wakatta(50%)`). Square and curly brackets stay
/// code symbols (`is_code_symbol`).
fn ends_with_number(chars: &[char]) -> bool {
    chars
        .iter()
        .rfind(|c| !c.is_ascii_digit() && !matches!(c, ':' | '-' | '%'))
        .is_none_or(|&c| is_sentence_punctuation(c) || matches!(c, '(' | '（' | '「' | '『' | '【'))
}

/// `true` when `core` looks like an identifier solely because digits follow
/// letters and at least one letter follows a digit (`quest3de`, `ok,quest3de`),
/// with no `camelCase`, hyphens, `.`, `~`, or other symbols (only `,`, `!`,
/// `?`, `、`, `。`, `！`, `？` may separate pieces).
pub(crate) fn is_plain_alnum_identifier(core: &str) -> bool {
    let chars: Vec<char> = core.chars().collect();
    let has_letter_then_digit = chars
        .windows(2)
        .any(|w| w[0].is_ascii_alphabetic() && w[1].is_ascii_digit());
    let has_letter_after_digit = chars
        .windows(2)
        .any(|w| w[0].is_ascii_digit() && w[1].is_ascii_alphabetic());
    let only_alnum_or_sep = chars.iter().all(|&c| {
        c.is_ascii_alphanumeric() || matches!(c, ',' | '!' | '?' | '、' | '。' | '！' | '？')
    });
    let camel = chars
        .windows(2)
        .any(|w| w[0].is_ascii_lowercase() && w[1].is_ascii_uppercase());
    has_letter_then_digit && has_letter_after_digit && only_alnum_or_sep && !camel
}

/// Detects a syntax pattern in `core` (a token without edge punctuation).
pub fn detect(core: &str) -> Option<Syntax> {
    if core.is_empty() {
        return None;
    }
    if core.contains("://") || core.to_ascii_lowercase().starts_with("www.") {
        return Some(Syntax::Url);
    }
    if is_number_block(core) {
        return Some(if is_version(core) {
            Syntax::Version
        } else {
            Syntax::Number
        });
    }
    if is_version(core) {
        return Some(Syntax::Version);
    }
    if let Some(rest) = core.strip_prefix('@') {
        if !rest.is_empty() && !rest.contains('@') {
            return Some(Syntax::Mention);
        }
    } else if let Some((local, domain)) = core.split_once('@')
        && !local.is_empty()
        && domain.contains('.')
    {
        return Some(Syntax::Email);
    }
    if core.chars().count() > 1 && (core.starts_with('#') || core.starts_with('＃')) {
        return Some(Syntax::Tag);
    }
    let host = core.split(['/', ':', '?', '#']).next().unwrap_or(core);
    if looks_like_host(host) {
        return Some(Syntax::Url);
    }
    if core.contains('/') || core.contains('\\') {
        return Some(Syntax::Path);
    }
    if is_contraction(core) {
        return Some(Syntax::Contraction);
    }
    let chars: Vec<char> = core.chars().collect();
    let camel = chars
        .windows(2)
        .any(|w| w[0].is_ascii_lowercase() && w[1].is_ascii_uppercase());
    let letters_then_digits = chars
        .windows(2)
        .any(|w| w[0].is_ascii_alphabetic() && w[1].is_ascii_digit());
    let percent = |i: usize| {
        chars[i] == '%'
            && chars[..i].last().is_some_and(char::is_ascii_digit)
            && ends_with_number(&chars[..i])
    };
    let code = (0..chars.len()).any(|i| is_code_symbol(chars[i]) && !percent(i))
        || chars.windows(3).enumerate().any(|(i, w)| {
            w[1] == ':'
                && w[0].is_ascii_alphanumeric()
                && w[2].is_ascii_alphanumeric()
                && !(w[2].is_ascii_digit() && ends_with_number(&chars[..=i]))
        })
        || chars
            .windows(3)
            .any(|w| w[1] == '.' && w[0].is_ascii_digit() && w[2].is_ascii_alphabetic())
        // `HEAD~1`, `10~20`; elsewhere a `~` is punctuation.
        || chars
            .windows(2)
            .any(|w| w[0] == '~' && w[1].is_ascii_digit());
    if camel || letters_then_digits || code {
        return Some(Syntax::Identifier);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_patterns() {
        let cases = [
            ("https://github.com/kein5", Some(Syntax::Url)),
            ("www.example.com", Some(Syntax::Url)),
            ("example.co.jp/path", Some(Syntax::Url)),
            ("github.com", Some(Syntax::Url)),
            ("example.com?q=1", Some(Syntax::Url)),
            ("example.jp#kana", Some(Syntax::Url)),
            ("hai.sorede?demo", None),
            ("name@example.com", Some(Syntax::Email)),
            ("@kein", Some(Syntax::Mention)),
            ("#vrchat", Some(Syntax::Tag)),
            ("C:\\Users", Some(Syntax::Path)),
            ("/usr/bin", Some(Syntax::Path)),
            ("~/notes", Some(Syntax::Path)),
            ("HEAD~1", Some(Syntax::Identifier)),
            ("10~20", Some(Syntax::Identifier)),
            ("e~to", None),
            ("foo_bar", Some(Syntax::Identifier)),
            ("fooBar", Some(Syntax::Identifier)),
            ("3.txt", Some(Syntax::Identifier)),
            ("3.TXT", Some(Syntax::Identifier)),
            ("hai.3ji", None),
            ("hai.Sorede", None),
            ("VR.chat", None),
            ("user123", Some(Syntax::Identifier)),
            ("a=b", Some(Syntax::Identifier)),
            ("v1.2", Some(Syntax::Version)),
            ("1.2.3", Some(Syntax::Version)),
            ("v2", Some(Syntax::Version)),
            ("123", Some(Syntax::Number)),
            ("1.5", Some(Syntax::Number)),
            ("1,000", Some(Syntax::Number)),
            ("10:30", Some(Syntax::Number)),
            ("50%", Some(Syntax::Number)),
            ("let's", Some(Syntax::Contraction)),
            ("don't", Some(Syntax::Contraction)),
            ("kan'i", None),
            ("let’s", Some(Syntax::Contraction)),
            ("don’t", Some(Syntax::Contraction)),
            ("kan’i", None),
            ("n’ya", None),
            ("hai.sorede", None),
            ("sou,demo", None),
            ("kyouha", None),
            ("3ji", None),
            ("hai,10:30", None),
            ("hai,10:30-11:30", None),
            ("hai,50%", None),
            ("hai,50%-60%", None),
            ("wakatta(50%", None),
            ("wakatta(50%-60%", None),
            ("wakatta(10:30", None),
            ("wakatta(10:30-11:30", None),
            ("wakatta(16:9", None),
            ("wakatta（50%", None),
            ("wakatta「10:30", None),
            ("wakatta『10:30", None),
            ("wakatta【50%", None),
            ("wakatta(50%%", Some(Syntax::Identifier)),
            ("wakatta(foo-50%", Some(Syntax::Identifier)),
            ("wakatta(sakura-1:8080", Some(Syntax::Identifier)),
            ("wakatta(a:10", Some(Syntax::Identifier)),
            ("wakatta(10:ji", Some(Syntax::Identifier)),
            ("wakatta(50)50%", Some(Syntax::Identifier)),
            ("wakatta(50)10:30", Some(Syntax::Identifier)),
            ("wakatta[50%", Some(Syntax::Identifier)),
            ("wakatta{10:30", Some(Syntax::Identifier)),
            ("50%off", None),
            ("50%%off", Some(Syntax::Identifier)),
            ("sakura-1%", Some(Syntax::Identifier)),
            ("a%b", Some(Syntax::Identifier)),
            ("sakura-1:8080", Some(Syntax::Identifier)),
            ("main:10", Some(Syntax::Identifier)),
            ("10:ji", Some(Syntax::Identifier)),
            ("ra-men", None),
        ];
        for (input, expected) in cases {
            assert_eq!(detect(input), expected, "{input}");
        }
    }

    #[test]
    fn trims_edge_punctuation() {
        assert_eq!(trim_edges("(hello!)"), ("(", "hello", "!)"));
        assert_eq!(trim_edges("..."), ("...", "", ""));
        assert_eq!(trim_edges("kan'"), ("", "kan'", ""));
        assert_eq!(trim_edges("wakatta。"), ("", "wakatta", "。"));
        assert_eq!(trim_edges("~sou~!"), ("~", "sou", "~!"));
        assert_eq!(trim_edges("すごい〜"), ("", "すごい", "〜"));
        assert_eq!(trim_edges("すごい～"), ("", "すごい", "～"));
    }

    #[test]
    fn plain_alnum_identifiers_require_alnum_and_trailing_letters() {
        for raw in ["quest3de", "ok,quest3de", "VRChat2de", "quest3de!asobu"] {
            assert!(is_plain_alnum_identifier(raw), "{raw}");
        }
        for raw in [
            "3ji",
            "quest3",
            "user123",
            "ruby3",
            "v2",
            "v1.2",
            "neko.mp3",
            "quest3.txt",
            "HEAD~1",
            "fooBar3de",
            "foo_bar1de",
            "quest3_de",
            "quest3:8080",
            "test-server1",
            "test-server1de",
            "quest3-desukedo",
            "user1@hokkaido",
            "issue1#arigatou",
        ] {
            assert!(!is_plain_alnum_identifier(raw), "{raw}");
        }
    }
}
