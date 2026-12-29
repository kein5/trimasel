use super::edit::{TestWindow, pump, selection, wide, window_text};
use std::time::Duration;
use trimasel_platform::windows::Win32SendInputEmitter;
use trimasel_platform::{ControlKey, TextEmitter};
use windows_sys::Win32::UI::Controls::EM_SETSEL;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SendMessageW};

pub(super) fn check_order(window: &TestWindow) {
    let has_input = || window.has_input();
    let middle = Some((1, 3));
    let before_middle = Some((1, 1));
    let beginning = Some((0, 0));
    // The receiver must pump messages independently. Never pump or pause
    // between emitter calls on the sending thread.
    for (key, initial, range, expected, caret, rounds) in [
        (ControlKey::Home, "ab", None, Some("Xab"), 1, 20),
        (ControlKey::End, "ab", beginning, Some("abX"), 3, 20),
        (ControlKey::Right, "ab", beginning, Some("aXb"), 2, 20),
        (ControlKey::Tab, "ab", beginning, Some("\tXab"), 2, 20),
        (ControlKey::Delete, "ab", beginning, Some("Xb"), 1, 20),
        (ControlKey::Delete, "ab", Some((0, 1)), Some("Xb"), 1, 20),
        (ControlKey::Home, "ab", beginning, None, 0, 1),
        (ControlKey::End, "ab", None, None, 2, 1),
        (ControlKey::Right, "ab", None, None, 2, 1),
        (ControlKey::Delete, "ab", None, None, 2, 1),
        (ControlKey::Enter, "ab", None, Some("ab\r\nX"), 5, 20),
        (ControlKey::Left, "ab", None, Some("aXb"), 2, 20),
        (ControlKey::Backspace, "ab", None, Some("aX"), 2, 20),
        // Each final character occupies two UTF-16 units. Left must
        // cross the whole pair and Backspace must remove both units.
        (ControlKey::Enter, "a😀", None, Some("a😀\r\nX"), 6, 20),
        (ControlKey::Left, "a😀", None, Some("aX😀"), 2, 20),
        (ControlKey::Backspace, "a😀", None, Some("aX"), 2, 20),
        (ControlKey::Enter, "a𠮷", None, Some("a𠮷\r\nX"), 6, 20),
        (ControlKey::Left, "a𠮷", None, Some("aX𠮷"), 2, 20),
        (ControlKey::Backspace, "a𠮷", None, Some("aX"), 2, 20),
        // Delete must leave both neighbours intact, including when
        // the caret stays put and only the text length changes.
        (
            ControlKey::Delete,
            "a😀b",
            before_middle,
            Some("aXb"),
            2,
            20,
        ),
        (
            ControlKey::Delete,
            "a𠮷b",
            before_middle,
            Some("aXb"),
            2,
            20,
        ),
        (ControlKey::Delete, "a😀b", middle, Some("aXb"), 2, 20),
        (ControlKey::Delete, "a𠮷b", middle, Some("aXb"), 2, 20),
        (
            ControlKey::Delete,
            "a😀𠮷b",
            Some((1, 5)),
            Some("aXb"),
            2,
            20,
        ),
        // Select one surrogate pair between two ASCII characters.
        (ControlKey::Enter, "a😀b", middle, Some("a\r\nXb"), 4, 20),
        (ControlKey::Left, "a😀b", middle, Some("aX😀b"), 2, 20),
        (ControlKey::Backspace, "a😀b", middle, Some("aXb"), 2, 20),
        (ControlKey::Enter, "a𠮷b", middle, Some("a\r\nXb"), 4, 20),
        (ControlKey::Left, "a𠮷b", middle, Some("aX𠮷b"), 2, 20),
        (ControlKey::Backspace, "a𠮷b", middle, Some("aXb"), 2, 20),
        // None for the expected text means X must be withheld and the
        // original text preserved, even when the field is not empty.
        (ControlKey::Left, "", None, None, 0, 1),
        (ControlKey::Backspace, "", None, None, 0, 1),
        (ControlKey::Left, "ab", beginning, None, 0, 1),
        (ControlKey::Backspace, "ab", beginning, None, 0, 1),
        (ControlKey::Enter, "ab", beginning, Some("\r\nXab"), 3, 20),
    ] {
        for round in 1..=rounds {
            window.check_target(round);
            if let Some((start, end)) = range {
                Win32SendInputEmitter::new().emit_text(initial).unwrap();
                // SAFETY: the test owns this EDIT and both offsets are in bounds.
                unsafe { SendMessageW(window.hwnd, EM_SETSEL, start as usize, end as isize) };
                assert_eq!(window_text(window.hwnd), initial);
                assert_eq!(selection(window.hwnd), (start, end));
                window.check_target(round);
            }
            let target = window.hwnd as usize;
            let mut sender = std::thread::scope(|scope| {
                let worker = scope.spawn(move || {
                    let mut sender = Win32SendInputEmitter::new();
                    // SAFETY: this only queries the current foreground window.
                    assert_eq!(unsafe { GetForegroundWindow() } as usize, target);
                    if range.is_none() {
                        sender.emit_text(initial).unwrap();
                    }
                    sender.emit_control(key).unwrap();
                    let result = sender.emit_text("X");
                    if expected.is_none() {
                        assert!(result.unwrap_err().nothing_delivered());
                    } else {
                        result.unwrap();
                    }
                    sender
                });
                assert!(pump(
                    Duration::from_secs(4),
                    || assert!(has_input()),
                    || worker.is_finished()
                ));
                worker.join().unwrap()
            });
            assert!(has_input());
            assert_eq!(
                window_text(window.hwnd),
                expected.unwrap_or(initial),
                "{key:?} with {initial:?} range {range:?} round {round}"
            );
            assert_eq!(
                selection(window.hwnd),
                (caret, caret),
                "{key:?} with {initial:?} range {range:?} round {round}"
            );
            if expected.is_none() {
                // Move between a and b so a replayed editing key
                // would change the result. An empty field stays at zero.
                let (at, retried) = match initial {
                    "" => (0_u32, "X"),
                    "ab" => (1, "aXb"),
                    _ => unreachable!("missing retry expectation"),
                };
                window.check_target(round);
                // SAFETY: both offsets are within the owned EDIT.
                unsafe { SendMessageW(window.hwnd, EM_SETSEL, at as usize, at as isize) };
                assert_eq!(selection(window.hwnd), (at, at));
                window.check_target(round);
                sender.emit_text("X").unwrap();
                assert!(has_input());
                assert_eq!(window_text(window.hwnd), retried);
                assert_eq!(selection(window.hwnd), (at + 1, at + 1));
            }
            // SAFETY: the owned EDIT copies the empty string synchronously.
            unsafe {
                SendMessageW(
                    window.hwnd,
                    windows_sys::Win32::UI::WindowsAndMessaging::WM_SETTEXT,
                    0,
                    wide("").as_ptr() as isize,
                )
            };
            assert!(window_text(window.hwnd).is_empty());
        }
        println!("{key:?} with {initial:?} range {range:?}: {rounds} checks passed");
    }
    for next in [None, Some(ControlKey::Backspace), Some(ControlKey::Delete)] {
        check_focus_switch(window, next);
    }
    check_tab_navigation(window);
}

