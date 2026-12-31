//! Keyboard geometry and hit-testing (design Sections 3.4 and 3.8, D5).
//!
//! The canvas is 1600 x 800 pixels. From top to bottom: the top bar (status,
//! drag bar, menu, placement, recenter, close), the preview bar, the
//! candidate strip, and the key grid with a permanent number row. Hit cells
//! cover the whole grid cell including the gutter, so the laser never falls
//! into a dead zone between neighboring keys; only the drawn key cap is
//! inset.
//!
//! A panel (the menu, a question, a notice, or a text to read) covers
//! everything below the top bar while it is open.

use crate::geom::{Point, Rect};

pub const CANVAS_WIDTH: u32 = 1600;
pub const CANVAS_HEIGHT: u32 = 800;
/// Candidate buttons in the horizontal strip.
pub const STRIP_SLOTS: usize = 7;
pub const GRID_COLUMNS: usize = 5;
pub const GRID_ROWS: usize = 3;
/// Cells in the expanded candidate grid.
pub const GRID_CELLS: usize = GRID_COLUMNS * GRID_ROWS;
pub const MENU_COLUMNS: usize = 3;
pub const MENU_ROWS: usize = 2;
/// Large choices of a menu panel.
pub const MENU_ITEMS: usize = MENU_COLUMNS * MENU_ROWS;
/// Buttons in the bottom row of a panel.
pub const PANEL_BUTTONS: usize = 5;

/// The final grid cell returns to ABC.
pub const PALETTE: [&str; GRID_CELLS - 1] = [
    "「",
    "」",
    "『",
    "』",
    "…",
    "（",
    "）",
    "、",
    "。",
    "！",
    "？",
    "(^_^)",
    "(・_・)",
    "(T_T)",
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Palette {
    #[default]
    Hidden,
    Available,
    Open,
}

/// Which characters the character keys type.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Layer {
    /// Letters, digits, and common punctuation.
    #[default]
    Letters,
    /// ASCII symbols (the `記号` layer). The number row stays.
    Symbols,
}

/// What a key does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyKind {
    /// Types `base`, or `shifted` after `Shift`.
    Char {
        base: char,
        shifted: char,
    },
    Shift,
    Backspace,
    /// `Space / 変換`.
    Space,
    /// `Enter / 確定`.
    Enter,
    /// Switches between the letter and symbol layers.
    Symbols,
    /// `英 / あ`: per-word override between Japanese and Latin.
    WordOverride,
    Left,
    Right,
    /// `Clear / Cancel`: discards the composition.
    Clear,
    /// Selects a single variant on the kana keyboard.
    KanaModifier(crate::kana::KanaModifier),
}

impl KeyKind {
    /// Keys that repeat while held (design Section 3.3).
    pub fn repeats(&self) -> bool {
        matches!(self, Self::Backspace | Self::Left | Self::Right)
    }
}

/// One key position. Its kind can differ per layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeySlot {
    /// Hit cell.
    pub rect: Rect,
    pub letters: KeyKind,
    pub symbols: KeyKind,
}

impl KeySlot {
    pub fn kind(&self, layer: Layer) -> KeyKind {
        match layer {
            Layer::Letters => self.letters,
            Layer::Symbols => self.symbols,
        }
    }
}

/// Anything the laser can point at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    /// Index into [`Layout::keys`].
    Key(usize),
    ToggleKana,
    ToggleFlick,
    KanaCell(usize),
    /// A pad is hit before a hand has chosen a direction.
    FlickPad(usize, Option<crate::kana::FlickDirection>),
    /// Slot in the candidate strip.
    Candidate(usize),
    /// `More` / `▼` toggle of the candidate grid.
    More,
    /// Cell of the expanded candidate grid.
    GridCell(usize),
    OpenPhrases,
    OpenPalette,
    PaletteCell(usize),
    /// Grip with one hand to move or both hands to resize.
    DragBar,
    /// Cycles the placement mode.
    Placement,
    /// Brings the keyboard back in front of you.
    Recenter,
    /// Hides the keyboard and keeps the draft.
    Close,
    /// Opens or closes the menu.
    Menu,
    /// Large choice of a menu panel.
    MenuItem(usize),
    /// Button in the bottom row of a panel.
    PanelButton(usize),
}

