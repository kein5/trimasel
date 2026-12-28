//! Win32 `SendInput` keyboard events as plain data.
//!
//! Building the events and handling a short `SendInput` count live here,
//! free of Win32 types, so this code compiles and is tested on every host.
//! At run time only `windows::Win32SendInputEmitter` uses it: it copies each
//! [`KeyInput`] into an `INPUT` record and calls `SendInput`.

use crate::text::{ControlKey, EmitError};

// Values from WinUser.h. The Windows tests compare them with windows-sys.
pub(crate) const KEYEVENTF_EXTENDEDKEY: u32 = 0x0001;
pub(crate) const KEYEVENTF_KEYUP: u32 = 0x0002;
pub(crate) const KEYEVENTF_UNICODE: u32 = 0x0004;

/// One Win32 `KEYBDINPUT` record. `time` and `dwExtraInfo` are always 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct KeyInput {
    /// `wVk`: 0 for a Unicode code unit.
    pub vk: u16,
    /// `wScan`: the UTF-16 code unit, or the scan code of `vk`.
    pub scan: u16,
    /// `dwFlags`: a combination of the `KEYEVENTF_*` values above.
    pub flags: u32,
}

/// Virtual-key code and keyboard scan code of a [`ControlKey`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct VirtualKey {
    pub vk: u16,
    /// Scan code set 1 make code, without the `0xE0` prefix.
    pub scan: u16,
    /// The key sits in the navigation cluster and needs
    /// `KEYEVENTF_EXTENDEDKEY`, so applications that read scan codes do not
    /// take it for a numeric-keypad key.
    pub extended: bool,
}

pub(crate) const fn virtual_key(key: ControlKey) -> VirtualKey {
    const fn k(vk: u16, scan: u16, extended: bool) -> VirtualKey {
        VirtualKey { vk, scan, extended }
    }
    match key {
        ControlKey::Backspace => k(0x08, 0x0E, false), // VK_BACK
        ControlKey::Tab => k(0x09, 0x0F, false),       // VK_TAB
        ControlKey::Enter => k(0x0D, 0x1C, false),     // VK_RETURN (main Enter)
        ControlKey::End => k(0x23, 0x4F, true),        // VK_END
        ControlKey::Home => k(0x24, 0x47, true),       // VK_HOME
        ControlKey::Left => k(0x25, 0x4B, true),       // VK_LEFT
        ControlKey::Right => k(0x27, 0x4D, true),      // VK_RIGHT
        ControlKey::Delete => k(0x2E, 0x53, true),     // VK_DELETE
    }
}

pub(crate) fn validate_text(text: &str) -> Result<(), EmitError> {
    if let Some((byte_offset, ch)) = text.char_indices().find(|(_, c)| c.is_control()) {
        return Err(EmitError::ControlCharacter { ch, byte_offset });
    }
    Ok(())
}

/// Key-down then key-up for every UTF-16 code unit of `text`. A character
/// outside the Basic Multilingual Plane becomes its high surrogate pair
/// followed by its low surrogate pair. Refuses control characters before
/// building anything.
pub(crate) fn text_inputs(text: &str) -> Result<Vec<KeyInput>, EmitError> {
    validate_text(text)?;
    let mut inputs = Vec::with_capacity(2 * text.len());
    for unit in text.encode_utf16() {
        let down = KeyInput {
            vk: 0,
            scan: unit,
            flags: KEYEVENTF_UNICODE,
        };
        inputs.push(down);
        inputs.push(KeyInput {
            flags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
            ..down
        });
    }
    Ok(inputs)
}

/// Key-down then key-up of a control key.
pub(crate) fn control_inputs(key: ControlKey) -> [KeyInput; 2] {
    let v = virtual_key(key);
    let flags = if v.extended { KEYEVENTF_EXTENDEDKEY } else { 0 };
    let down = KeyInput {
        vk: v.vk,
        scan: v.scan,
        flags,
    };
    [
        down,
        KeyInput {
            flags: flags | KEYEVENTF_KEYUP,
            ..down
        },
    ]
}

/// Outcome of one `SendInput` call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Sent {
    /// Events the OS inserted into the input stream.
    pub inserted: usize,
    /// `GetLastError` after a short count, otherwise 0.
    pub os_code: i32,
}