fn check_tab_navigation(window: &TestWindow) {
    use super::edit::{dispatch_with, pump_until};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsDialogMessageW, WM_SETTEXT};

    let first = window.child("EDIT");
    let second = window.child("EDIT");
    window.check_target(1);
    // SAFETY: these controls and the parent belong to the test thread.
    unsafe {
        SendMessageW(second.hwnd, WM_SETTEXT, 0, wide("cd").as_ptr() as isize);
        SetFocus(first.hwnd);
    }
    // SAFETY: query the focus of the thread that owns both controls.
    let focus = || unsafe {
        assert_eq!(GetForegroundWindow(), window.hwnd);
        let hwnd = GetFocus();
        assert!(hwnd == first.hwnd || hwnd == second.hwnd);
        hwnd
    };
    first.check_ime(1);
    second.check_ime(2);
    let mut sender = Win32SendInputEmitter::new();
    assert_eq!(focus(), first.hwnd);
    sender.emit_text("ab").unwrap();
    assert_eq!(focus(), first.hwnd);
    sender.emit_control(ControlKey::Tab).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    assert!(pump_until(
        || std::time::Instant::now() >= deadline,
        || {
            focus();
        },
        || dispatch_with(|msg| {
            // SAFETY: the test owns the parent and the dequeued message.
            unsafe { IsDialogMessageW(window.hwnd, msg) != 0 }
        })
        .is_some(),
        || focus() == second.hwnd,
    ));
    let before = selection(second.hwnd);
    assert_eq!(focus(), second.hwnd);
    assert!(sender.emit_text("X").unwrap_err().nothing_delivered());
    assert_eq!(focus(), second.hwnd);
    assert_eq!(window_text(first.hwnd), "ab");
    assert_eq!(window_text(second.hwnd), "cd");
    assert_eq!(selection(second.hwnd), before);

    // SAFETY: select an insertion point in the second owned EDIT.
    unsafe { SendMessageW(second.hwnd, EM_SETSEL, 1, 1) };
    assert_eq!(focus(), second.hwnd);
    sender.emit_text("X").unwrap();
    assert_eq!(focus(), second.hwnd);
    assert_eq!(window_text(second.hwnd), "cXd");
    assert_eq!(selection(second.hwnd), (2, 2));
    assert_eq!(window_text(first.hwnd), "ab");
    // SAFETY: restore focus to the test window before the children drop.
    unsafe { SetFocus(window.hwnd) };
    window.check_target(3);
    println!("Tab moved focus: X withheld, then retried once in the second field");
}