/// What is interactive right now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HitContext {
    pub kana: Option<crate::kana::KanaPage>,
    pub can_toggle_kana: bool,
    pub palette: Palette,
    pub phrases_available: bool,
    /// Candidates shown in the strip (empty slots do not react).
    pub strip_candidates: usize,
    /// `More` is shown.
    pub more_enabled: bool,
    /// The grid covers the key area.
    pub grid_open: bool,
    /// Filled grid cells.
    pub grid_candidates: usize,
    /// A panel covers everything below the top bar.
    pub panel_open: bool,
    /// Bit `i` is set when menu item `i` reacts.
    pub menu_items: u8,
    /// Bit `i` is set when panel button `i` reacts.
    pub panel_buttons: u8,
    /// The menu button does not react (a notice waits for its answer).
    pub menu_locked: bool,
}

/// Positions of every element on the canvas.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub width: u32,
    pub height: u32,
    pub status: Rect,
    pub drag_bar: Rect,
    pub menu: Rect,
    pub placement: Rect,
    pub recenter: Rect,
    pub close: Rect,
    pub preview: Rect,
    pub strip: Rect,
    pub slots: [Rect; STRIP_SLOTS],
    pub more: Rect,
    pub keys_area: Rect,
    pub keys: Vec<KeySlot>,
    pub kana: [Rect; crate::kana::CELLS],
    pub flick: [Rect; crate::kana::FLICK_PADS],
    pub grid: [Rect; GRID_CELLS],
    /// Everything below the top bar; a panel covers it.
    pub panel: Rect,
    pub panel_title: Rect,
    /// Text lines of a panel.
    pub panel_body: Rect,
    pub menu_items: [Rect; MENU_ITEMS],
    pub panel_buttons: [Rect; PANEL_BUTTONS],
    /// Inset from a hit cell to its drawn cap.
    pub gutter: f32,
}

const MARGIN: f32 = 16.0;
const UNITS_PER_ROW: f32 = 13.0;

/// Row item: width in units and its kinds per layer. `None` is a gap.
type RowItem = (f32, Option<(KeyKind, KeyKind)>);

fn chars(base: &str, shifted: &str, symbols: &str) -> Vec<RowItem> {
    base.chars()
        .zip(shifted.chars())
        .zip(symbols.chars())
        .map(|((b, s), y)| {
            (
                1.0,
                Some((
                    KeyKind::Char {
                        base: b,
                        shifted: s,
                    },
                    KeyKind::Char {
                        base: y,
                        shifted: y,
                    },
                )),
            )
        })
        .collect()
}

fn same(units: f32, kind: KeyKind) -> RowItem {
    (units, Some((kind, kind)))
}

fn rows() -> Vec<Vec<RowItem>> {
    let mut r0 = chars("1234567890-", "!@#$%^&*()_", "1234567890-");
    r0.push(same(2.0, KeyKind::Backspace));

    let mut r1 = vec![(0.5, None)];
    r1.extend(chars("qwertyuiop[]", "QWERTYUIOP{}", "!?\"#$%&'()[]"));

    let mut r2 = vec![(1.0, None)];
    r2.extend(chars("asdfghjkl", "ASDFGHJKL", "*+=^:;_|-"));
    r2.push(same(3.0, KeyKind::Enter));

    let mut r3 = vec![same(2.0, KeyKind::Shift)];
    r3.extend(chars("zxcvbnm,.?!", "ZXCVBNM<>?!", "@/\\{}<>,.`~"));

    let r4 = vec![
        same(1.5, KeyKind::Symbols),
        same(1.5, KeyKind::WordOverride),
        same(6.0, KeyKind::Space),
        same(1.0, KeyKind::Left),
        same(1.0, KeyKind::Right),
        same(2.0, KeyKind::Clear),
    ];
    vec![r0, r1, r2, r3, r4]
}

