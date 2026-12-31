//! The display list: a font-independent description of one canvas frame.
//!
//! [`build_scene`] turns a [`KeyboardView`] into a [`Scene`]; the renderer
//! rasterizes it. Text is placed in boxes, so the scene does not depend on
//! font metrics and its text snapshot is identical on every machine.

use std::fmt::Write as _;

use crate::geom::{Color, Point, Rect};
use crate::kana::{FlickDirection, KanaLayout, KanaModifier, KanaPage};
use crate::layout::{
    GRID_CELLS, KeyKind, Layer, Layout, MENU_ITEMS, PANEL_BUTTONS, STRIP_SLOTS, Target,
};
use crate::theme::{Strings, Theme};
use crate::view::{
    ButtonLook, DeliveryMode, EngineStatus, KeyboardView, PanelButton, PanelView, PlacementView,
    SegmentLook, ShiftState, WordSide, columns_of, text_columns,
};

/// Horizontal text alignment inside its box (text is centered vertically).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// Single-style text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub size: f32,
    pub weight: u16,
    pub color: Color,
    pub align: Align,
    /// Shrink (down to 60 %) to fit the box width, then shorten centered labels.
    pub fit: bool,
}

/// Underline of a span.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Underline {
    None,
    Thin,
    Bold,
}

/// A run of text inside a [`Item::Spans`] item.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub text: String,
    pub color: Color,
    pub underline: Underline,
    pub background: Option<Color>,
}

/// One drawing command.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Fill {
        rect: Rect,
        radius: f32,
        color: Color,
    },
    Stroke {
        rect: Rect,
        radius: f32,
        color: Color,
        width: f32,
    },
    Text {
        rect: Rect,
        text: String,
        style: TextStyle,
    },
    /// Mixed-style text on one line (the preview bar). When it is wider
    /// than its box, follow the editing position or focused segment.
    Spans {
        rect: Rect,
        spans: Vec<Span>,
        size: f32,
        weight: u16,
        /// Caret position in characters over all spans, and its color.
        caret: Option<(usize, Color)>,
    },
    Circle {
        center: Point,
        radius: f32,
        fill: Option<Color>,
        stroke: Option<(Color, f32)>,
    },
}

/// A complete frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Scene {
    pub width: u32,
    pub height: u32,
    pub background: Color,
    pub items: Vec<Item>,
}

fn r(rect: &Rect) -> String {
    format!("{:.1},{:.1} {:.1}x{:.1}", rect.x, rect.y, rect.w, rect.h)
}

impl Scene {
    /// Deterministic text form for snapshot tests.
    pub fn snapshot(&self) -> String {
        let mut s = format!(
            "scene {}x{} bg {}\n",
            self.width,
            self.height,
            self.background.hex()
        );
        for item in &self.items {
            match item {
                Item::Fill {
                    rect,
                    radius,
                    color,
                } => {
                    let _ = writeln!(s, "fill {} r{radius:.0} {}", r(rect), color.hex());
                }
                Item::Stroke {
                    rect,
                    radius,
                    color,
                    width,
                } => {
                    let _ = writeln!(
                        s,
                        "stroke {} r{radius:.0} {} w{width:.0}",
                        r(rect),
                        color.hex()
                    );
                }
                Item::Text { rect, text, style } => {
                    let _ = writeln!(
                        s,
                        "text {} s{:.0} w{} {} {:?}{} {text:?}",
                        r(rect),
                        style.size,
                        style.weight,
                        style.color.hex(),
                        style.align,
                        if style.fit { " fit" } else { "" }
                    );
                }
                Item::Spans {
                    rect,
                    spans,
                    size,
                    weight,
                    caret,
                } => {
                    let _ = write!(s, "spans {} s{size:.0} w{weight}", r(rect));
                    if let Some((at, c)) = caret {
                        let _ = write!(s, " caret {at} {}", c.hex());
                    }
                    s.push('\n');
                    for span in spans {
                        let _ = writeln!(
                            s,
                            "  span {} {:?}{} {:?}",
                            span.color.hex(),
                            span.underline,
                            span.background
                                .map(|b| format!(" bg {}", b.hex()))
                                .unwrap_or_default(),
                            span.text
                        );
                    }
                }
                Item::Circle {
                    center,
                    radius,
                    fill,
                    stroke,
                } => {
                    let _ = write!(s, "circle {:.1},{:.1} r{radius:.1}", center.x, center.y);
                    if let Some(f) = fill {
                        let _ = write!(s, " fill {}", f.hex());
                    }
                    if let Some((c, w)) = stroke {
                        let _ = write!(s, " stroke {} w{w:.0}", c.hex());
                    }
                    s.push('\n');
                }
            }
        }
        s
    }
}

