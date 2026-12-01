//! Generic-mode text delivery with Win32 `SendInput` (design Section 4.6,
//! D7, D13).
//!
//! Text goes out as `KEYEVENTF_UNICODE` events (`wVk = 0`,
//! `wScan = UTF-16 code unit`), so the characters do not depend on the
//! keyboard layout. Editing keys go out as standard virtual keys. This
//! module calls only `SendInput`: it creates no window, never changes focus,
//! and never touches the clipboard.

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, SendInput,
};

use super::last_error;
use crate::key_events::{self, KeyInput, Sent};
use crate::text::{ControlKey, EmitError, TextEmitter};

/// [`TextEmitter`] that types into the window that has keyboard focus.
///
/// Every call is one `SendInput` call, so Windows inserts the events without
/// mixing in other keyboard or mouse input. A short count from `SendInput`
/// becomes [`EmitError::Blocked`].
#[derive(Clone, Copy, Debug, Default)]
pub struct Win32SendInputEmitter;

impl Win32SendInputEmitter {
    pub fn new() -> Self {
        Self
    }
}

fn to_input(k: &KeyInput) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: k.vk,
                wScan: k.scan,
                dwFlags: k.flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn send_input(inputs: &[KeyInput]) -> Sent {
    let records: Vec<INPUT> = inputs.iter().map(to_input).collect();
    // A count above u32::MAX cannot occur for real text; if it did, the
    // short count would be reported as Blocked.
    let count = u32::try_from(records.len()).unwrap_or(u32::MAX);
    // SAFETY: `records` holds at least `count` initialized INPUT records and
    // outlives the call; `cbSize` is the size of one record.
    let inserted =
        unsafe { SendInput(count, records.as_ptr(), std::mem::size_of::<INPUT>() as i32) } as usize;
    let os_code = if inserted < records.len() {
        last_error()
    } else {
        0
    };
    Sent { inserted, os_code }
}

impl TextEmitter for Win32SendInputEmitter {
    fn emit_text(&mut self, text: &str) -> Result<(), EmitError> {
        let inputs = key_events::text_inputs(text)?;
        key_events::deliver(&inputs, text, send_input)
    }

    fn emit_control(&mut self, key: ControlKey) -> Result<(), EmitError> {
        key_events::deliver(&key_events::control_inputs(key), "", send_input)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::key_events::{
        KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, virtual_key,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse as km;

    #[test]
    fn flags_match_windows_sys() {
        assert_eq!(KEYEVENTF_EXTENDEDKEY, km::KEYEVENTF_EXTENDEDKEY);
        assert_eq!(KEYEVENTF_KEYUP, km::KEYEVENTF_KEYUP);
        assert_eq!(KEYEVENTF_UNICODE, km::KEYEVENTF_UNICODE);
    }

    #[test]
    fn virtual_keys_match_windows_sys() {
        for (key, vk) in [
            (ControlKey::Backspace, km::VK_BACK),
            (ControlKey::Enter, km::VK_RETURN),
            (ControlKey::Tab, km::VK_TAB),
            (ControlKey::Left, km::VK_LEFT),
            (ControlKey::Right, km::VK_RIGHT),
            (ControlKey::Home, km::VK_HOME),
            (ControlKey::End, km::VK_END),
            (ControlKey::Delete, km::VK_DELETE),
        ] {
            assert_eq!(virtual_key(key).vk, vk, "{key:?}");
        }
    }

    #[test]
    fn scan_codes_match_the_keyboard_layout() {
        // These keys have the same scan code on every standard layout,
        // including the Japanese 106/109 layout.
        for key in ControlKey::ALL {
            let v = virtual_key(key);
            // SAFETY: plain call with a virtual-key code and a map type.
            let scan = unsafe { km::MapVirtualKeyW(u32::from(v.vk), km::MAPVK_VK_TO_VSC) };
            assert_eq!(scan, u32::from(v.scan), "{key:?}");
        }
    }

    #[test]
    fn input_records_copy_the_plan() {
        let plan = KeyInput {
            vk: 0,
            scan: 0xD83D,
            flags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
        };
        let input = to_input(&plan);
        assert_eq!(input.r#type, INPUT_KEYBOARD);
        // SAFETY: `to_input` always writes the `ki` member.
        let ki = unsafe { input.Anonymous.ki };
        assert_eq!(
            (ki.wVk, ki.wScan, ki.dwFlags, ki.time, ki.dwExtraInfo),
            (0, 0xD83D, plan.flags, 0, 0)
        );
    }

    #[test]
    fn nothing_is_sent_for_empty_or_refused_text() {
        // Neither call reaches SendInput, so no input is injected.
        let mut emitter = Win32SendInputEmitter::new();
        assert_eq!(emitter.emit_text(""), Ok(()));
        assert_eq!(
            emitter.emit_text("a\nb"),
            Err(EmitError::ControlCharacter {
                ch: '\n',
                byte_offset: 1
            })
        );
    }
}
