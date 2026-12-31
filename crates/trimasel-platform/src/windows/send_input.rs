//! Generic-mode delivery to the focused Windows control (D7, D13).
//! Unicode edit controls accept one UTF-16 string. Other targets and
//! editing keys use SendInput. Neither path moves focus or uses the clipboard.

use std::time::{Duration, Instant};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, SendInput,
};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{
        Controls::{EM_GETLIMITTEXT, EM_GETSEL, EM_REPLACESEL},
        WindowsAndMessaging::{
            ES_READONLY, GUITHREADINFO, GWL_STYLE, GetClassNameW, GetGUIThreadInfo, GetWindowLongW,
            GetWindowThreadProcessId, IsWindowUnicode, SMTO_ABORTIFHUNG, SMTO_BLOCK,
            SMTO_ERRORONEXIT, SendMessageTimeoutW, WM_GETTEXTLENGTH,
        },
    },
};

use super::last_error;
use crate::key_events::{self, KeyInput, Sent};
use crate::text::{ControlKey, EmitError, FocusToken, TextEmitter};

/// Types into the focused window, keeping queued edits ahead of direct text.
#[derive(Debug, Default)]
pub struct Win32SendInputEmitter {
    pending: Option<PendingEdit>,
}

#[derive(Debug)]
struct PendingEdit {
    window: usize,
    thread: u32,
    key: ControlKey,
    before: (u32, u32),
    delete_length: Option<usize>,
}

fn blocked(os_code: i32) -> EmitError {
    EmitError::Blocked {
        inserted: 0,
        total: 1,
        delivered_bytes: 0,
        os_code,
    }
}

struct SelectionReply {
    range: (u32, u32),
    packed: u32,
}

impl SelectionReply {
    fn contradicts_range(&self) -> bool {
        let (start, end) = self.range;
        // EM_GETSEL packs two 16-bit positions into its return value. For
        // longer ranges only the two full DWORD outputs can give the offsets.
        end <= u32::from(u16::MAX) && self.packed != (start | (end << 16))
    }
}

fn selection(hwnd: HWND, timeout_ms: u32) -> Result<(u32, u32), EmitError> {
    Ok(selection_reply(hwnd, timeout_ms)?.range)
}

fn selection_reply(hwnd: HWND, timeout_ms: u32) -> Result<SelectionReply, EmitError> {
    let (mut start, mut end) = (u32::MAX, u32::MAX);
    let mut process = 0;
    // SAFETY: process points to a writable DWORD for this call.
    if unsafe { GetWindowThreadProcessId(hwnd, &mut process) } == 0 {
        return Err(blocked(0));
    }
    // A timed-out receiver in this process could outlive stack buffers.
    let local = process == std::process::id();
    let mut packed = 0;
    // SAFETY: EM_GETSEL is a system message. Windows marshals both output
    // DWORDs across processes. Local receivers get no pointers.
    let sent = unsafe {
        SendMessageTimeoutW(
            hwnd,
            EM_GETSEL,
            if local {
                0
            } else {
                std::ptr::from_mut(&mut start) as usize
            },
            if local {
                0
            } else {
                std::ptr::from_mut(&mut end) as isize
            },
            SMTO_BLOCK | SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
            timeout_ms,
            &mut packed,
        )
    };
    if sent == 0 {
        return Err(blocked(last_error()));
    }
    if local {
        let offsets = packed as u32;
        if offsets == u32::MAX {
            return Err(blocked(0));
        }
        (start, end) = (offsets & 0xffff, offsets >> 16);
    }
    if start > end || end == u32::MAX {
        return Err(blocked(0));
    }
    Ok(SelectionReply {
        range: (start, end),
        packed: packed as u32,
    })
}

// Both WM_GETTEXTLENGTH and EM_GETLIMITTEXT return counts, never field contents.
fn edit_count(hwnd: HWND, message: u32, timeout_ms: u32) -> Result<usize, EmitError> {
    let mut count = 0;
    // SAFETY: this system message takes no pointers. The result is local.
    let sent = unsafe {
        SendMessageTimeoutW(
            hwnd,
            message,
            0,
            0,
            SMTO_BLOCK | SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
            timeout_ms,
            &mut count,
        )
    };
    if sent == 0 {
        return Err(blocked(last_error()));
    }
    Ok(count)
}

