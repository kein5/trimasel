//! Generic mode: committed text and unused keys go to the window that has
//! keyboard focus, through a platform [`TextEmitter`] (design Section 4.6).
//!
//! The emitter refuses control characters inside text, so a line break or a
//! tab in committed text is pressed as a key between the runs of text. When
//! the OS blocks the input, the part that was not typed is handed back so
//! the keyboard can keep it and show a notice.

use trimasel_conversion::{Key, KeyStroke};
use trimasel_platform::{ControlKey, EmitError, TextEmitter};

use crate::controller::{DeliveryError, OutputSink};

/// An [`OutputSink`] over a platform [`TextEmitter`].
#[derive(Debug)]
pub struct EmitterSink<E: TextEmitter> {
    emitter: E,
}

impl<E: TextEmitter> EmitterSink<E> {
    pub fn new(emitter: E) -> Self {
        Self { emitter }
    }

    pub fn emitter(&self) -> &E {
        &self.emitter
    }

    fn commit_runs(
        &mut self,
        text: &str,
        target: Option<trimasel_platform::FocusToken>,
    ) -> Result<(), DeliveryError> {
        let mut rest = text;
        while !rest.is_empty() {
            let end = rest.find(char::is_control).unwrap_or(rest.len());
            let (run, tail) = rest.split_at(end);
            let lost_focus = || DeliveryError::Blocked {
                undelivered: rest.to_owned(),
            };
            let result = match target {
                Some(t) => self.emitter.emit_text_at(t, run).ok_or_else(lost_focus)?,
                None => self.emitter.emit_text(run),
            };
            result.map_err(|e| blocked(e, run, tail))?;
            let mut chars = tail.chars();
            if tail.starts_with("\r\n") {
                chars.next();
            }
            let Some(c) = chars.next() else {
                break;
            };
            if let Some(key) = control_key(c)
                && (target.is_some_and(|t| self.focus_token() != Some(t))
                    || self.emitter.emit_control(key).is_err())
            {
                return Err(DeliveryError::Blocked {
                    undelivered: tail.to_owned(),
                });
            }
            rest = chars.as_str();
        }
        Ok(())
    }
}

fn control_key(c: char) -> Option<ControlKey> {
    match c {
        '\n' => Some(ControlKey::Enter),
        '\t' => Some(ControlKey::Tab),
        _ => None,
    }
}

fn blocked(error: EmitError, run: &str, tail: &str) -> DeliveryError {
    let delivered = match error {
        EmitError::Blocked {
            delivered_bytes, ..
        } => delivered_bytes,
        EmitError::ControlCharacter { .. } => 0,
    };
    // Never cut inside a character, whatever the adapter reports.
    let sent = run.floor_char_boundary(delivered);
    DeliveryError::Blocked {
        undelivered: format!("{}{tail}", &run[sent..]),
    }
}

impl<E: TextEmitter> OutputSink for EmitterSink<E> {
    fn focus_token(&self) -> Option<trimasel_platform::FocusToken> {
        self.emitter.focus_token()
    }

    fn commit_phrase(
        &mut self,
        target: trimasel_platform::FocusToken,
        text: &str,
    ) -> Option<Result<(), DeliveryError>> {
        if text.contains(char::is_control) {
            return Some(self.commit_runs(text, Some(target)));
        }
        self.emitter
            .emit_text_at(target, text)
            .map(|result| result.map_err(|e| blocked(e, text, "")))
    }

    fn commit_text(&mut self, text: &str) -> Result<(), DeliveryError> {
        self.commit_runs(text, None)
    }