impl Layout {
    /// The v1 layout on a 1600 x 800 canvas.
    pub fn standard() -> Self {
        let width = CANVAS_WIDTH as f32;
        let inner = width - 2.0 * MARGIN;

        let top = Rect::new(MARGIN, 12.0, inner, 56.0);
        let status = Rect::new(top.x, top.y, 420.0, top.h);
        let drag_bar = Rect::new(448.0, top.y, 380.0, top.h);
        let menu = Rect::new(840.0, top.y, 168.0, top.h);
        let placement = Rect::new(1020.0, top.y, 200.0, top.h);
        let recenter = Rect::new(1232.0, top.y, 200.0, top.h);
        let close = Rect::new(1444.0, top.y, top.right() - 1444.0, top.h);

        let preview = Rect::new(MARGIN, 76.0, inner, 112.0);

        let strip = Rect::new(MARGIN, 196.0, inner, 96.0);
        let more_w = 150.0;
        let slot_w = (inner - more_w - 8.0) / STRIP_SLOTS as f32;
        let slots = std::array::from_fn(|i| {
            Rect::new(strip.x + i as f32 * slot_w, strip.y, slot_w, strip.h)
        });
        let more = Rect::new(strip.right() - more_w, strip.y, more_w, strip.h);

        let keys_area = Rect::new(MARGIN, 300.0, inner, 490.0);
        let unit = inner / UNITS_PER_ROW;
        let row_h = keys_area.h / 5.0;
        let mut keys = Vec::new();
        for (r, row) in rows().into_iter().enumerate() {
            let mut x = keys_area.x;
            let y = keys_area.y + r as f32 * row_h;
            for (units, kinds) in row {
                let w = units * unit;
                if let Some((letters, symbols)) = kinds {
                    keys.push(KeySlot {
                        rect: Rect::new(x, y, w, row_h),
                        letters,
                        symbols,
                    });
                }
                x += w;
            }
        }

        let kana = std::array::from_fn(|i| {
            let w = keys_area.w / crate::kana::COLUMNS as f32;
            let h = keys_area.h / crate::kana::ROWS as f32;
            Rect::new(
                keys_area.x + (i % crate::kana::COLUMNS) as f32 * w,
                keys_area.y + (i / crate::kana::COLUMNS) as f32 * h,
                w,
                h,
            )
        });
        // Keep both columns of editing keys in the same places on both faces.
        let flick = std::array::from_fn(|i| {
            let x = kana[0].right();
            let w = (kana[crate::kana::COLUMNS - 1].x - x) / crate::kana::FLICK_COLUMNS as f32;
            let h = keys_area.h / crate::kana::FLICK_ROWS as f32;
            Rect::new(
                x + (i % crate::kana::FLICK_COLUMNS) as f32 * w,
                keys_area.y + (i / crate::kana::FLICK_COLUMNS) as f32 * h,
                w,
                h,
            )
        });
        let cell_w = keys_area.w / GRID_COLUMNS as f32;
        let cell_h = keys_area.h / GRID_ROWS as f32;
        let grid = std::array::from_fn(|i| {
            let (row, col) = (i / GRID_COLUMNS, i % GRID_COLUMNS);
            Rect::new(
                keys_area.x + col as f32 * cell_w,
                keys_area.y + row as f32 * cell_h,
                cell_w,
                cell_h,
            )
        });

        let panel = Rect::new(MARGIN, preview.y, inner, keys_area.bottom() - preview.y);
        let panel_title = Rect::new(panel.x + 32.0, panel.y + 12.0, panel.w - 64.0, 64.0);
        let button_h = 108.0;
        let buttons_y = panel.bottom() - button_h - 8.0;
        let panel_body = Rect::new(
            panel.x + 32.0,
            panel_title.bottom() + 8.0,
            panel.w - 64.0,
            buttons_y - panel_title.bottom() - 16.0,
        );
        let item_w = (panel.w - 16.0) / MENU_COLUMNS as f32;
        let item_h = panel_body.h / MENU_ROWS as f32;
        let menu_items = std::array::from_fn(|i| {
            let (row, col) = (i / MENU_COLUMNS, i % MENU_COLUMNS);
            Rect::new(
                panel.x + 8.0 + col as f32 * item_w,
                panel_body.y + row as f32 * item_h,
                item_w,
                item_h,
            )
        });
        let button_w = (panel.w - 16.0) / PANEL_BUTTONS as f32;
        let panel_buttons = std::array::from_fn(|i| {
            Rect::new(
                panel.x + 8.0 + i as f32 * button_w,
                buttons_y,
                button_w,
                button_h,
            )
        });

        Self {
            width: CANVAS_WIDTH,
            height: CANVAS_HEIGHT,
            status,
            drag_bar,
            menu,
            placement,
            recenter,
            close,
            preview,
            strip,
            slots,
            more,
            keys_area,
            keys,
            kana,
            flick,
            grid,
            panel,
            panel_title,
            panel_body,
            menu_items,
            panel_buttons,
            gutter: 5.0,
        }
    }