/// Visual state of one interactive element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Interaction {
    Idle,
    Hover(usize),
    Pressed(usize),
}

fn interaction(view: &KeyboardView, t: Target) -> (Interaction, Option<usize>) {
    let pressed = (0..2).find(|&h| view.pressed[h] == Some(t));
    // On a flick pad only the selected letter lights up.
    if let Some(h) = pressed
        && !matches!(t, Target::FlickPad(..))
    {
        return (Interaction::Pressed(h), None);
    }
    let hovers: Vec<usize> = (0..2).filter(|&h| view.hover[h] == Some(t)).collect();
    match hovers.as_slice() {
        [] => (Interaction::Idle, None),
        [h] => (Interaction::Hover(*h), None),
        [a, b, ..] => (Interaction::Hover(*a), Some(*b)),
    }
}

struct Builder<'a> {
    layout: &'a Layout,
    theme: &'a Theme,
    strings: &'a Strings,
    view: &'a KeyboardView,
    items: Vec<Item>,
}

impl Builder<'_> {
    fn fill(&mut self, rect: Rect, radius: f32, color: Color) {
        self.items.push(Item::Fill {
            rect,
            radius,
            color,
        });
    }

    fn stroke(&mut self, rect: Rect, radius: f32, color: Color, width: f32) {
        self.items.push(Item::Stroke {
            rect,
            radius,
            color,
            width,
        });
    }

    fn text(&mut self, rect: Rect, text: &str, size: f32, color: Color, align: Align, fit: bool) {
        if text.is_empty() {
            return;
        }
        self.items.push(Item::Text {
            rect,
            text: text.to_owned(),
            style: TextStyle {
                size,
                weight: self.theme.legend_weight,
                color,
                align,
                fit,
            },
        });
    }

    /// Draws a button cap and returns the legend color to use on it.
    fn button(&mut self, t: Target, base: Color, radius: f32) -> Color {
        let cap = self.layout.cap_rect(t);
        let (state, second) = interaction(self.view, t);
        let theme = self.theme;
        match state {
            Interaction::Idle => {
                self.fill(cap, radius, base);
                theme.legend
            }
            Interaction::Hover(h) => {
                self.fill(cap, radius, theme.hover_fill);
                self.stroke(cap.inflate(-2.0, -2.0), radius, theme.hand[h], 4.0);
                if let Some(h2) = second {
                    // Keep the second outline clear of the top and bottom vowels.
                    let offset = if matches!(t, Target::FlickPad(..)) {
                        2.5
                    } else {
                        -7.0
                    };
                    self.stroke(cap.inflate(offset, offset), radius, theme.hand[h2], 3.0);
                }
                theme.legend
            }
            Interaction::Pressed(h) => {
                self.fill(cap, radius, theme.hand[h]);
                theme.legend_on_hand
            }
        }
    }

    fn secondary(&self, target: Target) -> Color {
        match interaction(self.view, target).0 {
            Interaction::Idle => self.theme.legend_dim,
            Interaction::Hover(_) => self.theme.legend_soft,
            Interaction::Pressed(_) => self.theme.legend_on_hand,
        }
    }

    fn top_bar(&mut self) {
        let (l, theme, strings, view) = (self.layout, self.theme, self.strings, self.view);
        // Mode badge and engine status.
        let status = l.status;
        let badge = Rect::new(status.x, status.y + 8.0, 112.0, status.h - 16.0);
        self.fill(badge, 20.0, theme.key_action);
        let mode = match view.delivery {
            DeliveryMode::Generic => &strings.mode_generic,
            DeliveryMode::Astarot => &strings.mode_astarot,
        };
        self.text(
            badge,
            mode,
            theme.small_size,
            theme.legend,
            Align::Center,
            true,
        );
        let (dot, label) = match view.engine {
            // Private typing never uses conversion, whatever its state is.
            _ if view.private => (theme.status_private, &strings.private_status),
            EngineStatus::Starting => (theme.status_starting, &strings.engine_starting),
            EngineStatus::Ready => (theme.status_ready, &strings.engine_ready),
            EngineStatus::Direct if view.kana.is_some() => {
                (theme.status_direct, &strings.kana_direct)
            }
            EngineStatus::Direct => (theme.status_direct, &strings.engine_direct),
        };
        self.items.push(Item::Circle {
            center: Point::new(badge.right() + 22.0, status.y + status.h / 2.0),
            radius: 9.0,
            fill: Some(dot),
            stroke: None,
        });
        let label_rect = Rect::new(
            badge.right() + 40.0,
            status.y,
            status.right() - badge.right() - 40.0,
            status.h,
        );
        self.text(
            label_rect,
            label,
            theme.small_size,
            theme.legend,
            Align::Left,
            true,
        );

        self.button(Target::DragBar, theme.panel, 24.0);
        self.text(
            l.cap_rect(Target::DragBar),
            &strings.drag_bar,
            theme.small_size,
            self.secondary(Target::DragBar),
            Align::Center,
            true,
        );
        if view.panel.as_ref().is_some_and(|p| p.modal) {
            // A notice waits for its answer; the menu is not available.
            let cap = l.cap_rect(Target::Menu);
            self.fill(cap, 12.0, theme.key_disabled);
            self.text(
                cap,
                &strings.menu,
                theme.small_size,
                theme.legend_dim,
                Align::Center,
                true,
            );
        } else {
            let menu_open = view.panel.is_some();
            let c = self.button(
                Target::Menu,
                if menu_open {
                    theme.key_active
                } else {
                    theme.key_action
                },
                12.0,
            );
            self.text(
                l.cap_rect(Target::Menu),
                if menu_open {
                    &strings.menu_close
                } else {
                    &strings.menu
                },
                theme.small_size,
                c,
                Align::Center,
                true,
            );
        }
        let placement = match view.placement {
            PlacementView::Playspace => &strings.placement_playspace,
            PlacementView::Head => &strings.placement_head,
            PlacementView::Hand => &strings.placement_hand,
        };
        for (t, label) in [
            (Target::Placement, placement),
            (Target::Recenter, &strings.recenter),
            (Target::Close, &strings.close),
        ] {
            let c = self.button(t, theme.key_action, 12.0);
            self.text(
                l.cap_rect(t),
                label,
                theme.small_size,
                c,
                Align::Center,
                true,
            );
        }
    }

    fn preview(&mut self) {
        let (l, theme, strings, view) = (self.layout, self.theme, self.strings, self.view);
        let rect = l.preview;
        self.fill(rect, 14.0, theme.panel);
        let mut text_right = rect.right() - 24.0;
        if view.draft_kept {
            let chip = Rect::new(rect.right() - 236.0, rect.y + 14.0, 220.0, 40.0);
            self.fill(chip, 20.0, theme.chip_draft);
            self.text(
                chip,
                &strings.draft_kept,
                theme.small_size,
                theme.legend,
                Align::Center,
                true,
            );
            text_right = chip.x - 16.0;
        }
        let text_rect = Rect::new(rect.x + 24.0, rect.y, text_right - rect.x - 24.0, rect.h);
        let p = &view.preview;
        if p.is_empty() {
            self.text(
                text_rect,
                if view.private {
                    &strings.private_hint
                } else if view.kana.is_some_and(|p| p.layout == KanaLayout::Flick) {
                    &strings.flick_hint
                } else if view.kana.is_some() {
                    &strings.kana_hint
                } else {
                    &strings.empty_hint
                },
                32.0,
                theme.legend_dim,
                Align::Left,
                true,
            );
            return;
        }
        let mut spans = Vec::new();
        if !p.context.is_empty() {
            spans.push(Span {
                text: p.context.clone(),
                color: theme.legend_dim,
                underline: Underline::None,
                background: None,
            });
        }
        for seg in &p.segments {
            let (underline, background) = match seg.look {
                SegmentLook::Plain => (Underline::None, None),
                SegmentLook::Composing => (Underline::Thin, None),
                SegmentLook::Focused => (Underline::Bold, Some(theme.focused_segment)),
            };
            spans.push(Span {
                text: seg.text.clone(),
                color: theme.legend,
                underline,
                background,
            });
        }
        let caret = p.caret.map(|c| {
            let segment_chars = p.segments.iter().map(|seg| seg.text.chars().count()).sum();
            (
                p.context.chars().count() + c.min(segment_chars),
                theme.caret,
            )
        });
        self.items.push(Item::Spans {
            rect: text_rect,
            spans,
            size: theme.preview_size,
            weight: theme.legend_weight,
            caret,
        });
    }

    fn candidate_cell(&mut self, t: Target, number: usize, index: usize, size: f32) {
        let (l, theme, view) = (self.layout, self.theme, self.view);
        let Some(cand) = view.candidates.get(index) else {
            return;
        };
        let cap = l.cap_rect(t);
        let color = self.button(t, theme.key, 12.0);
        if cand.focused && interaction(view, t).0 == Interaction::Idle {
            self.stroke(cap.inflate(-2.0, -2.0), 12.0, theme.focus, 3.0);
        }
        let number_color = self.secondary(t);
        self.text(
            Rect::new(cap.x + 10.0, cap.y + 4.0, 40.0, 26.0),
            &number.to_string(),
            theme.small_size,
            number_color,
            Align::Left,
            false,
        );
        let note = Rect::new(cap.x + 8.0, cap.bottom() - 26.0, cap.w - 16.0, 22.0);
        let annotation = cand.annotation.as_deref().filter(|a| !a.is_empty());
        let body = if matches!(t, Target::Candidate(_)) && annotation.is_some() {
            // Leave room for the number on the left and the note below.
            Rect::new(
                cap.x + 32.0,
                cap.y + 8.0,
                cap.w - 44.0,
                note.y - cap.y - 8.0,
            )
        } else {
            Rect::new(cap.x + 12.0, cap.y + 14.0, cap.w - 24.0, cap.h - 20.0)
        };
        self.text(body, &cand.text, size, color, Align::Center, true);
        if let Some(a) = annotation {
            self.text(note, a, 16.0, number_color, Align::Right, true);
        }
    }

    fn candidates(&mut self) {
        let (l, theme, strings, view) = (self.layout, self.theme, self.strings, self.view);
        self.fill(l.strip, 14.0, theme.panel);
        if view.grid_open {
            self.candidate_detail();
        } else {
            for slot in 0..STRIP_SLOTS.min(view.candidates.len()) {
                self.candidate_cell(
                    Target::Candidate(slot),
                    slot + 1,
                    slot,
                    theme.candidate_size,
                );
            }
        }
        let shortcut = if view.phrases_available {
            Some((Target::OpenPhrases, &strings.phrases))
        } else if let Some(page) = view.kana
            && view.can_toggle_kana
        {
            let label = match page.layout {
                KanaLayout::Gojuon => &strings.flick,
                KanaLayout::Flick => &strings.kana,
            };
            Some((Target::ToggleFlick, label))
        } else {
            None
        };
        if let Some((t, label)) = shortcut {
            let color = self.button(t, theme.key_action, 12.0);
            self.text(
                l.cap_rect(t),
                label,
                theme.action_size,
                color,
                Align::Center,
                true,
            );
        }
        if view.palette == crate::layout::Palette::Available || view.can_toggle_kana {
            let (t, label) = if view.palette == crate::layout::Palette::Available {
                (Target::OpenPalette, &strings.palette)
            } else if view.kana.is_some() {
                (Target::ToggleKana, &strings.letters)
            } else {
                (Target::ToggleKana, &strings.kana)
            };
            let color = self.button(t, theme.key_action, 12.0);
            self.text(
                l.cap_rect(t),
                label,
                theme.action_size,
                color,
                Align::Center,
                true,
            );
        } else if view.more_enabled() {
            let c = self.button(Target::More, theme.key_action, 12.0);
            let label = if view.grid_open {
                &strings.less
            } else {
                &strings.more
            };
            self.text(
                l.cap_rect(Target::More),
                label,
                theme.small_size,
                c,
                Align::Center,
                true,
            );
        }
    }

    /// The strip is free while the grid covers the keys. A locked press
    /// takes precedence over either laser, then the engine's focus.
    fn candidate_detail(&mut self) {
        let view = self.view;
        let index = view
            .pressed
            .iter()
            .chain(&view.hover)
            .find_map(|target| match target {
                Some(Target::GridCell(i)) if *i < view.candidates.len() => Some(*i),
                _ => None,
            })
            .or_else(|| view.candidates.iter().position(|c| c.focused))
            .unwrap_or(0);
        let Some(candidate) = view.candidates.get(index) else {
            return;
        };
        let strip = self.layout.strip;
        let x = strip.x + 64.0;
        let width = self.layout.more.x - x - 16.0;
        self.text(
            Rect::new(strip.x, strip.y, 64.0, strip.h),
            &(index + 1).to_string(),
            self.theme.small_size,
            self.theme.legend_soft,
            Align::Center,
            false,
        );
        let count = candidate.text.chars().count();
        // Balance full-width characters across lines. Start a new row
        // before the renderer would need to shorten the detail itself.
        let mut rows = 1;
        while rows < count
            && count.div_ceil(rows) as f32
                * self.theme.candidate_size.min(strip.h * 0.75 / rows as f32)
                * 0.6
                > width
        {
            rows += 1;
        }
        let height = strip.h / rows as f32;
        let size = self.theme.candidate_size.min(height * 0.75);
        let mut chars = candidate.text.chars().peekable();
        for row in 0..rows {
            let mut line: String = chars.by_ref().take(count.div_ceil(rows)).collect();
            while let Some(mark) = chars.next_if(|&c| {
                columns_of(c) == 0
                    || (matches!(c, '\u{ff9e}' | '\u{ff9f}')
                        && matches!(line.chars().next_back(), Some('\u{ff66}'..='\u{ff9d}')))
            }) {
                line.push(mark);
            }
            self.text(
                Rect::new(x, strip.y + row as f32 * height, width, height),
                &line,
                size,
                self.theme.legend,
                Align::Center,
                true,
            );
        }
    }

    fn palette(&mut self) {
        for i in 0..GRID_CELLS {
            let t = Target::PaletteCell(i);
            let (label, base) = match crate::layout::PALETTE.get(i) {
                Some(text) => (*text, self.theme.key),
                None => (self.strings.letters.as_str(), self.theme.key_action),
            };
            let color = self.button(t, base, 12.0);
            self.text(
                self.layout.cap_rect(t),
                label,
                self.theme.key_size,
                color,
                Align::Center,
                true,
            );
        }
    }

    fn grid(&mut self) {
        let (l, theme) = (self.layout, self.theme);
        self.fill(l.keys_area, 14.0, theme.panel);
        for cell in 0..GRID_CELLS.min(self.view.candidates.len()) {
            self.candidate_cell(
                Target::GridCell(cell),
                cell + 1,
                cell,
                theme.candidate_size + 4.0,
            );
        }
    }

    fn key_label(&self, kind: KeyKind) -> (String, f32) {
        let (theme, strings, view) = (self.theme, self.strings, self.view);
        let composing = !view.preview.segments.is_empty();
        match kind {
            KeyKind::Char { base, shifted } => {
                let c = if view.shift == ShiftState::Off || view.layer == Layer::Symbols {
                    base
                } else {
                    shifted
                };
                (c.to_string(), theme.key_size)
            }
            KeyKind::Shift => (strings.shift.clone(), theme.action_size),
            KeyKind::KanaModifier(modifier) => {
                let label = match modifier {
                    KanaModifier::Voiced => &strings.voiced,
                    KanaModifier::SemiVoiced => &strings.semi_voiced,
                    KanaModifier::Small => &strings.small_kana,
                };
                (label.clone(), theme.action_size)
            }
            KeyKind::Backspace if view.kana.is_some() => {
                (strings.kana_backspace.clone(), theme.action_size)
            }
            KeyKind::Space if view.kana.is_some() => (
                if composing {
                    &strings.kana_convert
                } else {
                    &strings.kana_space
                }
                .clone(),
                theme.action_size,
            ),
            KeyKind::Enter if view.kana.is_some() => (
                if composing {
                    strings.kana_commit.clone()
                } else {
                    "Enter".into()
                },
                theme.action_size,
            ),
            KeyKind::Backspace => (strings.backspace.clone(), theme.action_size),
            KeyKind::Space => (strings.space.clone(), theme.action_size),
            KeyKind::Enter => (strings.enter.clone(), theme.action_size),
            KeyKind::Symbols => match view.layer {
                Layer::Letters => (strings.symbols.clone(), theme.action_size),
                Layer::Symbols => (strings.letters.clone(), theme.action_size),
            },
            KeyKind::WordOverride => (strings.word_override.clone(), theme.action_size),
            KeyKind::Left => ("←".into(), theme.key_size),
            KeyKind::Right => ("→".into(), theme.key_size),
            KeyKind::Clear => (strings.clear.clone(), theme.action_size),
        }
    }

    fn keys(&mut self) {
        let (l, theme, view) = (self.layout, self.theme, self.view);
        if let Some(page) = view.kana {
            if page.layout == KanaLayout::Flick {
                for pad in 0..l.flick.len() {
                    self.flick_pad(page, pad);
                }
            }
            for i in 0..l.kana.len() {
                if page.layout == KanaLayout::Flick && !matches!(i % crate::kana::COLUMNS, 0 | 11) {
                    continue;
                }
                let t = Target::KanaCell(i);
                if let Some(kind) = page.key(i) {
                    self.key(t, kind);
                } else if page.modifier.is_some() {
                    self.fill(l.cap_rect(t), 12.0, theme.key_disabled);
                }
            }
            return;
        }
        for (i, slot) in l.keys.iter().enumerate() {
            self.key(Target::Key(i), slot.kind(view.layer));
        }
    }

    fn flick_pad(&mut self, page: KanaPage, pad: usize) {
        let t = Target::FlickPad(pad, None);
        let cap = self.layout.cap_rect(t);
        let theme = self.theme;
        if !page.has_flick_pad(pad) {
            self.fill(cap, 12.0, theme.key_disabled);
            return;
        }
        self.button(t, theme.key, 12.0);
        let center = cap.center();
        for direction in FlickDirection::ALL {
            let Some(ch) = page.flick_char(pad, direction) else {
                continue;
            };
            let rect = self.layout.flick_legend(pad, direction);
            let (size, mut color) = if direction == FlickDirection::Center {
                (36., theme.legend)
            } else {
                (28., theme.legend_soft)
            };
            let selected = Target::FlickPad(pad, Some(direction));
            let hands = self.view.pressed.map(|p| p == Some(selected));
            if let Some(h) = hands.iter().position(|&on| on) {
                self.fill(rect, 8., theme.hand[h]);
                if hands == [true, true] {
                    self.fill(
                        Rect::new(rect.center().x, rect.y, rect.w * 0.5, rect.h),
                        8.,
                        theme.hand[1],
                    );
                }
                color = theme.legend_on_hand;
            }
            self.text(rect, &ch.to_string(), size, color, Align::Center, true);
        }
        for (h, pressed) in self.view.pressed.into_iter().enumerate() {
            if pressed == Some(t) {
                let x = if h == 0 {
                    cap.x + 12.
                } else {
                    cap.right() - 52.
                };
                self.text(
                    Rect::new(x, center.y - 20., 40., 40.),
                    "×",
                    32.,
                    theme.hand[h],
                    Align::Center,
                    true,
                );
            }
        }
    }

    fn key(&mut self, t: Target, kind: KeyKind) {
        let (l, theme, view) = (self.layout, self.theme, self.view);
        let active = matches!(kind, KeyKind::KanaModifier(m)
                if view.kana.and_then(|p| p.modifier) == Some(m));
        let base = match kind {
            _ if active => theme.key_active,
            KeyKind::Char { .. } => theme.key,
            KeyKind::Enter => theme.key_accent,
            KeyKind::Shift if view.shift != ShiftState::Off => theme.key_active,
            KeyKind::Symbols if view.layer == Layer::Symbols => theme.key_active,
            _ => theme.key_action,
        };
        let color = self.button(t, base, 12.0);
        let cap = l.cap_rect(t);
        if active || (kind == KeyKind::Shift && view.shift == ShiftState::Locked) {
            // Keep the selected modifier visible even under a laser.
            let bar = Rect::new(cap.x + 16.0, cap.bottom() - 14.0, cap.w - 32.0, 5.0);
            self.fill(bar, 2.0, theme.focus);
        }
        if let KeyKind::Char { base: c, .. } = kind
            && view.digits_select
            && view.layer == Layer::Letters
            && view.shift == ShiftState::Off
            && let Some(n) = c.to_digit(10)
            && (1..=STRIP_SLOTS as u32).contains(&n)
            && (n as usize) <= view.candidates.len()
        {
            // Digit keys pick candidates while converting.
            let mark = Rect::new(cap.right() - 22.0, cap.y + 8.0, 12.0, 12.0);
            self.fill(mark, 6.0, theme.focus);
        }
        if kind == KeyKind::WordOverride
            && let Some(side) = view.word
        {
            self.word_sides(t, side, color);
            return;
        }
        let (label, size) = self.key_label(kind);
        self.text(cap, &label, size, color, Align::Center, true);
    }

    /// Keep the current side underlined even when both labels use the pressed color.
    fn word_sides(&mut self, target: Target, side: WordSide, color: Color) {
        let (theme, strings) = (self.theme, self.strings);
        let cap = self.layout.cap_rect(target);
        let dim = self.secondary(target);
        let underline = match interaction(self.view, target).0 {
            Interaction::Pressed(_) => theme.legend_on_hand,
            _ => theme.focus,
        };
        let half = cap.w / 2.0;
        let sides = [
            (WordSide::Latin, &strings.word_latin, cap.x),
            (WordSide::Japanese, &strings.word_japanese, cap.x + half),
        ];
        for (which, label, x) in sides {
            let active = which == side;
            let rect = Rect::new(x, cap.y, half, cap.h);
            self.text(
                rect,
                label,
                theme.action_size,
                if active { color } else { dim },
                Align::Center,
                true,
            );
            if active {
                let bar = Rect::new(x + half / 2.0 - 18.0, cap.bottom() - 16.0, 36.0, 5.0);
                self.fill(bar, 2.0, underline);
            }
        }
        self.text(cap, "/", theme.action_size, dim, Align::Center, false);
    }

    fn panel_button(&mut self, t: Target, button: &PanelButton, large: bool) {
        let theme = self.theme;
        let cap = self.layout.cap_rect(t);
        let size = if large { 34.0 } else { theme.action_size };
        let base = match button.look {
            ButtonLook::Normal => theme.key_action,
            ButtonLook::Primary => theme.key_accent,
            ButtonLook::Danger => theme.key_danger,
            ButtonLook::On => theme.key_active,
        };
        let color = if button.enabled {
            self.button(t, base, 12.0)
        } else {
            self.fill(cap, 12.0, theme.key_disabled);
            theme.legend_dim
        };
        let inner = if button.enabled || large {
            cap.inflate(-16.0, 0.0)
        } else {
            cap
        };
        if large && !button.detail.is_empty() {
            let label = Rect::new(inner.x, cap.y + cap.h * 0.18, inner.w, cap.h * 0.34);
            let detail = Rect::new(inner.x, cap.y + cap.h * 0.54, inner.w, cap.h * 0.26);
            self.text(label, &button.label, size, color, Align::Center, true);
            let dim = if color == theme.legend {
                theme.legend_soft
            } else {
                color
            };
            self.text(detail, &button.detail, 26.0, dim, Align::Center, true);
        } else {
            self.text(inner, &button.label, size, color, Align::Center, true);
        }
    }

    fn panel(&mut self, panel: &PanelView) {
        let (l, theme) = (self.layout, self.theme);
        self.fill(l.panel, 14.0, theme.panel);
        // The note takes the width its text needs, up to a little over half
        // of the row, so a page number stays small and a longer hint stays
        // readable.
        let note_w = if panel.note.is_empty() {
            0.0
        } else {
            let needed = text_columns(&panel.note) as f32 * theme.small_size * 0.5 + 24.0;
            needed.min(l.panel_title.w * 0.55)
        };
        let title = Rect::new(
            l.panel_title.x,
            l.panel_title.y,
            l.panel_title.w - note_w,
            l.panel_title.h,
        );
        self.text(title, &panel.title, 36.0, theme.legend, Align::Left, true);
        if !panel.note.is_empty() {
            let note = Rect::new(title.right(), title.y, note_w, title.h);
            self.text(
                note,
                &panel.note,
                theme.small_size,
                theme.legend_soft,
                Align::Right,
                true,
            );
        }
        if panel.items.is_empty() {
            let body = l.panel_body;
            let (size, height) = (panel.text.size(), panel.text.line_height());
            for (i, line) in panel
                .lines
                .iter()
                .take(panel.text.lines(body.h))
                .enumerate()
            {
                let rect = Rect::new(body.x, body.y + i as f32 * height, body.w, height);
                self.text(rect, line, size, theme.legend, Align::Left, true);
            }
        } else {
            for (i, item) in panel.items.iter().take(MENU_ITEMS).enumerate() {
                self.panel_button(Target::MenuItem(i), item, true);
            }
        }
        for (i, button) in panel.buttons.iter().take(PANEL_BUTTONS).enumerate() {
            if !button.label.is_empty() {
                self.panel_button(Target::PanelButton(i), button, false);
            }
        }
    }

    fn reticles(&mut self) {
        let theme = self.theme;
        for r in &self.view.reticles {
            let c = theme.hand[r.hand.min(1)];
            self.items.push(Item::Circle {
                center: r.point,
                radius: 14.0,
                fill: None,
                stroke: Some((c, 4.0)),
            });
            self.items.push(Item::Circle {
                center: r.point,
                radius: 4.0,
                fill: Some(c),
                stroke: None,
            });
        }
    }
}

/// Builds the display list for one frame.
pub fn build_scene(
    layout: &Layout,
    view: &KeyboardView,
    theme: &Theme,
    strings: &Strings,
) -> Scene {
    let mut b = Builder {
        layout,
        theme,
        strings,
        view,
        items: Vec::new(),
    };
    b.top_bar();
    if let Some(panel) = &view.panel {
        b.panel(panel);
    } else {
        b.preview();
        b.candidates();
        if view.palette == crate::layout::Palette::Open {
            b.palette();
        } else if view.grid_open {
            b.grid();
        } else {
            b.keys();
        }
    }
    b.reticles();
    Scene {
        width: layout.width,
        height: layout.height,
        background: theme.background,
        items: b.items,
    }
}
