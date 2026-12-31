//! Local review state. Never include queued or visible text in diagnostics.
use crate::menu::Menu;
use std::sync::mpsc::Receiver;
use trimasel_ui::{PanelButton, PanelText, PanelView, wrap_text};

pub(super) struct Reviews {
    queue: Receiver<String>,
    can_insert: bool,
    review_only: bool,
    current: Option<String>,
    lines: Vec<String>,
    page: usize,
    revision: u64,
}
impl std::fmt::Debug for Reviews {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Reviews(..)")
    }
}
impl Reviews {
    pub(super) fn new(queue: Receiver<String>, can_insert: bool) -> Self {
        Self {
            queue,
            can_insert,
            review_only: false,
            current: None,
            lines: Vec::new(),
            page: 0,
            revision: 0,
        }
    }
    pub(super) fn poll(&mut self) {
        if self.current.is_none()
            && let Ok(text) = self.queue.try_recv()
        {
            // Wrapping can hide trailing line breaks and turn tabs into spaces.
            self.review_only = text
                .chars()
                .any(|ch| ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}'));
            self.lines = wrap_text(&text, PanelText::Large.columns());
            self.current = Some(text);
            self.page = 0;
            self.revision = self.revision.wrapping_add(1);
        }
    }
    pub(super) fn visible(&self) -> bool {
        self.current.is_some()
    }
    pub(super) fn identity(&self) -> (u64, usize) {
        (self.revision, self.page)
    }
    fn last(&self, size: usize) -> usize {
        self.lines.len().saturating_sub(1) / size
    }
    fn insertion_enabled(&self, size: usize) -> bool {
        self.can_insert && !self.review_only && self.page == self.last(size)
    }
    pub(super) fn activate(&mut self, button: usize, size: usize) -> Option<String> {
        match button {
            0 if self.insertion_enabled(size) => {
                self.lines.clear();
                return self.current.take();
            }
            1 => {
                self.lines.clear();
                self.current = None;
            }
            2 => self.page = self.page.saturating_sub(1),
            3 if self.page < self.last(size) => self.page += 1,
            _ => {}
        }
        None
    }
    pub(super) fn panel(&self, menu: &Menu) -> PanelView {
        let size = menu.review_page_size();
        let last = self.last(size);
        let page = self.page.min(last);
        let next = page < last;
        PanelView {
            title: if self.review_only {
                menu.words("ASTAROT：確認のみ", "ASTAROT: review only")
            } else {
                menu.words("ASTAROT の文を確認", "Review ASTAROT text")
            }
            .into(),
            note: format!("{} / {}", page + 1, last + 1),
            lines: self
                .lines
                .iter()
                .skip(page * size)
                .take(size)
                .cloned()
                .collect(),
            text: PanelText::Large,
            buttons: vec![
                PanelButton::new(menu.words("選択中の欄に入力", "Type in focused field"))
                    .enabled(self.insertion_enabled(size)),
                PanelButton::new(menu.words("破棄", "Discard")),
                PanelButton::new(menu.words("前へ", "Previous")).enabled(page > 0),
                PanelButton::new(menu.words("次へ", "Next")).enabled(next),
            ],
            modal: true,
            ..Default::default()
        }
    }
}