    /// The element under `p`.
    pub fn hit(&self, p: Point, ctx: &HitContext) -> Option<Target> {
        let fixed = [
            (self.drag_bar, Target::DragBar),
            (self.menu, Target::Menu),
            (self.placement, Target::Placement),
            (self.recenter, Target::Recenter),
            (self.close, Target::Close),
        ];
        if let Some((_, t)) = fixed.iter().find(|(r, _)| r.contains(p)) {
            return (*t != Target::Menu || !ctx.menu_locked).then_some(*t);
        }
        if ctx.panel_open {
            // The panel covers the preview, the candidates, and the keys.
            let enabled = |mask: u8, i: usize| mask & (1 << i) != 0;
            if let Some(i) = (0..MENU_ITEMS)
                .find(|&i| enabled(ctx.menu_items, i) && self.menu_items[i].contains(p))
            {
                return Some(Target::MenuItem(i));
            }
            return (0..PANEL_BUTTONS)
                .find(|&i| enabled(ctx.panel_buttons, i) && self.panel_buttons[i].contains(p))
                .map(Target::PanelButton);
        }
        if ctx.palette == Palette::Open {
            return self
                .grid
                .iter()
                .position(|r| r.contains(p))
                .map(Target::PaletteCell);
        }
        if ctx.phrases_available && self.slots[0].contains(p) {
            return Some(Target::OpenPhrases);
        }
        if ctx.can_toggle_kana && ctx.kana.is_some() && self.slots[0].contains(p) {
            return Some(Target::ToggleFlick);
        }
        if ctx.palette == Palette::Available && self.more.contains(p) {
            return Some(Target::OpenPalette);
        }
        if ctx.more_enabled && self.more.contains(p) {
            return Some(Target::More);
        }
        if ctx.can_toggle_kana && self.more.contains(p) {
            return Some(Target::ToggleKana);
        }
        if let Some(i) = self.slots[..ctx.strip_candidates.min(STRIP_SLOTS)]
            .iter()
            .position(|r| r.contains(p))
        {
            return Some(Target::Candidate(i));
        }
        if ctx.grid_open {
            return self.grid[..ctx.grid_candidates.min(GRID_CELLS)]
                .iter()
                .position(|r| r.contains(p))
                .map(Target::GridCell);
        }
        if let Some(page) = ctx.kana {
            if page.layout == crate::kana::KanaLayout::Flick
                && let Some(i) = self.flick.iter().position(|r| r.contains(p))
            {
                return page.has_flick_pad(i).then_some(Target::FlickPad(i, None));
            }
            return self
                .kana
                .iter()
                .position(|r| r.contains(p))
                .filter(|&i| page.key(i).is_some())
                .map(Target::KanaCell);
        }
        self.keys
            .iter()
            .position(|k| k.rect.contains(p))
            .map(Target::Key)
    }