    fn forward_key(&mut self, key: KeyStroke) -> Result<(), DeliveryError> {
        let control = match key.key {
            Key::Backspace => ControlKey::Backspace,
            Key::Enter => ControlKey::Enter,
            Key::Tab => ControlKey::Tab,
            Key::Left => ControlKey::Left,
            Key::Right => ControlKey::Right,
            Key::Home => ControlKey::Home,
            Key::End => ControlKey::End,
            Key::Delete => ControlKey::Delete,
            // A printable key the engine left unused is typed as it is.
            Key::Space => return self.commit_text(" "),
            Key::Char(c) => return self.commit_text(c.encode_utf8(&mut [0; 4])),
            // The keyboard has no such key; nothing to press.
            Key::Escape | Key::Up | Key::Down => return Ok(()),
        };
        self.emitter
            .emit_control(control)
            .map_err(|_| DeliveryError::Blocked {
                undelivered: String::new(),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Debug, PartialEq, Eq)]
    enum Sent {
        Text(String),
        Key(ControlKey),
    }

    /// Records what was typed. `text_budget` is how many characters the
    /// "window" still accepts; `keys_blocked` refuses control keys.
    #[derive(Debug, Default)]
    struct Fake {
        sent: Vec<Sent>,
        text_budget: Option<usize>,
        keys_blocked: bool,
    }

    impl TextEmitter for Fake {
        fn emit_text(&mut self, text: &str) -> Result<(), EmitError> {
            if let Some(i) = text.find(char::is_control) {
                return Err(EmitError::ControlCharacter {
                    ch: text[i..].chars().next().unwrap(),
                    byte_offset: i,
                });
            }
            let total = text.chars().count();
            let accepted = self.text_budget.map_or(total, |b| b.min(total));
            if let Some(b) = &mut self.text_budget {
                *b -= accepted;
            }
            let delivered_bytes = text
                .char_indices()
                .nth(accepted)
                .map_or(text.len(), |(i, _)| i);
            if accepted > 0 {
                self.sent
                    .push(Sent::Text(text[..delivered_bytes].to_owned()));
            }
            if accepted < total {
                return Err(EmitError::Blocked {
                    inserted: accepted * 2,
                    total: total * 2,
                    delivered_bytes,
                    os_code: 5,
                });
            }
            Ok(())
        }

        fn emit_control(&mut self, key: ControlKey) -> Result<(), EmitError> {
            if self.keys_blocked {
                return Err(EmitError::Blocked {
                    inserted: 0,
                    total: 2,
                    delivered_bytes: 0,
                    os_code: 5,
                });
            }
            self.sent.push(Sent::Key(key));
            Ok(())
        }
    }

    fn text(s: &str) -> Sent {
        Sent::Text(s.to_owned())
    }

    #[test]
    fn guarded_commit_keeps_only_the_suffix_after_tab_changes_focus() {
        use trimasel_platform::FocusToken;
        struct TabMovesFocus(Fake);
        impl TextEmitter for TabMovesFocus {
            fn focus_token(&self) -> Option<FocusToken> {
                Some(FocusToken(
                    if self.0.sent.contains(&Sent::Key(ControlKey::Tab)) {
                        2
                    } else {
                        1
                    },
                    1,
                ))
            }

            fn emit_text(&mut self, text: &str) -> Result<(), EmitError> {
                self.0.emit_text(text)
            }

            fn emit_control(&mut self, key: ControlKey) -> Result<(), EmitError> {
                self.0.emit_control(key)
            }
        }
        let mut sink = EmitterSink::new(TabMovesFocus(Fake::default()));
        assert_eq!(
            sink.commit_phrase(FocusToken(1, 1), "one\ttwo"),
            Some(Err(DeliveryError::Blocked {
                undelivered: "two".into(),
            }))
        );
        assert_eq!(
            sink.emitter().0.sent,
            [text("one"), Sent::Key(ControlKey::Tab)]
        );
    }

    #[test]
    fn text_is_typed_and_line_breaks_and_tabs_become_keys() {
        let mut sink = EmitterSink::new(Fake::default());
        sink.commit_text("こんにちは").unwrap();
        sink.commit_text("a\tb\r\nc\n\r").unwrap();
        sink.commit_text("").unwrap();
        assert_eq!(
            sink.emitter().sent,
            [
                text("こんにちは"),
                text("a"),
                Sent::Key(ControlKey::Tab),
                text("b"),
                Sent::Key(ControlKey::Enter),
                text("c"),
                Sent::Key(ControlKey::Enter),
            ]
        );
    }

    #[test]
    fn a_blocked_window_gets_nothing_and_everything_waits() {
        let mut sink = EmitterSink::new(Fake {
            text_budget: Some(0),
            ..Fake::default()
        });
        assert_eq!(
            sink.commit_text("日本語\nです"),
            Err(DeliveryError::Blocked {
                undelivered: "日本語\nです".into()
            })
        );
        assert!(sink.emitter().sent.is_empty());
    }

    #[test]
    fn a_block_after_enter_only_retries_the_unsent_suffix() {
        let mut sink = EmitterSink::new(Fake {
            text_budget: Some(2),
            ..Fake::default()
        });
        let DeliveryError::Blocked { undelivered } =
            sink.commit_text("ab\r\n日本\t語").unwrap_err();
        assert_eq!(undelivered, "日本\t語");
        sink.emitter.text_budget = None;
        sink.commit_text(&undelivered).unwrap();
        assert_eq!(
            sink.emitter.sent,
            [
                text("ab"),
                Sent::Key(ControlKey::Enter),
                text("日本"),
                Sent::Key(ControlKey::Tab),
                text("語")
            ]
        );
    }

    #[test]
    fn a_partly_typed_commit_keeps_exactly_the_rest() {
        let mut sink = EmitterSink::new(Fake {
            text_budget: Some(2),
            ..Fake::default()
        });
        assert_eq!(
            sink.commit_text("日本語\nです"),
            Err(DeliveryError::Blocked {
                undelivered: "語\nです".into()
            })
        );
        assert_eq!(sink.emitter().sent, [text("日本")]);

        for suffix in ["\ncd", "\r\ncd"] {
            let mut sink = EmitterSink::new(Fake {
                keys_blocked: true,
                ..Fake::default()
            });
            let DeliveryError::Blocked { undelivered } =
                sink.commit_text(&format!("ab{suffix}")).unwrap_err();
            assert_eq!(undelivered, suffix);
            assert_eq!(sink.emitter().sent, [text("ab")]);

            sink.emitter.keys_blocked = false;
            sink.commit_text(&undelivered).unwrap();
            assert_eq!(
                sink.emitter().sent,
                [text("ab"), Sent::Key(ControlKey::Enter), text("cd")]
            );
        }
    }

    #[test]
    fn repeated_partial_retries_never_replay_text_or_editing_keys() {
        let mut sink = EmitterSink::new(Fake::default());
        let mut pending = String::from("日😀本\r\n語\t末尾");
        for (budget, block_keys, expected) in [
            (2, false, "本\r\n語\t末尾"),
            (1, true, "\r\n語\t末尾"),
            (1, false, "末尾"),
            (1, false, "尾"),
        ] {
            sink.emitter.text_budget = Some(budget);
            sink.emitter.keys_blocked = block_keys;
            let DeliveryError::Blocked { undelivered } = sink.commit_text(&pending).unwrap_err();
            assert_eq!(undelivered, expected);
            pending = undelivered;
        }

        sink.emitter.text_budget = None;
        sink.commit_text(&pending).unwrap();
        assert_eq!(
            sink.emitter().sent,
            [
                text("日😀"),
                text("本"),
                Sent::Key(ControlKey::Enter),
                text("語"),
                Sent::Key(ControlKey::Tab),
                text("末"),
                text("尾"),
            ]
        );
    }

    #[test]
    fn unused_keys_are_pressed_in_the_focused_window() {
        let mut sink = EmitterSink::new(Fake::default());
        for key in [
            Key::Backspace,
            Key::Enter,
            Key::Tab,
            Key::Left,
            Key::Right,
            Key::Home,
            Key::End,
            Key::Delete,
            Key::Space,
            Key::Char('x'),
            Key::Escape,
        ] {
            sink.forward_key(key.into()).unwrap();
        }
        let mut expected: Vec<Sent> = ControlKey::ALL.into_iter().map(Sent::Key).collect();
        expected.extend([text(" "), text("x")]);
        assert_eq!(sink.emitter().sent, expected);

        let mut sink = EmitterSink::new(Fake {
            text_budget: Some(0),
            keys_blocked: true,
            ..Fake::default()
        });
        let mut recording = crate::RecordingSink::new();
        *recording.mode().lock().unwrap() = crate::SinkMode::Block;
        for key in [Key::Enter, Key::Char('字'), Key::Space] {
            assert_eq!(
                recording.forward_key(key.into()),
                sink.forward_key(key.into())
            );
        }
        assert!(recording.events.lock().unwrap().is_empty());
        assert_eq!(
            sink.forward_key(Key::Enter.into()),
            Err(DeliveryError::Blocked {
                undelivered: String::new()
            })
        );
    }
}
