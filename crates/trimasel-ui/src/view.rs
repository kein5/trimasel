//! The view model: everything the canvas shows, independent of the
//! conversion engine and the VR runtime.

use crate::geom::Point;
use crate::layout::{
    GRID_CELLS, HitContext, Layer, MENU_ITEMS, PANEL_BUTTONS, STRIP_SLOTS, Target,
};

/// Shift key state (design Section 3.4: one-shot, double press locks).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ShiftState {
    #[default]
    Off,
    /// The next character is shifted.
    Once,
    /// Every character is shifted until Shift is pressed again.
    Locked,
}

/// How a composition segment is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SegmentLook {
    /// No conversion attribute.
    Plain,
    /// Composing or converted text that is not focused: thin underline.
    Composing,
    /// The focused conversion segment: bold underline and a highlight.
    Focused,
}

/// One segment of the composition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SegmentView {
    pub text: String,
    pub look: SegmentLook,
}

/// The preview bar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PreviewView {
    /// Text before the cursor in the target field, drawn dimmed.
    pub context: String,
    pub segments: Vec<SegmentView>,
    /// Caret position in characters within the segments.
    pub caret: Option<usize>,
}

impl PreviewView {
    pub fn is_empty(&self) -> bool {
        self.context.is_empty() && self.segments.iter().all(|s| s.text.is_empty())
    }

    pub fn has_composition(&self) -> bool {
        self.segments.iter().any(|s| !s.text.is_empty())
    }
}

/// One candidate button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CandidateView {
    pub text: String,
    pub annotation: Option<String>,
    /// The engine's focused candidate.
    pub focused: bool,
}

/// Conversion engine status shown in the top bar (design Section 3.7).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum EngineStatus {
    /// Japanese conversion is starting.
    #[default]
    Starting,
    /// Japanese conversion works.
    Ready,
    /// Japanese conversion is unavailable; typing goes in directly.
    Direct,
}

/// Where committed text goes (the mode badge).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DeliveryMode {
    /// To the focused window (Generic mode).
    #[default]
    Generic,
    /// To an application that speaks TRIMASEL's local protocol.
    Astarot,
}

/// Placement mode label.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PlacementView {
    #[default]
    Playspace,
    Head,
    Hand,
}

/// A laser cursor drawn on the canvas (desktop preview and snapshots only;
/// in VR the cursors are separate small overlays).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reticle {
    /// `0` left hand, `1` right hand.
    pub hand: usize,
    pub point: Point,
}

/// Which side of the `英 / あ` key matches the word being typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WordSide {
    /// The word stays as typed (`英`).
    Latin,
    /// The word becomes Japanese (`あ`).
    Japanese,
}

/// How a panel button is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ButtonLook {
    #[default]
    Normal,
    /// The action the panel suggests.
    Primary,
    /// An action that deletes something.
    Danger,
    /// A switch that is on.
    On,
}

/// A button of a panel.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PanelButton {
    pub label: String,
    /// Second, smaller line (for example the state of a switch). Shown on
    /// menu items only.
    pub detail: String,
    pub look: ButtonLook,
    /// A disabled button is drawn dimmed and does not react.
    pub enabled: bool,
}

impl PanelButton {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            detail: String::new(),
            look: ButtonLook::Normal,
            enabled: true,
        }
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }

    pub fn look(mut self, look: ButtonLook) -> Self {
        self.look = look;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

/// Text size of a panel's lines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PanelText {
    /// Questions and notices.
    #[default]
    Large,
    /// Long texts (licenses, the download details).
    Small,
}

impl PanelText {
    /// Font size in canvas pixels.
    pub fn size(self) -> f32 {
        match self {
            Self::Large => 30.0,
            Self::Small => 22.0,
        }
    }

    /// Distance between two lines.
    pub fn line_height(self) -> f32 {
        match self {
            Self::Large => 46.0,
            Self::Small => 30.0,
        }
    }

    /// Lines that fit into a body of `body_height` pixels.
    pub fn lines(self, body_height: f32) -> usize {
        (body_height / self.line_height()).floor().max(1.0) as usize
    }

    /// Half-width columns per line; wrap texts to this with
    /// [`wrap_text`]. A full-width character takes two columns.
    pub fn columns(self) -> usize {
        match self {
            Self::Large => 92,
            Self::Small => 124,
        }
    }
}

/// A panel over the keyboard: the menu, a question, a notice, or a text to
/// read. It covers everything below the top bar.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PanelView {
    pub title: String,
    /// Short note at the right end of the title row (for example the page
    /// number).
    pub note: String,
    /// Text lines, already wrapped ([`wrap_text`]); lines that do not fit
    /// are not drawn.
    pub lines: Vec<String>,
    pub text: PanelText,
    /// Large choices (up to [`MENU_ITEMS`]). A panel with items shows no
    /// lines.
    pub items: Vec<PanelButton>,
    /// Bottom row (up to [`PANEL_BUTTONS`]); an empty label leaves a gap.
    pub buttons: Vec<PanelButton>,
    /// The panel waits for one of its buttons: the menu button in the top
    /// bar does not close it.
    pub modal: bool,
}