    /// Hit cell of a target.
    pub fn target_rect(&self, t: Target) -> Rect {
        match t {
            Target::Key(i) => self.keys[i].rect,
            Target::KanaCell(i) => self.kana[i],
            Target::FlickPad(i, _) => self.flick[i],
            Target::Candidate(i) => self.slots[i],
            Target::OpenPhrases | Target::ToggleFlick => self.slots[0],
            Target::More | Target::OpenPalette | Target::ToggleKana => self.more,
            Target::GridCell(i) | Target::PaletteCell(i) => self.grid[i],
            Target::DragBar => self.drag_bar,
            Target::Placement => self.placement,
            Target::Recenter => self.recenter,
            Target::Close => self.close,
            Target::Menu => self.menu,
            Target::MenuItem(i) => self.menu_items[i],
            Target::PanelButton(i) => self.panel_buttons[i],
        }
    }

    /// Drawn cap (hit cell minus the gutter).
    pub fn cap_rect(&self, t: Target) -> Rect {
        self.target_rect(t).inflate(-self.gutter, -self.gutter)
    }

    /// Letter positions are cues for a stroke. The entire pad is one hit cell.
    pub fn flick_legend(&self, pad: usize, direction: crate::kana::FlickDirection) -> Rect {
        use crate::kana::FlickDirection::*;
        let c = self.flick[pad].center();
        let (dx, dy) = match direction {
            Center => (0., 0.),
            Left => (-96., 0.),
            Up => (0., -37.),
            Right => (96., 0.),
            Down => (0., 37.),
        };
        let h = if direction == Center { 36. } else { 28. };
        Rect::new(c.x + dx - 30., c.y + dy - h / 2., 60., h)
    }

    /// Index of the first key of `kind` on `layer`.
    pub fn find_key(&self, layer: Layer, kind: KeyKind) -> Option<usize> {
        self.keys.iter().position(|k| k.kind(layer) == kind)
    }

    /// Index of the key that types `c` without Shift on `layer`.
    pub fn find_char(&self, layer: Layer, c: char) -> Option<usize> {
        self.keys
            .iter()
            .position(|k| matches!(k.kind(layer), KeyKind::Char { base, .. } if base == c))
    }

    /// The canvas point at texture coordinates `uv` (top-left origin).
    pub fn uv_to_point(&self, uv: [f32; 2]) -> Point {
        Point::new(uv[0] * self.width as f32, uv[1] * self.height as f32)
    }