fn check_focus_switch(window: &TestWindow, next: Option<ControlKey>) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
    use windows_sys::Win32::UI::WindowsAndMessaging::WM_SETTEXT;

    let child = window.child("EDIT");
    let mut sender = Win32SendInputEmitter::new();
    window.check_target(1);
    sender.emit_text("ab").unwrap();
    assert_eq!(selection(window.hwnd), (2, 2));
    window.check_target(2);
    sender.emit_control(ControlKey::Left).unwrap();
    assert!(pump(
        Duration::from_secs(2),
        || assert!(window.has_input()),
        || selection(window.hwnd) == (1, 1)
    ));

    // Match the expected caret in both fields so only the target distinguishes them.
    window.check_target(3);
    // SAFETY: both controls belong to this thread and copy text synchronously.
    unsafe {
        SendMessageW(child.hwnd, WM_SETTEXT, 0, wide("cd").as_ptr() as isize);
        SetFocus(child.hwnd);
        SendMessageW(child.hwnd, EM_SETSEL, 1, 1);
    }
    let check_child = || {
        // SAFETY: query focus on the thread that owns both controls.
        unsafe {
            assert_eq!(GetForegroundWindow(), window.hwnd);
            assert_eq!(GetFocus(), child.hwnd);
        }
        child.check_ime(3);
    };
    assert_eq!(selection(child.hwnd), (1, 1));
    check_child();
    let result = match next {
        None => sender.emit_text("X"),
        Some(key) => sender.emit_control(key),
    };
    assert!(result.unwrap_err().nothing_delivered());
    // A stray injected key could still be waiting in the message queue.
    let start = std::time::Instant::now();
    assert!(pump(Duration::from_secs(2), check_child, || start
        .elapsed()
        >= Duration::from_millis(100)));
    check_child();
    assert_eq!(window_text(child.hwnd), "cd");
    assert_eq!(selection(child.hwnd), (1, 1));
    assert_eq!(window_text(window.hwnd), "ab");
    assert_eq!(selection(window.hwnd), (1, 1));
    if let Some(key) = next {
        // A fresh press must still work in the second field. The two
        // directions remove different characters at the same offset.
        let (expected, caret) = match key {
            ControlKey::Backspace => ("d", 0),
            ControlKey::Delete => ("c", 1),
            _ => unreachable!(),
        };
        check_child();
        sender.emit_control(key).unwrap();
        assert!(pump(Duration::from_secs(2), check_child, || window_text(
            child.hwnd
        ) == expected));
        assert_eq!(selection(child.hwnd), (caret, caret));
        assert_eq!(window_text(window.hwnd), "ab");
        assert_eq!(selection(window.hwnd), (1, 1));
    }
    // SAFETY: restore the owned parent for the remaining live checks.
    unsafe {
        SetFocus(window.hwnd);
        SendMessageW(window.hwnd, WM_SETTEXT, 0, wide("").as_ptr() as isize);
    }
    window.check_target(4);
    assert!(window_text(window.hwnd).is_empty());
    match next {
        None => println!("Left followed by focus switch: X withheld from both fields"),
        Some(key) => println!("{key:?} withheld after focus switch and delivered on fresh press"),
    }
}

impl TestWindow {
    pub(super) fn child(&self, name: &str) -> TestWindow {
        use windows_sys::Win32::UI::Input::Ime::ImmAssociateContext;
        use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, WS_CHILD, WS_VISIBLE};
        let empty = wide("");
        let name = wide(name);
        // SAFETY: the parent belongs to this thread and outlives the child.
        // Both strings are terminated and the system classes need no instance.
        let child = unsafe {
            CreateWindowExW(
                0,
                name.as_ptr(),
                empty.as_ptr(),
                WS_CHILD | WS_VISIBLE | windows_sys::Win32::UI::WindowsAndMessaging::WS_TABSTOP,
                0,
                0,
                200,
                32,
                self.hwnd,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        assert!(!child.is_null());
        TestWindow {
            hwnd: child,
            // SAFETY: the child belongs to this thread. Its guard restores the IME on drop.
            old_ime: unsafe { ImmAssociateContext(child, std::ptr::null_mut()) },
        }
    }
}
