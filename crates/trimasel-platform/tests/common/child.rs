use super::edit::{TestWindow, wide};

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
