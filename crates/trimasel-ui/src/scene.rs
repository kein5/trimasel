//! The display list: a font-independent description of one canvas frame.
//!
//! [`build_scene`] turns a [`KeyboardView`] into a [`Scene`]; the renderer
//! rasterizes it. Text is placed in boxes, so the scene does not depend on
//! font metrics and its text snapshot is identical on every machine.

use std::fmt::Write as _;

use crate::geom::{Color, Point, Rect};
use crate::layout::{GRID_CELLS, KeyKind, Layer, Layout, STRIP_SLOTS, Target};
use crate::theme::{Strings, Theme};
use crate::view::{
    DeliveryMode, EngineStatus, KeyboardView, PlacementView, SegmentLook, ShiftState,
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
    /// Shrink (down to 60 %) to fit the box width, then clip.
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
    /// than its box, the end stays visible.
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
    if let Some(h) = pressed {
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
                    self.stroke(cap.inflate(-7.0, -7.0), radius, theme.hand[h2], 3.0);
                }
                theme.legend
            }
            Interaction::Pressed(h) => {
                self.fill(cap, radius, theme.hand[h]);
                theme.legend_on_hand
            }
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
            EngineStatus::Starting => (theme.status_starting, &strings.engine_starting),
            EngineStatus::Ready => (theme.status_ready, &strings.engine_ready),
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

        let c = self.button(Target::DragBar, theme.panel, 24.0);
        self.text(
            l.cap_rect(Target::DragBar),
            &strings.drag_bar,
            theme.small_size,
            if c == theme.legend {
                theme.legend_dim
            } else {
                c
            },
            Align::Center,
            true,
        );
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
                &strings.empty_hint,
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
        let context_chars = p.context.chars().count();
        self.items.push(Item::Spans {
            rect: text_rect,
            spans,
            size: theme.preview_size,
            weight: theme.legend_weight,
            caret: p.caret.map(|c| (context_chars + c, theme.caret)),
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
        let number_color = if color == theme.legend {
            theme.legend_dim
        } else {
            color
        };
        self.text(
            Rect::new(cap.x + 10.0, cap.y + 4.0, 40.0, 26.0),
            &number.to_string(),
            theme.small_size,
            number_color,
            Align::Left,
            false,
        );
        let body = Rect::new(cap.x + 12.0, cap.y + 14.0, cap.w - 24.0, cap.h - 20.0);
        self.text(body, &cand.text, size, color, Align::Center, true);
        if let Some(a) = &cand.annotation {
            let note = Rect::new(cap.x + 8.0, cap.bottom() - 26.0, cap.w - 16.0, 22.0);
            self.text(note, a, 16.0, number_color, Align::Right, true);
        }
    }

    fn candidates(&mut self) {
        let (l, theme, strings, view) = (self.layout, self.theme, self.strings, self.view);
        self.fill(l.strip, 14.0, theme.panel);
        let shown = if view.grid_open {
            0
        } else {
            view.candidates.len()
        };
        for slot in 0..STRIP_SLOTS.min(shown) {
            self.candidate_cell(
                Target::Candidate(slot),
                slot + 1,
                slot,
                theme.candidate_size,
            );
        }
        if view.more_enabled() {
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
        for (i, slot) in l.keys.iter().enumerate() {
            let kind = slot.kind(view.layer);
            let t = Target::Key(i);
            let base = match kind {
                KeyKind::Char { .. } => theme.key,
                KeyKind::Enter => theme.key_accent,
                KeyKind::Shift if view.shift != ShiftState::Off => theme.key_active,
                KeyKind::Symbols if view.layer == Layer::Symbols => theme.key_active,
                _ => theme.key_action,
            };
            let color = self.button(t, base, 12.0);
            let cap = l.cap_rect(t);
            if kind == KeyKind::Shift && view.shift == ShiftState::Locked {
                // Caps-lock indicator bar.
                let bar = Rect::new(cap.x + 16.0, cap.bottom() - 14.0, cap.w - 32.0, 5.0);
                self.fill(bar, 2.0, theme.focus);
            }
            if let KeyKind::Char { base: c, .. } = kind
                && view.digits_select
                && view.layer == Layer::Letters
                && let Some(n) = c.to_digit(10)
                && (1..=STRIP_SLOTS as u32).contains(&n)
                && (n as usize) <= view.candidates.len()
            {
                // Digit keys pick candidates while converting.
                let mark = Rect::new(cap.right() - 22.0, cap.y + 8.0, 12.0, 12.0);
                self.fill(mark, 6.0, theme.focus);
            }
            let (label, size) = self.key_label(kind);
            self.text(cap, &label, size, color, Align::Center, true);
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
    b.preview();
    b.candidates();
    if view.grid_open {
        b.grid();
    } else {
        b.keys();
    }
    b.reticles();
    Scene {
        width: layout.width,
        height: layout.height,
        background: theme.background,
        items: b.items,
    }
}
