//! Shared code of the headless host and the test client.
//!
//! The headless host stands in for the keyboard overlay (M2): it serves the
//! local protocol and takes key input from its console or a script, so the
//! protocol and a client's thin receiver can be checked without SteamVR.

use std::time::Duration;

use trimasel_conversion::{EngineAction, Key, KeyStroke};
use trimasel_protocol::HostCommand;

/// One step of a key script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Command(HostCommand),
    Wait(Duration),
}

/// Parses a key script. Characters are typed one by one; names in braces
/// are special keys or overlay actions:
///
/// - keys: `{space}` `{enter}` `{bs}` `{del}` `{esc}` `{tab}` `{left}`
///   `{right}` `{up}` `{down}` `{home}` `{end}`
/// - actions: `{convert}` `{submit}` `{dismiss}` `{cancel}` `{clear}`
///   `{resend}` `{discard}`
/// - `{wait:MS}` pauses for `MS` milliseconds
/// - `{{` and `}}` type a literal brace
pub fn parse_script(script: &str) -> Result<Vec<Step>, String> {
    let mut steps = Vec::new();
    let mut chars = script.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                steps.push(Step::Command(HostCommand::Key('{'.into())));
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                steps.push(Step::Command(HostCommand::Key('}'.into())));
            }
            '{' => {
                let mut name = String::new();
                loop {
                    match chars.next() {
                        Some('}') => break,
                        Some(ch) => name.push(ch),
                        None => return Err(format!("unclosed {{{name}")),
                    }
                }
                steps.push(named_step(&name)?);
            }
            '}' => return Err("unmatched }".to_owned()),
            c => steps.push(Step::Command(HostCommand::Key(c.into()))),
        }
    }
    Ok(steps)
}

fn named_step(name: &str) -> Result<Step, String> {
    if let Some(ms) = name.strip_prefix("wait:") {
        let ms: u64 = ms
            .parse()
            .map_err(|_| format!("{{wait:{ms}}} needs milliseconds"))?;
        return Ok(Step::Wait(Duration::from_millis(ms)));
    }
    let key = |k: Key| Ok(Step::Command(HostCommand::Key(KeyStroke::plain(k))));
    let command = |c: HostCommand| Ok(Step::Command(c));
    match name {
        "space" => key(Key::Space),
        "enter" => key(Key::Enter),
        "bs" | "backspace" => key(Key::Backspace),
        "del" | "delete" => key(Key::Delete),
        "esc" | "escape" => key(Key::Escape),
        "tab" => key(Key::Tab),
        "left" => key(Key::Left),
        "right" => key(Key::Right),
        "up" => key(Key::Up),
        "down" => key(Key::Down),
        "home" => key(Key::Home),
        "end" => key(Key::End),
        "convert" => command(HostCommand::Action(EngineAction::Convert)),
        "submit" => command(HostCommand::Submit),
        "dismiss" => command(HostCommand::Dismiss),
        "cancel" => command(HostCommand::Cancel),
        "clear" => command(HostCommand::Clear),
        "resend" => command(HostCommand::ResendUndelivered),
        "discard" => command(HostCommand::DiscardUndelivered),
        other => Err(format!("unknown key {{{other}}}")),
    }
}

/// Command-line arguments as `--name value` pairs and bare flags.
#[derive(Debug, Default)]
pub struct Args {
    pub positional: Vec<String>,
    pairs: Vec<(String, Option<String>)>,
}

impl Args {
    /// Parses `args`; `flags` lists the options that take no value.
    pub fn parse(args: impl IntoIterator<Item = String>, flags: &[&str]) -> Result<Self, String> {
        let mut out = Self::default();
        let mut it = args.into_iter();
        while let Some(a) = it.next() {
            if let Some(name) = a.strip_prefix("--") {
                if flags.contains(&name) {
                    out.pairs.push((name.to_owned(), None));
                } else {
                    let v = it.next().ok_or_else(|| format!("--{name} needs a value"))?;
                    out.pairs.push((name.to_owned(), Some(v)));
                }
            } else {
                out.positional.push(a);
            }
        }
        Ok(out)
    }

    pub fn value(&self, name: &str) -> Option<&str> {
        self.pairs
            .iter()
            .rev()
            .find(|(n, _)| n == name)
            .and_then(|(_, v)| v.as_deref())
    }

    pub fn flag(&self, name: &str) -> bool {
        self.pairs.iter().any(|(n, v)| n == name && v.is_none())
    }

    /// Names of all options given, for unknown-option checks.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.pairs.iter().map(|(n, _)| n.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_mixes_text_keys_and_actions() {
        let steps = parse_script("ab{space}{wait:5}{submit}{{x}}").unwrap();
        assert_eq!(
            steps,
            vec![
                Step::Command(HostCommand::Key('a'.into())),
                Step::Command(HostCommand::Key('b'.into())),
                Step::Command(HostCommand::Key(Key::Space.into())),
                Step::Wait(Duration::from_millis(5)),
                Step::Command(HostCommand::Submit),
                Step::Command(HostCommand::Key('{'.into())),
                Step::Command(HostCommand::Key('x'.into())),
                Step::Command(HostCommand::Key('}'.into())),
            ]
        );
    }

    #[test]
    fn script_errors() {
        assert!(parse_script("{nope}").is_err());
        assert!(parse_script("{space").is_err());
        assert!(parse_script("}").is_err());
        assert!(parse_script("{wait:x}").is_err());
    }

    #[test]
    fn args_pairs_and_flags() {
        let a = Args::parse(
            ["demo", "--text", "x y", "--once", "--text", "z"].map(String::from),
            &["once"],
        )
        .unwrap();
        assert_eq!(a.positional, ["demo"]);
        assert_eq!(a.value("text"), Some("z"));
        assert!(a.flag("once"));
        assert!(Args::parse(["--text".to_owned()], &[]).is_err());
    }

    #[test]
    fn waits_accept_unsigned_milliseconds_without_wrapping() {
        let steps = parse_script("{wait:0}{wait:18446744073709551615}").unwrap();
        assert_eq!(
            steps,
            [
                Step::Wait(Duration::ZERO),
                Step::Wait(Duration::from_millis(u64::MAX))
            ]
        );
        for script in ["{wait:}", "{wait:-1}", "{wait:18446744073709551616}"] {
            assert!(parse_script(script).is_err(), "{script}");
        }
    }

    #[test]
    fn escaped_action_names_are_literal_and_draft_commands_are_distinct() {
        let steps = parse_script("🦀{{clear}}{resend}{discard}{clear}").unwrap();
        let mut expected: Vec<_> = "🦀{clear}"
            .chars()
            .map(|c| Step::Command(HostCommand::Key(c.into())))
            .collect();
        expected.extend(
            [
                HostCommand::ResendUndelivered,
                HostCommand::DiscardUndelivered,
                HostCommand::Clear,
            ]
            .map(Step::Command),
        );
        assert_eq!(steps, expected);
    }
}
