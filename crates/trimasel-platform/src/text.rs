//! Generic-mode text delivery boundary (design Sections 4.6 and 4.7).

use std::fmt;

/// An editing key that TRIMASEL presses in the focused window.
///
/// The keyboard controller sends these only while TRIMASEL has no
/// composition. While a composition exists, the same keys go to the
/// `ConversionEngine` instead.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ControlKey {
    Backspace,
    Enter,
    Tab,
    Left,
    Right,
    Home,
    End,
    Delete,
}

impl ControlKey {
    /// Every control key.
    pub const ALL: [ControlKey; 8] = [
        ControlKey::Backspace,
        ControlKey::Enter,
        ControlKey::Tab,
        ControlKey::Left,
        ControlKey::Right,
        ControlKey::Home,
        ControlKey::End,
        ControlKey::Delete,
    ];
}

/// Why the emitter could not confirm delivery of text or a key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EmitError {
    /// The text contains a control character, such as a line break or a
    /// tab, at `byte_offset`. Send those as a [`ControlKey`] instead.
    /// Nothing was sent.
    ControlCharacter { ch: char, byte_offset: usize },
    /// The emitter confirmed only `inserted` of `total` input events.
    /// A failed selection check can block a key before injection. A timed-out
    /// edit message may still take effect even when `inserted == 0`.
    /// On Windows, possible causes are a focused window that
    /// runs as administrator (UIPI), a secure desktop such as the UAC prompt
    /// or the lock screen, or another thread blocking input. Windows does
    /// not report which cause applies.
    Blocked {
        /// Events the OS accepted, including a recovered key release.
        inserted: usize,
        /// Expected event count, or 1 for a blocked operation before injection.
        total: usize,
        /// Length in bytes of the start of the text whose events were all
        /// accepted (0 for a control key). The caller can keep the rest.
        delivered_bytes: usize,
        /// OS error code reported with the failure, or 0 when none.
        os_code: i32,
    },
}

impl EmitError {
    /// `true` when no input was confirmed. Check the field before retrying
    /// a timed-out replacement because it may still arrive.
    pub fn nothing_delivered(&self) -> bool {
        match self {
            Self::ControlCharacter { .. } => true,
            Self::Blocked { inserted, .. } => *inserted == 0,
        }
    }
}

impl fmt::Display for EmitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ControlCharacter { ch, byte_offset } => write!(
                f,
                "text contains control character U+{:04X} at byte {byte_offset}",
                u32::from(*ch)
            ),
            Self::Blocked {
                inserted,
                total,
                os_code,
                ..
            } => write!(
                f,
                "the OS accepted {inserted} of {total} input events (OS error {os_code})"
            ),
        }
    }
}

impl std::error::Error for EmitError {}

/// Identity of the focused control and its owning thread, without field contents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FocusToken(pub usize, pub u32);

/// Types committed text and editing keys into the application that has
/// keyboard focus (Generic mode).
///
/// The Windows v1 adapter is `windows::Win32SendInputEmitter`. A Linux
/// adapter (X11, Wayland, or uinput) is not implemented yet.
///
/// Contract for every adapter:
///
/// - Input goes to whichever window has keyboard focus. The emitter never
///   changes focus, never reads or writes the clipboard (D7), and does not
///   limit the target to the SteamVR scene application (D13).
/// - One call is sent as one batch, so other input cannot land between the
///   characters of one commit.
/// - Empty text sends nothing and succeeds.
pub trait TextEmitter: Send {
    /// Used only for operations that require confirming a preview in the same window.
    fn focus_token(&self) -> Option<FocusToken> {
        None
    }

    /// Insert a confirmed single line only in the original control. A lost
    /// target cancels the action (None), without queuing the phrase for retry.
    fn emit_text_at(&mut self, target: FocusToken, text: &str) -> Option<Result<(), EmitError>> {
        (self.focus_token() == Some(target)).then(|| self.emit_text(text))
    }

    /// Types `text`. Control characters (`char::is_control`, such as `\n`
    /// or `\t`) are refused before anything is sent; send them as
    /// [`ControlKey`]s.
    fn emit_text(&mut self, text: &str) -> Result<(), EmitError>;

    /// Presses and releases `key`.
    fn emit_control(&mut self, key: ControlKey) -> Result<(), EmitError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_lists_every_key_once() {
        let keys: std::collections::HashSet<_> = ControlKey::ALL.into_iter().collect();
        assert_eq!(keys.len(), ControlKey::ALL.len());
        for key in ControlKey::ALL {
            // Exhaustive match: adding a variant without updating ALL fails
            // to compile here.
            match key {
                ControlKey::Backspace
                | ControlKey::Enter
                | ControlKey::Tab
                | ControlKey::Left
                | ControlKey::Right
                | ControlKey::Home
                | ControlKey::End
                | ControlKey::Delete => {}
            }
        }
    }

    #[test]
    fn nothing_delivered_distinguishes_zero_from_partial() {
        let zero = EmitError::Blocked {
            inserted: 0,
            total: 4,
            delivered_bytes: 0,
            os_code: 5,
        };
        let partial = EmitError::Blocked {
            inserted: 2,
            total: 4,
            delivered_bytes: 1,
            os_code: 0,
        };
        assert!(zero.nothing_delivered());
        assert!(!partial.nothing_delivered());
        assert!(
            EmitError::ControlCharacter {
                ch: '\n',
                byte_offset: 0
            }
            .nothing_delivered()
        );
    }

    #[test]
    fn display_names_the_character_and_counts() {
        let e = EmitError::ControlCharacter {
            ch: '\t',
            byte_offset: 3,
        };
        assert_eq!(
            e.to_string(),
            "text contains control character U+0009 at byte 3"
        );
        let e = EmitError::Blocked {
            inserted: 0,
            total: 6,
            delivered_bytes: 0,
            os_code: 5,
        };
        assert_eq!(
            e.to_string(),
            "the OS accepted 0 of 6 input events (OS error 5)"
        );
    }
}