    /// Texture coordinates of a canvas point.
    pub fn point_to_uv(&self, p: Point) -> [f32; 2] {
        [p.x / self.width as f32, p.y / self.height as f32]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_row_is_permanent() {
        let l = Layout::standard();
        for layer in [Layer::Letters, Layer::Symbols] {
            for d in "1234567890".chars() {
                let i = l.find_char(layer, d).expect("digit");
                assert!(l.keys[i].rect.y < l.keys_area.y + 1.0, "{d} on top row");
            }
        }
    }

    #[test]
    fn rows_fit_the_canvas_and_do_not_overlap() {
        let l = Layout::standard();
        for (i, a) in l.keys.iter().enumerate() {
            assert!(a.rect.right() <= l.width as f32 - MARGIN + 0.01, "key {i}");
            for b in &l.keys[i + 1..] {
                let overlap = a.rect.x < b.rect.right() - 0.01
                    && b.rect.x < a.rect.right() - 0.01
                    && a.rect.y < b.rect.bottom() - 0.01
                    && b.rect.y < a.rect.bottom() - 0.01;
                assert!(!overlap, "{a:?} {b:?}");
            }
        }
        assert!(l.keys_area.bottom() <= l.height as f32);
    }

    #[test]
    fn every_required_key_exists() {
        let l = Layout::standard();
        for kind in [
            KeyKind::Shift,
            KeyKind::Backspace,
            KeyKind::Space,
            KeyKind::Enter,
            KeyKind::Symbols,
            KeyKind::WordOverride,
            KeyKind::Left,
            KeyKind::Right,
            KeyKind::Clear,
        ] {
            assert!(l.find_key(Layer::Letters, kind).is_some(), "{kind:?}");
        }
        for c in "qwertyuiopasdfghjklzxcvbnm,.?!-".chars() {
            assert!(l.find_char(Layer::Letters, c).is_some(), "{c}");
        }
        // Every printable ASCII symbol is reachable on the symbol layer.
        for c in (0x21u8..0x7f)
            .map(char::from)
            .filter(|c| !c.is_ascii_alphanumeric())
        {
            assert!(l.find_char(Layer::Symbols, c).is_some(), "{c}");
        }
    }

    #[test]
    fn hit_prefers_grid_over_keys_when_open() {
        let l = Layout::standard();
        let q = l.keys[l.find_char(Layer::Letters, 'q').unwrap()]
            .rect
            .center();
        let closed = HitContext::default();
        assert!(matches!(l.hit(q, &closed), Some(Target::Key(_))));
        let open = HitContext {
            grid_open: true,
            grid_candidates: GRID_CELLS,
            more_enabled: true,
            ..HitContext::default()
        };
        assert!(matches!(l.hit(q, &open), Some(Target::GridCell(_))));
        let slot = l.slots[2].center();
        assert_eq!(l.hit(slot, &closed), None, "empty slots do not react");
        let three = HitContext {
            strip_candidates: 3,
            ..HitContext::default()
        };
        assert_eq!(l.hit(slot, &three), Some(Target::Candidate(2)));
        assert_eq!(l.hit(l.close.center(), &closed), Some(Target::Close));
    }

    #[test]
    fn an_open_panel_takes_every_hit_below_the_top_bar() {
        let l = Layout::standard();
        let q = l.keys[l.find_char(Layer::Letters, 'q').unwrap()]
            .rect
            .center();
        let ctx = HitContext {
            panel_open: true,
            menu_items: 0b00_0101,
            panel_buttons: 0b1_0000,
            strip_candidates: 3,
            ..HitContext::default()
        };
        assert_eq!(l.hit(l.menu.center(), &ctx), Some(Target::Menu));
        assert_eq!(l.hit(l.close.center(), &ctx), Some(Target::Close));
        // A notice that waits for its answer locks the menu button only.
        let locked = HitContext {
            menu_locked: true,
            ..ctx
        };
        assert_eq!(l.hit(l.menu.center(), &locked), None);
        assert_eq!(l.hit(l.close.center(), &locked), Some(Target::Close));
        assert_eq!(
            l.hit(l.menu_items[0].center(), &ctx),
            Some(Target::MenuItem(0))
        );
        assert_eq!(l.hit(l.menu_items[1].center(), &ctx), None, "disabled");
        assert_eq!(
            l.hit(l.panel_buttons[4].center(), &ctx),
            Some(Target::PanelButton(4))
        );
        assert_eq!(l.hit(l.panel_buttons[0].center(), &ctx), None);
        // Nothing behind the panel reacts: neither candidates nor keys.
        assert!(l.panel.contains(q) && l.panel.contains(l.slots[1].center()));
        for p in [q, l.slots[1].center(), l.more.center()] {
            assert!(
                !matches!(
                    l.hit(p, &ctx),
                    Some(Target::Key(_) | Target::Candidate(_) | Target::More)
                ),
                "{p:?}"
            );
        }
        // The panel's parts stay inside it and do not overlap.
        for r in l.menu_items.iter().chain(&l.panel_buttons) {
            assert!(r.x >= l.panel.x && r.right() <= l.panel.right() + 0.01);
            assert!(r.y >= l.panel.y && r.bottom() <= l.panel.bottom() + 0.01);
        }
        assert!(l.menu_items[MENU_ITEMS - 1].bottom() <= l.panel_buttons[0].y + 0.01);
        assert!(l.drag_bar.right() <= l.menu.x && l.menu.right() <= l.placement.x);
    }

    #[test]
    fn uv_maps_to_canvas() {
        let l = Layout::standard();
        let p = l.uv_to_point([0.5, 0.25]);
        assert_eq!(p, Point::new(800.0, 200.0));
        assert_eq!(l.point_to_uv(p), [0.5, 0.25]);
    }
}
