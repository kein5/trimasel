//! High-contrast dark theme and the on-screen strings.
//!
//! Dark neutral surfaces with bright legends reduce lens glare in VR
//! (design Section 3.8). The two hands use clearly different hues so you
//! can tell which laser is where.

use crate::geom::Color;

/// Colors and text sizes.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub background: Color,
    pub panel: Color,
    pub key: Color,
    pub key_action: Color,
    pub key_accent: Color,
    pub key_active: Color,
    pub legend: Color,
    pub legend_dim: Color,
    pub legend_on_hand: Color,
    /// Hover and press colors per hand (index 0 left, 1 right).
    pub hand: [Color; 2],
    pub hover_fill: Color,
    pub focus: Color,
    pub underline: Color,
    pub underline_thin: Color,
    pub focused_segment: Color,
    pub caret: Color,
    pub chip_draft: Color,
    pub status_ready: Color,
    pub status_starting: Color,
    pub status_direct: Color,
    /// Weight of key legends and candidates (bold-leaning for VR).
    pub legend_weight: u16,
    pub key_size: f32,
    pub action_size: f32,
    pub candidate_size: f32,
    pub preview_size: f32,
    pub small_size: f32,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            background: Color::rgb(0x0e, 0x10, 0x14),
            panel: Color::rgb(0x17, 0x1a, 0x21),
            key: Color::rgb(0x27, 0x2c, 0x36),
            key_action: Color::rgb(0x1f, 0x2a, 0x3a),
            key_accent: Color::rgb(0x1d, 0x4d, 0x3a),
            key_active: Color::rgb(0x3b, 0x4a, 0x6b),
            legend: Color::rgb(0xf4, 0xf6, 0xfa),
            legend_dim: Color::rgb(0x8a, 0x93, 0xa3),
            legend_on_hand: Color::rgb(0x0b, 0x0d, 0x10),
            hand: [Color::rgb(0x3c, 0xc8, 0xe0), Color::rgb(0xf5, 0xa6, 0x2b)],
            hover_fill: Color::rgb(0x36, 0x3d, 0x4b),
            focus: Color::rgb(0x9c, 0xc2, 0xff),
            underline: Color::rgb(0xf4, 0xf6, 0xfa),
            underline_thin: Color::rgb(0x9a, 0xa3, 0xb3),
            focused_segment: Color::rgb(0x2b, 0x3c, 0x5c),
            caret: Color::rgb(0x9c, 0xc2, 0xff),
            chip_draft: Color::rgb(0x6b, 0x4b, 0x12),
            status_ready: Color::rgb(0x4c, 0xd1, 0x7a),
            status_starting: Color::rgb(0xf2, 0xc9, 0x4c),
            status_direct: Color::rgb(0xf0, 0x7a, 0x4a),
            legend_weight: 600,
            key_size: 42.0,
            action_size: 28.0,
            candidate_size: 40.0,
            preview_size: 46.0,
            small_size: 22.0,
        }
    }
}

/// On-screen strings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Strings {
    pub mode_generic: String,
    pub mode_astarot: String,
    pub engine_starting: String,
    pub engine_ready: String,
    pub engine_direct: String,
    pub drag_bar: String,
    pub placement_playspace: String,
    pub placement_head: String,
    pub placement_hand: String,
    pub recenter: String,
    pub close: String,
    pub empty_hint: String,
    pub draft_kept: String,
    pub more: String,
    pub less: String,
    pub shift: String,
    pub backspace: String,
    pub space: String,
    pub enter: String,
    pub symbols: String,
    pub letters: String,
    pub word_override: String,
    pub clear: String,
    pub launcher: String,
}

impl Strings {
    /// Japanese labels (default).
    pub fn japanese() -> Self {
        Self {
            mode_generic: "汎用".into(),
            mode_astarot: "ASTAROT".into(),
            engine_starting: "日本語変換を起動中…".into(),
            engine_ready: "日本語変換オン".into(),
            engine_direct: "変換停止中・英字で入力".into(),
            drag_bar: "≡  グリップでつかんで移動  ≡".into(),
            placement_playspace: "配置: 固定".into(),
            placement_head: "配置: 視線".into(),
            placement_hand: "配置: 手元".into(),
            recenter: "正面に戻す".into(),
            close: "閉じる ×".into(),
            empty_hint: "ローマ字で入力（日本語も英語もそのまま）".into(),
            draft_kept: "下書きを保持中".into(),
            more: "▼ 他の候補".into(),
            less: "▲ 閉じる".into(),
            shift: "Shift".into(),
            backspace: "BackSpace".into(),
            space: "Space / 変換".into(),
            enter: "確定 / Enter".into(),
            symbols: "記号".into(),
            letters: "ABC".into(),
            word_override: "英 / あ".into(),
            clear: "取消".into(),
            launcher: "あ".into(),
        }
    }

    /// English labels.
    pub fn english() -> Self {
        Self {
            mode_generic: "Generic".into(),
            mode_astarot: "ASTAROT".into(),
            engine_starting: "Starting Japanese conversion...".into(),
            engine_ready: "Japanese conversion on".into(),
            engine_direct: "Conversion stopped: typing in English".into(),
            drag_bar: "≡  Grip here to move  ≡".into(),
            placement_playspace: "Place: fixed".into(),
            placement_head: "Place: view".into(),
            placement_hand: "Place: hand".into(),
            recenter: "Recenter".into(),
            close: "Close ×".into(),
            empty_hint: "Type romaji for Japanese or English".into(),
            draft_kept: "Draft kept".into(),
            more: "▼ More".into(),
            less: "▲ Less".into(),
            shift: "Shift".into(),
            backspace: "BackSpace".into(),
            space: "Space / Convert".into(),
            enter: "Enter / Commit".into(),
            symbols: "Symbols".into(),
            letters: "ABC".into(),
            word_override: "英 / あ".into(),
            clear: "Clear".into(),
            launcher: "あ".into(),
        }
    }
}

impl Default for Strings {
    fn default() -> Self {
        Self::japanese()
    }
}