fn enabled_mask(buttons: &[PanelButton], limit: usize) -> u8 {
    buttons
        .iter()
        .take(limit)
        .enumerate()
        .filter(|(_, b)| b.enabled && !b.label.is_empty())
        .fold(0, |mask, (i, _)| mask | (1 << i))
}

/// Display width of `c` in half-width columns.
pub(crate) fn columns_of(c: char) -> usize {
    match c {
        // Combining kana marks and variation selectors stay with the preceding character.
        '\u{3099}' | '\u{309a}' | '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}' => 0,
        '\u{0}'..='\u{7f}' | '\u{ff61}'..='\u{ff9f}' => 1,
        _ => 2,
    }
}

/// Display width of `text` in half-width columns.
pub(crate) fn text_columns(text: &str) -> usize {
    text.chars().map(columns_of).sum()
}

/// Builds wrapped lines for [`wrap_text`].
struct Wrapper {
    columns: usize,
    lines: Vec<String>,
    line: String,
    width: usize,
}

impl Wrapper {
    /// Adds a run that should stay on one line when it fits.
    fn word(&mut self, word: &str) {
        let width: usize = word.chars().map(columns_of).sum();
        if self.width + width > self.columns {
            if self.line.bytes().all(|b| b == b' ') {
                self.width = self.columns.saturating_sub(width);
                self.line.truncate(self.width);
            } else {
                self.end_line();
            }
        }
        let mut chars = word.chars().peekable();
        while let Some(c) = chars.next() {
            let w = columns_of(c);
            let has_mark = matches!(c, '\u{ff66}'..='\u{ff9d}')
                && matches!(chars.peek(), Some('\u{ff9e}' | '\u{ff9f}'));
            if self.width + w + usize::from(has_mark) > self.columns {
                self.end_line();
            }
            self.line.push(c);
            self.width += w;
        }
    }

    fn space(&mut self) {
        if self.width < self.columns {
            self.line.push(' ');
            self.width += 1;
        }
    }

    fn end_line(&mut self) {
        self.lines.push(self.line.trim_end().to_owned());
        self.line.clear();
        self.width = 0;
    }
}

/// Wraps `text` into lines of at most `columns` half-width columns. Line
/// breaks in `text` are kept; words separated by spaces stay whole when
/// they fit, and text without spaces (Japanese) breaks between characters.
pub fn wrap_text(text: &str, columns: usize) -> Vec<String> {
    let mut wrapper = Wrapper {
        columns: columns.max(2),
        lines: Vec::new(),
        line: String::new(),
        width: 0,
    };
    for paragraph in text.lines() {
        let paragraph = paragraph.trim_end().replace('\t', "    ");
        let mut word = String::new();
        for c in paragraph.chars() {
            if c == ' ' || columns_of(c) != 1 {
                wrapper.word(&word);
                word.clear();
                if c == ' ' {
                    wrapper.space();
                } else {
                    wrapper.word(c.encode_utf8(&mut [0; 4]));
                }
            } else {
                word.push(c);
            }
        }
        wrapper.word(&word);
        wrapper.end_line();
    }
    wrapper.lines
}

/// Everything the keyboard canvas shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeyboardView {
    pub layer: Layer,
    pub phrases_available: bool,
    pub kana: Option<crate::kana::KanaPage>,
    pub can_toggle_kana: bool,
    pub palette: crate::layout::Palette,
    pub shift: ShiftState,
    pub grid_open: bool,
    /// Hovered element per hand (index 0 left, 1 right).
    pub hover: [Option<Target>; 2],
    /// Press-locked element per hand.
    pub pressed: [Option<Target>; 2],
    pub preview: PreviewView,
    /// Candidates of the current page.
    pub candidates: Vec<CandidateView>,
    /// `true` while unshifted digit keys on the letter layer pick candidates
    /// (conversion is active).
    pub digits_select: bool,
    /// The draft was kept when the keyboard was closed (D6).
    pub draft_kept: bool,
    pub engine: EngineStatus,
    pub delivery: DeliveryMode,
    pub placement: PlacementView,
    pub reticles: Vec<Reticle>,
    /// Keys are typed as they are and nothing is remembered (a password
    /// field, or the switch in the menu).
    pub private: bool,
    /// Side of the `英 / あ` key that matches the word being typed.
    pub word: Option<WordSide>,
    /// The open panel, if any.
    pub panel: Option<PanelView>,
}

