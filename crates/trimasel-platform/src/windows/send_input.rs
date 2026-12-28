//! Generic-mode delivery to the focused Windows control (D7, D13).
//! Unicode edit controls accept one UTF-16 string. Other targets and
//! editing keys use SendInput. Neither path moves focus or uses the clipboard.

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, SendInput,
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{
        Controls::EM_REPLACESEL,
        WindowsAndMessaging::{
            ES_READONLY, GUITHREADINFO, GWL_STYLE, GetClassNameW, GetGUIThreadInfo, GetWindowLongW,
            IsWindowUnicode, SMTO_ABORTIFHUNG, SMTO_BLOCK, SMTO_ERRORONEXIT, SendMessageTimeoutW,
        },
    },
};

use super::last_error;
use crate::key_events::{self, KeyInput, Sent};
use crate::text::{ControlKey, EmitError, TextEmitter};

/// [`TextEmitter`] that types into the window that has keyboard focus.
///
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

fn supports_replace(class: &str) -> bool {
    [
        "Edit",
        "RichEdit20W",
        "RichEdit50W",
        "RichEditD2D",
        "RichEditD2DPT",
    ]
    .iter()
    .any(|name| class.eq_ignore_ascii_case(name))
}

fn foreground_focus() -> HWND {
    let mut info = GUITHREADINFO {
        cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: zero selects the foreground thread. The output has the required size.
    if unsafe { GetGUIThreadInfo(0, &mut info) } == 0 {
        return std::ptr::null_mut();
    }
    info.hwndFocus
}

fn focused_edit() -> Option<HWND> {
    let focus = foreground_focus();
    // SAFETY: these queries take window handles and fail for stale handles.
    if focus.is_null() || unsafe { IsWindowUnicode(focus) } == 0 {
        return None;
    }
    let mut name = [0u16; 64];
    // SAFETY: the buffer holds the supplied number of UTF-16 units.
    let len = unsafe { GetClassNameW(focus, name.as_mut_ptr(), name.len() as i32) };
    supports_replace(&String::from_utf16_lossy(&name[..len as usize])).then_some(focus)
}

fn replace_selection(hwnd: HWND, text: &str) -> Result<(), EmitError> {
    let wide: Vec<_> = text.encode_utf16().chain([0]).collect();
    let blocked = |os_code| EmitError::Blocked {
        inserted: 0,
        total: 1,
        delivered_bytes: 0,
        os_code,
    };
    // SAFETY: querying the style needs no pointers to application data.
    if unsafe { GetWindowLongW(hwnd, GWL_STYLE) } & ES_READONLY != 0 || foreground_focus() != hwnd {
        return Err(blocked(0));
    }
    // SAFETY: the validated string is NUL-terminated and lives through the
    // synchronous call. Windows marshals this system message across processes.
    // wParam enables undo. EM_REPLACESEL has no meaningful message result.
    let sent = unsafe {
        SendMessageTimeoutW(
            hwnd,
            EM_REPLACESEL,
            1,
            wide.as_ptr() as isize,
            SMTO_BLOCK | SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
            2000,
            std::ptr::null_mut(),
        )
    };
    if sent == 0 {
        // A timed-out receiver might still apply the edit. Never inject a second copy.
        return Err(blocked(last_error()));
    }
    Ok(())
}

impl TextEmitter for Win32SendInputEmitter {
    fn emit_text(&mut self, text: &str) -> Result<(), EmitError> {
        if text.is_empty() {
            return Ok(());
        }
        if let Some(hwnd) = focused_edit() {
            key_events::validate_text(text)?;
            return replace_selection(hwnd, text);
        }
        key_events::deliver(&key_events::text_inputs(text)?, text, send_input)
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
    fn only_known_unicode_edit_classes_use_replace() {
        for name in ["EDIT", "RichEdit20W", "RICHEDIT50W", "RichEditD2DPT"] {
            assert!(supports_replace(name));
        }
        for name in [
            "",
            "RichEdit20A",
            "RichEditCustom",
            "ComboBox",
            "UnityWndClass",
        ] {
            assert!(!supports_replace(name));
        }
    }

    #[test]
    fn a_stale_edit_target_cannot_receive_a_commit() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, GetWindowTextW, WS_POPUP,
        };
        use windows_sys::core::w;

        // A hidden writable EDIT models the old focus without moving focus
        // or injecting input into the interactive desktop.
        // SAFETY: both literals are NUL-terminated. The system EDIT class
        // needs no parent, menu, instance or creation data.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                w!("EDIT"),
                w!("old"),
                WS_POPUP,
                0,
                0,
                120,
                30,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        assert!(!hwnd.is_null());
        let result = replace_selection(hwnd, "新😀");
        let mut buf = [0u16; 16];
        // SAFETY: this thread owns the live EDIT. The buffer holds the
        // requested number of units and the window is unused after destruction.
        let len = unsafe {
            let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            assert_ne!(DestroyWindow(hwnd), 0);
            n as usize
        };
        assert_eq!(String::from_utf16(&buf[..len]).unwrap(), "old");
        assert!(matches!(
            result,
            Err(EmitError::Blocked {
                inserted: 0,
                delivered_bytes: 0,
                ..
            })
        ));
    }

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
