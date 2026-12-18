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

/// Keep the two downs of a surrogate pair adjacent. Release each unit
/// in UTF-16 order before starting the next character.
pub(crate) fn text_inputs(text: &str) -> Result<Vec<KeyInput>, EmitError> {
    if let Some((byte_offset, ch)) = text.char_indices().find(|(_, c)| c.is_control()) {
        return Err(EmitError::ControlCharacter { ch, byte_offset });
    }
    let mut inputs = Vec::with_capacity(2 * text.len());
    for ch in text.chars() {
        let mut buffer = [0; 2];
        let units = ch.encode_utf16(&mut buffer);
        for flags in [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP] {
            for &scan in units.iter() {
                inputs.push(KeyInput { vk: 0, scan, flags });
            }
        }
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

/// Sends `inputs` with one call of `send` and turns a short count into
/// [`EmitError::Blocked`]. `text` is the text the inputs came from (empty for
/// a control key) and is used only to report how much of it arrived.
///
/// Each character or control key has one or two downs followed by
/// matching ups in the same order. On a short insert, try once to release
/// outstanding keys without sending any further downs.
pub(crate) fn deliver(
    inputs: &[KeyInput],
    text: &str,
    mut send: impl FnMut(&[KeyInput]) -> Sent,
) -> Result<(), EmitError> {
    if inputs.is_empty() {
        return Ok(());
    }
    let sent = send(inputs);
    let inserted = sent.inserted.min(inputs.len());
    if inserted == inputs.len() {
        return Ok(());
    }
    // A short insert can leave both surrogates pressed, even at an
    // even event count. The first remaining ups match the pending downs.
    let mut pending = 0;
    for input in &inputs[..inserted] {
        if input.flags & KEYEVENTF_KEYUP == 0 {
            pending += 1;
        } else {
            pending -= 1;
        }
    }
    if pending > 0 {
        let releases: Vec<_> = inputs[inserted..]
            .iter()
            .filter(|input| input.flags & KEYEVENTF_KEYUP != 0)
            .take(pending)
            .copied()
            .collect();
        let _ = send(&releases);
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
    fn supplementary_downs_are_adjacent_and_released_in_utf16_order() {
        let text = "TRIMASEL かな漢字 😀𠮷a";
        let inputs = text_inputs(text).unwrap();
        let mut expected = unicode(&"TRIMASEL かな漢字 ".encode_utf16().collect::<Vec<_>>());
        for (scan, flags) in [
            (0xD83D, DOWN),
            (0xDE00, DOWN),
            (0xD83D, UP),
            (0xDE00, UP),
            (0xD842, DOWN),
            (0xDFB7, DOWN),
            (0xD842, UP),
            (0xDFB7, UP),
        ] {
            expected.push(KeyInput { vk: 0, scan, flags });
        }
        expected.extend(unicode(&[0x61]));
        let mut fake = FakeSendInput::accepting(&[]);
        assert_eq!(deliver(&inputs, text, |i| fake.send(i)), Ok(()));
        assert_eq!(fake.calls, [expected]);
    }

    #[test]
    fn combining_sequences_are_sent_without_normalization() {
        let inputs = text_inputs("か\u{3099}🇯🇵").unwrap();
        for flags in [DOWN, UP] {
            let units: Vec<_> = inputs
                .iter()
                .filter(|i| i.flags == flags)
                .map(|i| i.scan)
                .collect();
            assert_eq!(units, [0x304B, 0x3099, 0xD83C, 0xDDEF, 0xD83C, 0xDDF5]);
        }
    }

    #[test]
    fn short_surrogate_insert_releases_only_outstanding_units() {
        let text = "あ😀b";
        let inputs = text_inputs(text).unwrap();
        let high = KeyInput {
            vk: 0,
            scan: 0xD83D,
            flags: UP,
        };
        let low = KeyInput {
            vk: 0,
            scan: 0xDE00,
            flags: UP,
        };
        for (inserted, releases) in [(3, vec![high]), (4, vec![high, low]), (5, vec![low])] {
            let mut fake = FakeSendInput::accepting(&[inserted, 0]);
            assert_eq!(
                deliver(&inputs, text, |i| fake.send(i)),
                Err(EmitError::Blocked {
                    inserted,
                    total: 8,
                    delivered_bytes: "あ".len(),
                    os_code: 5,
                })
            );
            assert_eq!(fake.calls, [inputs.clone(), releases]);
        }
    }

    #[test]
    fn control_keys_pair_a_down_with_the_matching_up() {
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
            (6, 4), // both downs inserted, both releases missing
            (8, 8), // "aあ😀"
            (9, 8), // b pressed but not released
        ] {
            let mut fake = FakeSendInput::accepting(&[inserted, 1]);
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
    fn a_key_left_pressed_is_released() {
        let text = "ab";
        let inputs = text_inputs(text).unwrap();
        let mut fake = FakeSendInput::accepting(&[3, 1]);
        let err = deliver(&inputs, text, |i| fake.send(i)).unwrap_err();
        assert!(matches!(err, EmitError::Blocked { inserted: 3, .. }));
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