// Bound each set of queries even when the field is slow to respond.
const EDIT_TIMEOUT_MS: u32 = 200;

fn remaining(deadline: Instant) -> Result<u32, EmitError> {
    let ms = deadline
        .saturating_duration_since(Instant::now())
        .as_millis() as u32;
    if ms == 0 { Err(blocked(0)) } else { Ok(ms) }
}

fn replacement_fits(length: usize, (start, end): (u32, u32), limit: usize, units: usize) -> bool {
    // A field seeded with WM_SETTEXT can already be over its limit. Subtract
    // the selection first, but never trust offsets outside the reported text.
    // A multiline EDIT with EM_SETLIMITTEXT(0) reports the full DWORD limit.
    if limit == 0
        || limit > u32::MAX as usize
        || length > i32::MAX as usize
        || start > end
        || end as usize > length
    {
        return false;
    }
    let kept = length - (end - start) as usize;
    kept.checked_add(units).is_some_and(|total| total <= limit)
}

fn check_capacity(hwnd: HWND, units: usize) -> Result<(), EmitError> {
    let deadline = Instant::now() + Duration::from_millis(EDIT_TIMEOUT_MS.into());
    let limit = edit_count(hwnd, EM_GETLIMITTEXT, remaining(deadline)?)?;
    let length = edit_count(hwnd, WM_GETTEXTLENGTH, remaining(deadline)?)?;
    // Across processes a receiver that omits both offsets can leave two
    // zeros. Reject detectable conflicts before replacing any selected text.
    let reply = selection_reply(hwnd, remaining(deadline)?)?;
    if reply.contradicts_range() || !replacement_fits(length, reply.range, limit, units) {
        return Err(blocked(0));
    }
    Ok(())
}

impl PendingEdit {
    fn observed(&self, (start, end): (u32, u32)) -> bool {
        if start != end {
            return false;
        }
        let (a, b) = self.before;
        match self.key {
            ControlKey::Enter | ControlKey::Tab => start > a,
            ControlKey::Left | ControlKey::Backspace | ControlKey::Home => {
                start < a || (a != b && start == a)
            }
            ControlKey::Right | ControlKey::End => start > b || (a != b && start == b),
            ControlKey::Delete => start == a,
        }
    }