/// Sends `inputs` and turns a short count after release recovery into
/// [`EmitError::Blocked`]. `text` is the text the inputs came from (empty for
/// a control key) and is used only to report how much of it arrived.
///
/// `inputs` must be key-down/key-up pairs, as [`text_inputs`] and
/// [`control_inputs`] build them. When the OS stops right after a key-down,
/// the matching key-up is sent once more on its own so that no key stays
/// pressed in the target application. Count an accepted release before
/// computing the prefix so a retry does not repeat a completed character.
pub(crate) fn deliver(
    inputs: &[KeyInput],
    text: &str,
    mut send: impl FnMut(&[KeyInput]) -> Sent,
) -> Result<(), EmitError> {
    if inputs.is_empty() {
        return Ok(());
    }
    let sent = send(inputs);
    let mut inserted = sent.inserted.min(inputs.len());
    if inserted % 2 == 1 && send(&inputs[inserted..=inserted]).inserted == 1 {
        inserted += 1;
    }
    if inserted == inputs.len() {
        return Ok(());
    }
    Err(EmitError::Blocked {
        inserted,
        total: inputs.len(),
        delivered_bytes: delivered_prefix(text, inserted),
        os_code: sent.os_code,
    })
}

/// Length in bytes of the longest start of `text` whose events all lie in
/// the first `inserted` events.
fn delivered_prefix(text: &str, inserted: usize) -> usize {
    let mut events = 0;
    for (offset, ch) in text.char_indices() {
        events += 2 * ch.len_utf16();
        if events > inserted {
            return offset;
        }
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOWN: u32 = KEYEVENTF_UNICODE;
    const UP: u32 = KEYEVENTF_UNICODE | KEYEVENTF_KEYUP;

    fn unicode(units: &[u16]) -> Vec<KeyInput> {
        units
            .iter()
            .flat_map(|&u| {
                [
                    KeyInput {
                        vk: 0,
                        scan: u,
                        flags: DOWN,
                    },
                    KeyInput {
                        vk: 0,
                        scan: u,
                        flags: UP,
                    },
                ]
            })
            .collect()
    }

    /// A fake `SendInput` that records every call and accepts the first
    /// `accept` events of each call.
    struct FakeSendInput {
        calls: Vec<Vec<KeyInput>>,
        accept: Vec<usize>,
        os_code: i32,
    }

    impl FakeSendInput {
        fn accepting(accept: &[usize]) -> Self {
            Self {
                calls: Vec::new(),
                accept: accept.to_vec(),
                os_code: 5,
            }
        }

        fn send(&mut self, inputs: &[KeyInput]) -> Sent {
            let n = self.calls.len();
            self.calls.push(inputs.to_vec());
            let inserted = self.accept.get(n).copied().unwrap_or(inputs.len());
            Sent {
                inserted,
                os_code: if inserted < inputs.len() {
                    self.os_code
                } else {
                    0
                },
            }
        }
    }

    #[test]
    fn ascii_is_one_pair_per_character() {
        assert_eq!(text_inputs("Hi!").unwrap(), unicode(&[0x48, 0x69, 0x21]));
    }

    #[test]
    fn japanese_kana_and_kanji_are_single_bmp_code_units() {
        // あ U+3042, ア U+30A2, 漢 U+6F22, 。 U+3002, full-width Ａ U+FF21
        assert_eq!(
            text_inputs("あア漢。Ａ").unwrap(),
            unicode(&[0x3042, 0x30A2, 0x6F22, 0x3002, 0xFF21])
        );
    }

    #[test]
    fn supplementary_characters_become_surrogate_pairs_in_order() {
        // 😀 U+1F600 = D83D DE00; 𠮷 U+20BB7 = D842 DFB7
        let inputs = text_inputs("a😀𠮷").unwrap();
        assert_eq!(inputs, unicode(&[0x61, 0xD83D, 0xDE00, 0xD842, 0xDFB7]));
        // High surrogate first, each code unit pressed and released before
        // the next one.
        let downs: Vec<u16> = inputs
            .iter()
            .filter(|i| i.flags == DOWN)
            .map(|i| i.scan)
            .collect();
        assert_eq!(downs, [0x61, 0xD83D, 0xDE00, 0xD842, 0xDFB7]);
    }

    #[test]
    fn long_mixed_text_preserves_supplementary_characters_across_a_retry() {
        // Check the event stream before Windows or the target editor processes it.
        let sample = "かな漢字ABC123😀𠮷🍣𠮷東京";
        let text = sample.repeat(64);
        let inputs = text_inputs(&text).unwrap();
        let prefix = format!("{}かな漢字ABC123😀", sample.repeat(32));
        let accepted = prefix.encode_utf16().count() * 2;
        let mut fake = FakeSendInput::accepting(&[accepted]);
        let Err(EmitError::Blocked {
            delivered_bytes, ..
        }) = deliver(&inputs, &text, |batch| fake.send(batch))
        else {
            panic!("expected a partial delivery");
        };
        assert_eq!(&text[..delivered_bytes], prefix);
        let remaining = &text[delivered_bytes..];
        deliver(&text_inputs(remaining).unwrap(), remaining, |batch| {
            fake.send(batch)
        })
        .unwrap();
        let mut sent = fake.calls[0][..accepted].to_vec();
        sent.extend_from_slice(&fake.calls[1]);
        assert_eq!(sent, unicode(&text.encode_utf16().collect::<Vec<_>>()));
    }

    #[test]
    fn combining_sequences_are_sent_code_unit_by_code_unit() {
        // が as か + combining voiced mark, and a flag (two regional
        // indicators): no normalization, every code unit goes out as is.
        assert_eq!(
            text_inputs("か\u{3099}🇯🇵").unwrap(),
            unicode(&[0x304B, 0x3099, 0xD83C, 0xDDEF, 0xD83C, 0xDDF5])
        );
    }

    #[test]
    fn every_event_pairs_a_down_with_the_matching_up() {
        let inputs = text_inputs("aあ😀").unwrap();
        assert_eq!(inputs.len() % 2, 0);
        for pair in inputs.chunks(2) {
            assert_eq!(pair[0].vk, 0);
            assert_eq!(pair[0].flags, DOWN);
            assert_eq!(pair[1].flags, UP);
            assert_eq!(pair[0].scan, pair[1].scan);
            assert_eq!(pair[0].vk, pair[1].vk);
        }
        for key in ControlKey::ALL {
            let [down, up] = control_inputs(key);
            assert_eq!(down.flags & KEYEVENTF_KEYUP, 0);
            assert_eq!(up.flags, down.flags | KEYEVENTF_KEYUP);
            assert_eq!((down.vk, down.scan), (up.vk, up.scan));
        }
    }

    #[test]
    fn empty_text_has_no_events() {
        assert_eq!(text_inputs("").unwrap(), []);
    }

    #[test]
    fn control_characters_are_refused_before_anything_is_built() {
        for (text, ch, byte_offset) in [
            ("a\nb", '\n', 1),
            ("\r", '\r', 0),
            ("あ\t", '\t', 3),
            ("x\u{7f}", '\u{7f}', 1),
            ("\u{85}", '\u{85}', 0),
            ("\0", '\0', 0),
        ] {
            assert_eq!(
                text_inputs(text),
                Err(EmitError::ControlCharacter { ch, byte_offset }),
                "{text:?}"
            );
        }
        // Format characters such as a zero-width joiner are text, not
        // control characters.
        assert!(text_inputs("👩\u{200D}💻").is_ok());
    }

    #[test]
    fn control_keys_use_standard_virtual_keys() {
        let expected = [
            (ControlKey::Backspace, 0x08, 0x0E, false),
            (ControlKey::Enter, 0x0D, 0x1C, false),
            (ControlKey::Tab, 0x09, 0x0F, false),
            (ControlKey::Left, 0x25, 0x4B, true),
            (ControlKey::Right, 0x27, 0x4D, true),
            (ControlKey::Home, 0x24, 0x47, true),
            (ControlKey::End, 0x23, 0x4F, true),
            (ControlKey::Delete, 0x2E, 0x53, true),
        ];
        assert_eq!(expected.len(), ControlKey::ALL.len());
        for (key, vk, scan, extended) in expected {
            let ext = if extended { KEYEVENTF_EXTENDEDKEY } else { 0 };
            assert_eq!(
                control_inputs(key),
                [
                    KeyInput {
                        vk,
                        scan,
                        flags: ext
                    },
                    KeyInput {
                        vk,
                        scan,
                        flags: ext | KEYEVENTF_KEYUP
                    },
                ],
                "{key:?}"
            );
            // Control keys never use the Unicode path.
            assert_eq!(control_inputs(key)[0].flags & KEYEVENTF_UNICODE, 0);
        }
    }

    #[test]
    fn full_delivery_is_one_call() {
        let inputs = text_inputs("あいう").unwrap();
        let mut fake = FakeSendInput::accepting(&[]);
        assert_eq!(deliver(&inputs, "あいう", |i| fake.send(i)), Ok(()));
        assert_eq!(fake.calls, [inputs]);
    }

    #[test]
    fn empty_input_never_calls_send_input() {
        // SendInput(0, ...) returns 0, which would look like a failure.
        let mut fake = FakeSendInput::accepting(&[]);
        assert_eq!(deliver(&[], "", |i| fake.send(i)), Ok(()));
        assert!(fake.calls.is_empty());
    }

    #[test]
    fn zero_inserted_is_blocked_with_nothing_delivered() {
        let text = "管理者";
        let inputs = text_inputs(text).unwrap();
        let mut fake = FakeSendInput::accepting(&[0]);
        let err = deliver(&inputs, text, |i| fake.send(i)).unwrap_err();
        assert_eq!(
            err,
            EmitError::Blocked {
                inserted: 0,
                total: 6,
                delivered_bytes: 0,
                os_code: 5
            }
        );
        assert!(err.nothing_delivered());
        // No retry: nothing was pressed.
        assert_eq!(fake.calls.len(), 1);
    }

    #[test]
    fn partial_insert_reports_the_delivered_prefix() {
        let text = "aあ😀b";
        let inputs = text_inputs(text).unwrap();
        // Events: a(2) あ(2) 😀(4) b(2) = 10.
        for (inserted, delivered) in [
            (2, 1), // "a"
            (4, 4), // "aあ"
            (6, 4), // high surrogate only: 😀 not delivered
            (8, 8), // "aあ😀"
            (9, 8), // b pressed but not released
        ] {
            let mut fake = FakeSendInput::accepting(&[inserted, 0]);
            let err = deliver(&inputs, text, |i| fake.send(i)).unwrap_err();
            assert_eq!(
                err,
                EmitError::Blocked {
                    inserted,
                    total: 10,
                    delivered_bytes: delivered,
                    os_code: 5
                },
                "inserted {inserted}"
            );
            assert!(!err.nothing_delivered());
            assert!(text.is_char_boundary(delivered));
        }
    }

    #[test]
    fn recovered_release_counts_only_complete_characters() {
        let text = "a😀b";
        let inputs = text_inputs(text).unwrap();
        for (first, released, accepted, remaining) in [
            (1, 1, 2, "😀b"),
            (3, 1, 4, "😀b"), // only the high surrogate was completed
            (5, 1, 6, "b"),
            (5, 0, 5, "😀b"),
        ] {
            let mut fake = FakeSendInput::accepting(&[first, released]);
            let error = deliver(&inputs, text, |batch| fake.send(batch)).unwrap_err();
            assert_eq!(
                error,
                EmitError::Blocked {
                    inserted: accepted,
                    total: 8,
                    delivered_bytes: text.len() - remaining.len(),
                    os_code: 5,
                }
            );
            assert_eq!(fake.calls[1], [inputs[first]]);
        }
    }

    #[test]
    fn recovered_last_release_leaves_nothing_to_retry() {
        for text in ["あ", "😀"] {
            let inputs = text_inputs(text).unwrap();
            let mut fake = FakeSendInput::accepting(&[inputs.len() - 1, 1]);
            deliver(&inputs, text, |batch| fake.send(batch)).unwrap();
        }
        for key in [ControlKey::Enter, ControlKey::Tab] {
            let inputs = control_inputs(key);
            let mut fake = FakeSendInput::accepting(&[1, 1]);
            deliver(&inputs, "", |batch| fake.send(batch)).unwrap();
            assert_eq!(fake.calls, [inputs.to_vec(), vec![inputs[1]]]);
        }
    }

    #[test]
    fn a_key_left_pressed_is_released() {
        let text = "ab";
        let inputs = text_inputs(text).unwrap();
        let mut fake = FakeSendInput::accepting(&[3, 1]);
        deliver(&inputs, text, |i| fake.send(i)).unwrap();
        // Second call: only the key-up of "b".
        assert_eq!(fake.calls.len(), 2);
        assert_eq!(fake.calls[1], [inputs[3]]);
        assert_eq!(fake.calls[1][0].flags, UP);
        assert_eq!(fake.calls[1][0].scan, u16::from(b'b'));

        let [down, up] = control_inputs(ControlKey::Backspace);
        let mut fake = FakeSendInput::accepting(&[1, 0]);
        let err = deliver(&[down, up], "", |i| fake.send(i)).unwrap_err();
        // The retry also failed; the error still reports the first call.
        assert_eq!(
            err,
            EmitError::Blocked {
                inserted: 1,
                total: 2,
                delivered_bytes: 0,
                os_code: 5
            }
        );
        assert_eq!(fake.calls, [vec![down, up], vec![up]]);
    }

    #[test]
    fn no_release_retry_after_a_complete_pair() {
        let inputs = text_inputs("abc").unwrap();
        let mut fake = FakeSendInput::accepting(&[2]);
        assert!(deliver(&inputs, "abc", |i| fake.send(i)).is_err());
        assert_eq!(fake.calls.len(), 1);
    }

    #[test]
    fn control_key_failure_reports_no_text() {
        let inputs = control_inputs(ControlKey::Enter);
        let mut fake = FakeSendInput::accepting(&[0]);
        assert_eq!(
            deliver(&inputs, "", |i| fake.send(i)),
            Err(EmitError::Blocked {
                inserted: 0,
                total: 2,
                delivered_bytes: 0,
                os_code: 5
            })
        );
    }

    #[test]
    fn an_overcount_from_the_os_is_treated_as_full_delivery() {
        let inputs = text_inputs("a").unwrap();
        assert_eq!(
            deliver(&inputs, "a", |_| Sent {
                inserted: 99,
                os_code: 0
            }),
            Ok(())
        );
    }
}