impl KeyboardView {
    /// `More` is shown even for a single candidate so its full text can be read.
    pub fn more_enabled(&self) -> bool {
        self.grid_open || !self.candidates.is_empty()
    }

    /// What the laser can hit in this state.
    pub fn hit_context(&self) -> HitContext {
        HitContext {
            kana: self.kana,
            can_toggle_kana: self.can_toggle_kana,
            palette: self.palette,
            phrases_available: self.phrases_available,
            strip_candidates: if self.grid_open {
                0
            } else {
                self.candidates.len().min(STRIP_SLOTS)
            },
            more_enabled: self.more_enabled(),
            grid_open: self.grid_open,
            grid_candidates: self.candidates.len().min(GRID_CELLS),
            panel_open: self.panel.is_some(),
            menu_items: self
                .panel
                .as_ref()
                .map_or(0, |p| enabled_mask(&p.items, MENU_ITEMS)),
            panel_buttons: self
                .panel
                .as_ref()
                .map_or(0, |p| enabled_mask(&p.buttons, PANEL_BUTTONS)),
            menu_locked: self.panel.as_ref().is_some_and(|p| p.modal),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapping_keeps_words_and_breaks_japanese_between_characters() {
        assert_eq!(
            wrap_text("the quick brown fox", 10),
            ["the quick", "brown fox"]
        );
        // Full-width characters take two columns each.
        assert_eq!(wrap_text("日本語の文章です", 8), ["日本語の", "文章です"]);
        assert_eq!(wrap_text("か\u{3099}A", 2), ["か\u{3099}", "A"]);
        assert_eq!(wrap_text("は\u{309a}ん", 2), ["は\u{309a}", "ん"]);
        assert_eq!(text_columns("か\u{3099}は\u{309a}"), text_columns("がぱ"));
        assert_eq!(wrap_text("葛\u{e0100}城", 2), ["葛\u{e0100}", "城"]);
        assert_eq!(wrap_text("❤\u{fe0f}A", 2), ["❤\u{fe0f}", "A"]);
        assert_eq!(text_columns("゛゜ﾞﾟ"), 6);
        assert_eq!(wrap_text("ｱｶﾞｲ", 2), ["ｱ", "ｶﾞ", "ｲ"]);
        assert_eq!(wrap_text("ｱｲﾊﾟﾝ", 3), ["ｱｲ", "ﾊﾟﾝ"]);
        assert_eq!(wrap_text("ｶﾞﾊﾟ", 2), ["ｶﾞ", "ﾊﾟ"]);
        assert_eq!(text_columns("ｶﾞﾊﾟ"), 4);
        for columns in [PanelText::Large.columns(), PanelText::Small.columns()] {
            let prefix = "ｱ".repeat(columns - 1);
            assert_eq!(
                wrap_text(&format!("{prefix}ｶﾞ"), columns),
                [prefix, "ｶﾞ".into()]
            );
        }
        // Line breaks and empty lines are kept; tabs become spaces.
        assert_eq!(wrap_text("a\n\n\tb", 10), ["a", "", "    b"]);
        assert_eq!(wrap_text("\tmodel", 6), [" model"]);
        assert_eq!(wrap_text("    license", 7), ["license"]);
        assert_eq!(wrap_text("\t日本", 4), ["  日", "本"]);
        assert_eq!(wrap_text("\tabcdef", 4), ["abcd", "ef"]);
        // A word longer than a line is cut, never dropped.
        assert_eq!(wrap_text("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(wrap_text("SHA-256 を確認", 9), ["SHA-256", "を確認"]);
        assert!(wrap_text("", 10).is_empty());
        for line in wrap_text(
            "Permission is hereby granted, free of charge, to any person 入手した人に",
            20,
        ) {
            assert!(line.chars().map(columns_of).sum::<usize>() <= 20, "{line}");
        }
    }

    #[test]
    fn only_enabled_panel_parts_react() {
        let view = KeyboardView {
            panel: Some(PanelView {
                items: vec![
                    PanelButton::new("a"),
                    PanelButton::new("b").enabled(false),
                    PanelButton::new("c"),
                ],
                buttons: vec![PanelButton::new(""), PanelButton::new("ok")],
                ..PanelView::default()
            }),
            ..KeyboardView::default()
        };
        let ctx = view.hit_context();
        assert!(ctx.panel_open);
        assert_eq!(ctx.menu_items, 0b101);
        assert_eq!(ctx.panel_buttons, 0b10);
        assert!(!ctx.menu_locked);
        let modal = KeyboardView {
            panel: Some(PanelView {
                modal: true,
                ..PanelView::default()
            }),
            ..KeyboardView::default()
        };
        assert!(modal.hit_context().menu_locked);
        assert_eq!(PanelText::Small.lines(300.0), 10);
    }
}