    fn confirm(self) -> Result<HWND, EmitError> {
        let deadline = Instant::now() + Duration::from_millis(EDIT_TIMEOUT_MS.into());
        let hwnd = self.window as HWND;
        loop {
            // SAFETY: this query takes a handle and no output pointer.
            let thread = unsafe { GetWindowThreadProcessId(hwnd, std::ptr::null_mut()) };
            if foreground_focus() != hwnd || thread != self.thread {
                return Err(blocked(0));
            }
            if self.observed(selection(hwnd, remaining(deadline)?)?)
                && match self.delete_length {
                    Some(before) => {
                        edit_count(hwnd, WM_GETTEXTLENGTH, remaining(deadline)?)? < before
                    }
                    None => true,
                }
            {
                return Ok(hwnd);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

impl Win32SendInputEmitter {
    pub fn new() -> Self {
        Self::default()
    }

    // Consume the guard even on failure. The caller retains the unsent
    // suffix for explicit retry, never the already injected key.
    fn checked_focus(&mut self) -> Result<Option<(HWND, EditKind)>, EmitError> {
        let previous = self.pending.take().map(PendingEdit::confirm).transpose()?;
        let focus = focused_edit();
        if previous.is_some() && previous != focus.map(|(hwnd, _)| hwnd) {
            return Err(blocked(0));
        }
        Ok(focus)
    }

    fn type_text(
        &mut self,
        text: &str,
        target: Option<FocusToken>,
    ) -> Result<Option<()>, EmitError> {
        if text.is_empty() {
            return Ok(Some(()));
        }
        key_events::validate_text(text)?;
        let edit = self.checked_focus();
        // Waiting for a pending edit may have yielded to another application.
        if target.is_some_and(|t| self.focus_token() != Some(t)) {
            return Ok(None);
        }
        if let Some((hwnd, kind)) = edit? {
            if target.is_some_and(|t| t.0 != hwnd as usize) {
                return Ok(None);
            }
            if kind == EditKind::Standard {
                // EM_REPLACESEL can truncate the text or just delete the selection
                // while reporting success. Block the whole run before either happens.
                let capacity = check_capacity(hwnd, text.encode_utf16().count());
                if target.is_some_and(|t| self.focus_token() != Some(t)) {
                    return Ok(None);
                }
                capacity?;
            }
            replace_selection(hwnd, text)?;
        } else {
            let inputs = key_events::text_inputs(text)?;
            if target.is_some_and(|t| self.focus_token() != Some(t)) {
                return Ok(None);
            }
            key_events::deliver(&inputs, text, send_input)?;
        }
        Ok(Some(()))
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EditKind {
    Standard,
    Rich,
}

fn edit_kind(class: &str) -> Option<EditKind> {
    if class.eq_ignore_ascii_case("Edit") {
        return Some(EditKind::Standard);
    }
    ["RichEdit20W", "RichEdit50W", "RichEditD2D", "RichEditD2DPT"]
        .iter()
        .any(|name| class.eq_ignore_ascii_case(name))
        .then_some(EditKind::Rich)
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

fn focused_edit() -> Option<(HWND, EditKind)> {
    let focus = foreground_focus();
    // SAFETY: these queries take window handles and fail for stale handles.
    if focus.is_null() || unsafe { IsWindowUnicode(focus) } == 0 {
        return None;
    }
    let mut name = [0u16; 64];
    // SAFETY: the buffer holds the supplied number of UTF-16 units.
    let len = unsafe { GetClassNameW(focus, name.as_mut_ptr(), name.len() as i32) };
    let kind = edit_kind(&String::from_utf16_lossy(&name[..len as usize]))?;
    Some((focus, kind))
}

fn replace_selection(hwnd: HWND, text: &str) -> Result<(), EmitError> {
    let wide: Vec<_> = text.encode_utf16().chain([0]).collect();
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
    fn focus_token(&self) -> Option<FocusToken> {
        let hwnd = foreground_focus();
        if hwnd.is_null() {
            return None;
        }
        // SAFETY: no process ID output is requested. Stale handles return zero.
        let thread = unsafe { GetWindowThreadProcessId(hwnd, std::ptr::null_mut()) };
        (thread != 0).then_some(FocusToken(hwnd as usize, thread))
    }

    fn emit_text(&mut self, text: &str) -> Result<(), EmitError> {
        self.type_text(text, None).map(|_| ())
    }

    fn emit_text_at(&mut self, target: FocusToken, text: &str) -> Option<Result<(), EmitError>> {
        self.type_text(text, Some(target)).transpose()
    }

    fn emit_control(&mut self, key: ControlKey) -> Result<(), EmitError> {
        let focus = self.checked_focus()?;
        let pending = if let Some((hwnd, _)) = focus {
            // SAFETY: no process ID output is requested.
            let thread = unsafe { GetWindowThreadProcessId(hwnd, std::ptr::null_mut()) };
            let before = selection(hwnd, EDIT_TIMEOUT_MS)?;
            let delete_length = (key == ControlKey::Delete)
                .then(|| edit_count(hwnd, WM_GETTEXTLENGTH, EDIT_TIMEOUT_MS))
                .transpose()?;
            if thread == 0 || foreground_focus() != hwnd {
                return Err(blocked(0));
            }
            Some(PendingEdit {
                window: hwnd as usize,
                thread,
                key,
                before,
                delete_length,
            })
        } else {
            None
        };
        key_events::deliver(&key_events::control_inputs(key), "", send_input)?;
        self.pending = pending;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::key_events::{
        KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, virtual_key,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse as km;

    fn edit(key: ControlKey, before: (u32, u32)) -> PendingEdit {
        PendingEdit {
            window: usize::MAX,
            thread: 0,
            key,
            before,
            delete_length: None,
        }
    }

    #[test]
    fn only_accept_a_collapsed_selection_in_the_expected_direction() {
        let enter = edit(ControlKey::Enter, (2, 2));
        assert!(!enter.observed((2, 2)));
        assert!(!enter.observed((1, 1)));
        assert!(!enter.observed((3, 4)));
        assert!(enter.observed((3, 3)));
        assert!(enter.observed((4, 4)));
        for key in [ControlKey::Left, ControlKey::Backspace] {
            assert!(!edit(key, (0, 0)).observed((0, 0)));
            assert!(!edit(key, (2, 2)).observed((3, 3)));
            assert!(edit(key, (2, 2)).observed((0, 0)));
            assert!(edit(key, (2, 4)).observed((2, 2)));
        }
    }

    #[test]
    fn navigation_requires_movement_or_collapse_at_the_expected_edge() {
        for key in [ControlKey::Right, ControlKey::End] {
            assert!(!edit(key, (2, 2)).observed((2, 2)));
            assert!(!edit(key, (1, 3)).observed((2, 2)));
            assert!(!edit(key, (1, 3)).observed((3, 4)));
            assert!(edit(key, (1, 3)).observed((3, 3)));
            assert!(edit(key, (1, 1)).observed((3, 3)));
        }
        assert!(!edit(ControlKey::Home, (0, 0)).observed((0, 0)));
        assert!(!edit(ControlKey::Home, (1, 3)).observed((2, 2)));
        assert!(edit(ControlKey::Home, (1, 3)).observed((0, 0)));
        assert!(!edit(ControlKey::Tab, (1, 3)).observed((1, 1)));
        assert!(edit(ControlKey::Tab, (1, 3)).observed((2, 2)));
    }

    #[test]
    fn focus_loss_consumes_each_guard_without_delivering_the_suffix() {
        for key in [
            ControlKey::Home,
            ControlKey::End,
            ControlKey::Right,
            ControlKey::Tab,
            ControlKey::Delete,
        ] {
            let mut sender = Win32SendInputEmitter {
                pending: Some(edit(key, (1, 1))),
            };
            assert!(sender.emit_text("X").unwrap_err().nothing_delivered());
            assert!(sender.pending.is_none());
        }
    }

    #[test]
    fn left_between_two_selected_letters_does_not_confirm_the_edit() {
        // Select "bc" in "abcd". The caret can move left from the end
        // of the selection without reaching its start.
        let left = edit(ControlKey::Left, (1, 3));
        assert!(!left.observed((2, 2)));
        assert!(left.observed((1, 1)));
    }

    #[test]
    fn stale_edit_blocks_the_next_real_delivery_without_replaying_the_key() {
        let mut sender = Win32SendInputEmitter {
            pending: Some(edit(ControlKey::Left, (2, 2))),
        };
        sender.emit_text("").unwrap();
        assert!(sender.emit_text("\n").is_err());
        assert!(sender.pending.is_some());
        assert!(sender.emit_text("X").unwrap_err().nothing_delivered());
        assert!(sender.pending.is_none());
    }

    #[test]
    fn only_known_unicode_edit_classes_use_replace() {
        assert_eq!(edit_kind("EDIT"), Some(EditKind::Standard));
        for name in ["RichEdit20W", "RICHEDIT50W", "RichEditD2D", "RichEditD2DPT"] {
            assert_eq!(edit_kind(name), Some(EditKind::Rich));
        }
        for name in [
            "",
            "RichEdit20A",
            "RichEditCustom",
            "ComboBox",
            "UnityWndClass",
        ] {
            assert_eq!(edit_kind(name), None);
        }
    }

    fn with_hidden_edit<T>(text: &str, style: u32, run: impl FnOnce(HWND) -> T) -> (T, String) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, GetWindowTextW, WS_POPUP,
        };
        use windows_sys::core::w;

        let text: Vec<_> = text.encode_utf16().chain([0]).collect();
        // SAFETY: both strings are NUL-terminated and live through creation.
        // The hidden system EDIT needs no parent or instance.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                w!("EDIT"),
                text.as_ptr(),
                WS_POPUP | style,
                0,
                0,
                120,
                60,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        assert!(!hwnd.is_null());
        let result = run(hwnd);
        let mut buf = [0u16; 16];
        // SAFETY: this thread owns the live EDIT. The buffer holds the
        // requested number of units and the window is unused after destruction.
        let len = unsafe {
            let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            assert_ne!(DestroyWindow(hwnd), 0);
            n as usize
        };
        (result, String::from_utf16(&buf[..len]).unwrap())
    }

    #[test]
    fn compare_selection_offsets_only_when_both_fit_in_the_packed_reply() {
        let conflict = |range, packed| SelectionReply { range, packed }.contradicts_range();
        assert!(conflict((0, 0), u32::MAX));
        assert!(conflict((1, 3), 0x0002_0001));
        assert!(conflict((1, 3), 0x0003_0000));
        assert!(!conflict((0, 0), 0));
        assert!(!conflict((1, 3), 0x0003_0001));
        assert!(conflict((1, 65_535), u32::MAX));
        assert!(!conflict((65_535, 65_535), u32::MAX));
        // A standard EDIT may return truncated words for a long selection.
        assert!(!conflict((1, 65_536), 1));
        assert!(!conflict((65_537, 65_539), u32::MAX));
    }

    #[test]
    fn an_unknown_limit_or_inconsistent_selection_never_permits_a_replacement() {
        assert!(!replacement_fits(0, (0, 0), 0, 1));
        assert!(!replacement_fits(usize::MAX, (1, 2), 4, 2));
        assert!(replacement_fits(3, (1, 2), u32::MAX as usize, 2));
        assert!(!replacement_fits(3, (2, 1), 4, 1));
        assert!(!replacement_fits(3, (1, 4), 4, 1));
        assert!(!replacement_fits(3, (1, 2), 4, usize::MAX));
        assert!(replacement_fits(70_000, (1, 69_999), 4, 2));
        assert!(!replacement_fits(70_000, (1, 69_999), 4, 3));
    }

    #[test]
    fn standard_edit_counts_only_the_text_outside_the_selection() {
        use windows_sys::Win32::UI::{
            Controls::{EM_SETLIMITTEXT, EM_SETSEL},
            WindowsAndMessaging::{ES_MULTILINE, SendMessageW},
        };

        for style in [0, ES_MULTILINE as u32] {
            let (range, text) = with_hidden_edit("a😀b", style, |hwnd| {
                // SAFETY: only this thread's hidden EDIT receives these numeric messages.
                unsafe {
                    SendMessageW(hwnd, EM_SETLIMITTEXT, 4, 0);
                    SendMessageW(hwnd, EM_SETSEL, 1, 3);
                }
                check_capacity(hwnd, 2).unwrap();
                assert_eq!(check_capacity(hwnd, 3), Err(blocked(0)));
                // Resetting the limit returns different maxima for the two styles.
                // SAFETY: this is the same live EDIT.
                unsafe { SendMessageW(hwnd, EM_SETLIMITTEXT, 0, 0) };
                check_capacity(hwnd, 3).unwrap();
                selection(hwnd, EDIT_TIMEOUT_MS).unwrap()
            });
            assert_eq!(text, "a😀b");
            assert_eq!(range, (1, 3));
        }
    }

    #[test]
    fn selection_guard_recognizes_edits_across_a_surrogate_pair() {
        use windows_sys::Win32::UI::{
            Controls::EM_SETSEL,
            WindowsAndMessaging::{ES_MULTILINE, SendMessageW, WM_CHAR, WM_KEYDOWN},
        };

        for (key, message, code, expected, caret) in [
            (ControlKey::Enter, WM_CHAR, km::VK_RETURN, "a\r\nb", 3),
            (ControlKey::Backspace, WM_CHAR, km::VK_BACK, "ab", 1),
            (ControlKey::Left, WM_KEYDOWN, km::VK_LEFT, "a😀b", 1),
        ] {
            let ((before, after), text) = with_hidden_edit("a😀b", ES_MULTILINE as u32, |hwnd| {
                // SAFETY: only this thread's hidden control receives the
                // numeric messages. No global keyboard input is injected.
                unsafe { SendMessageW(hwnd, EM_SETSEL, 1, 3) };
                let before = selection(hwnd, EDIT_TIMEOUT_MS).unwrap();
                // SAFETY: the same live EDIT handles this message synchronously.
                unsafe { SendMessageW(hwnd, message, code.into(), 1) };
                (before, selection(hwnd, EDIT_TIMEOUT_MS).unwrap())
            });
            assert_eq!(before, (1, 3));
            let pending = edit(key, before);
            assert!(!pending.observed(before));
            assert_eq!(text, expected, "{key:?}");
            assert_eq!(after, (caret, caret), "{key:?}");
            assert!(pending.observed(after), "{key:?}: {after:?}");
        }
    }

    #[test]
    fn a_stale_edit_target_cannot_receive_a_commit() {
        let (result, text) = with_hidden_edit("old", 0, |hwnd| replace_selection(hwnd, "新😀"));
        assert_eq!(text, "old");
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
