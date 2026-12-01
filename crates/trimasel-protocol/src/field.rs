//! TRIMASEL's model of the client's text field.
//!
//! The model starts from `open_keyboard`, follows TRIMASEL's own commits,
//! and is replaced by `updated_text` from `commit_ack`. It supplies the
//! conversion context (text before and after the cursor) and the text of
//! `replace_all` commits for deletions outside a composition. Positions are
//! counted in Unicode scalar values.

use crate::message::EditMode;

/// Why the field description in `open_keyboard` is not usable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldError {
    CursorOutOfRange { cursor: u32, len: usize },
    SelectionOutOfRange { selection_end: u32, len: usize },
}

impl std::fmt::Display for FieldError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::CursorOutOfRange { cursor, len } => write!(
                f,
                "cursor_pos {cursor} is beyond the end of initial_text ({len} characters)"
            ),
            Self::SelectionOutOfRange { selection_end, len } => write!(
                f,
                "selection_end {selection_end} is beyond the end of initial_text ({len} characters)"
            ),
        }
    }
}

/// Text, cursor, and selection of the client's field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldText {
    chars: Vec<char>,
    /// Start of the selection (or the cursor when nothing is selected).
    start: usize,
    /// End of the selection; equal to `start` when nothing is selected.
    end: usize,
}

impl FieldText {
    /// Builds the model from `open_keyboard` values. The cursor defaults to
    /// the end of the text; a selection runs between `cursor_pos` and
    /// `selection_end` in either order.
    pub fn new(
        text: &str,
        cursor_pos: Option<u32>,
        selection_end: Option<u32>,
    ) -> Result<Self, FieldError> {
        let chars: Vec<char> = text.chars().collect();
        let len = chars.len();
        let cursor = match cursor_pos {
            None => len,
            Some(c) if (c as usize) <= len => c as usize,
            Some(c) => return Err(FieldError::CursorOutOfRange { cursor: c, len }),
        };
        let other = match selection_end {
            None => cursor,
            Some(s) if (s as usize) <= len => s as usize,
            Some(s) => {
                return Err(FieldError::SelectionOutOfRange {
                    selection_end: s,
                    len,
                });
            }
        };
        Ok(Self {
            chars,
            start: cursor.min(other),
            end: cursor.max(other),
        })
    }

    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }

    /// Number of characters in the field.
    pub fn len(&self) -> usize {
        self.chars.len()
    }

    pub fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }

    /// The cursor (the start of the selection, if any).
    pub fn cursor(&self) -> usize {
        self.start
    }

    pub fn has_selection(&self) -> bool {
        self.start != self.end
    }

    /// Up to `max` characters right before the cursor or selection: the
    /// `preceding_text` context for conversion.
    pub fn preceding(&self, max: usize) -> String {
        let from = self.start.saturating_sub(max);
        self.chars[from..self.start].iter().collect()
    }

    /// Up to `max` characters right after the cursor or selection: the
    /// `following_text` context for conversion.
    pub fn following(&self, max: usize) -> String {
        let to = self.end.saturating_add(max).min(self.chars.len());
        self.chars[self.end..to].iter().collect()
    }

    /// Applies an insertion of `text` the way the client does for a
    /// `commit`, and returns the edit mode to send.
    pub fn insert(&mut self, text: &str) -> EditMode {
        let mode = if self.has_selection() {
            EditMode::ReplaceSelection
        } else {
            EditMode::InsertAtCursor
        };
        let new: Vec<char> = text.chars().collect();
        let n = new.len();
        self.chars.splice(self.start..self.end, new);
        self.start += n;
        self.end = self.start;
        mode
    }

    /// Deletes the selection or the character before the cursor. Returns
    /// `false` when there was nothing to delete.
    pub fn backspace(&mut self) -> bool {
        if self.has_selection() {
            self.delete_selection();
            return true;
        }
        if self.start == 0 {
            return false;
        }
        self.chars.remove(self.start - 1);
        self.start -= 1;
        self.end = self.start;
        true
    }

    /// Deletes the selection or the character after the cursor. Returns
    /// `false` when there was nothing to delete.
    pub fn delete_forward(&mut self) -> bool {
        if self.has_selection() {
            self.delete_selection();
            return true;
        }
        if self.start >= self.chars.len() {
            return false;
        }
        self.chars.remove(self.start);
        true
    }

    fn delete_selection(&mut self) {
        self.chars.drain(self.start..self.end);
        self.end = self.start;
    }

    /// Replaces the model with the client's report (`commit_ack`). A cursor
    /// beyond the end is clamped; a missing cursor means the end.
    pub fn replace(&mut self, text: &str, cursor: Option<u32>) {
        self.chars = text.chars().collect();
        let len = self.chars.len();
        self.start = cursor.map_or(len, |c| (c as usize).min(len));
        self.end = self.start;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_is_split_at_the_cursor_in_characters() {
        let f = FieldText::new("今日は晴れ。明日も", Some(6), None).unwrap();
        assert_eq!(f.preceding(100), "今日は晴れ。");
        assert_eq!(f.following(100), "明日も");
        assert_eq!(f.preceding(2), "れ。");
        assert_eq!(f.following(1), "明");
    }

    #[test]
    fn cursor_defaults_to_end_and_is_validated() {
        let f = FieldText::new("abc", None, None).unwrap();
        assert_eq!(f.cursor(), 3);
        assert_eq!(
            FieldText::new("abc", Some(4), None),
            Err(FieldError::CursorOutOfRange { cursor: 4, len: 3 })
        );
        assert!(FieldText::new("abc", Some(1), Some(9)).is_err());
    }

    #[test]
    fn selection_is_replaced_by_the_first_insert() {
        let mut f = FieldText::new("hello world", Some(11), Some(6)).unwrap();
        assert_eq!(f.preceding(100), "hello ");
        assert_eq!(f.following(100), "");
        assert_eq!(f.insert("there"), EditMode::ReplaceSelection);
        assert_eq!(f.text(), "hello there");
        assert_eq!(f.insert("!"), EditMode::InsertAtCursor);
        assert_eq!(f.text(), "hello there!");
    }

    #[test]
    fn deletions_and_replace() {
        let mut f = FieldText::new("aあb", Some(2), None).unwrap();
        assert!(f.backspace());
        assert_eq!((f.text().as_str(), f.cursor()), ("ab", 1));
        assert!(f.delete_forward());
        assert_eq!((f.text().as_str(), f.cursor()), ("a", 1));
        assert!(!f.delete_forward());
        assert!(f.backspace());
        assert!(!f.backspace());
        f.replace("xyz", Some(99));
        assert_eq!(f.cursor(), 3);
        f.replace("xyz", Some(1));
        assert_eq!(f.preceding(10), "x");
    }
}
