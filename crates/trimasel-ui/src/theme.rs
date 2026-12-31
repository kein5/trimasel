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
    /// A button that deletes something.
    pub key_danger: Color,
    /// A button that does not react.
    pub key_disabled: Color,
    pub legend: Color,
    pub legend_dim: Color,
    /// Secondary text that must stay easy to read.
    pub legend_soft: Color,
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
    pub status_private: Color,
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
            key_danger: Color::rgb(0x7a, 0x26, 0x2b),
            key_disabled: Color::rgb(0x1b, 0x1e, 0x25),
            legend: Color::rgb(0xf4, 0xf6, 0xfa),
            legend_dim: Color::rgb(0x8a, 0x93, 0xa3),
            legend_soft: Color::rgb(0xc3, 0xca, 0xd6),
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
            status_private: Color::rgb(0xb7, 0x94, 0xf6),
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
    /// Shown instead of the conversion status while keys are typed as they
    /// are and nothing is remembered.
    pub private_status: String,
    /// Preview bar text in the same state.
    pub private_hint: String,
    pub drag_bar: String,
    pub menu: String,
    /// Label of the menu button while a panel is open.
    pub menu_close: String,
    pub placement_playspace: String,
    pub placement_head: String,
    pub placement_hand: String,
    pub recenter: String,
    pub close: String,
    pub empty_hint: String,
    pub kana: String,
    pub kana_hint: String,
    pub flick: String,
    pub flick_hint: String,
    pub kana_direct: String,
    pub voiced: String,
    pub semi_voiced: String,
    pub small_kana: String,
    pub kana_backspace: String,
    pub kana_space: String,
    pub kana_convert: String,
    pub kana_commit: String,
    pub draft_kept: String,
    pub more: String,
    pub less: String,
    pub shift: String,
    pub backspace: String,
    pub space: String,
    pub enter: String,
    pub symbols: String,
    pub palette: String,
    pub phrases: String,
    pub letters: String,
    pub word_override: String,
    /// The two sides of the `英 / あ` key, drawn separately while a word is
    /// being typed.
    pub word_latin: String,
    pub word_japanese: String,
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
            private_status: "変換せず・覚えずに入力中".into(),
            private_hint: "打ったキーをそのまま入力します（変換も記憶もしません）".into(),
            drag_bar: "≡  グリップで移動・両手で拡縮  ≡".into(),
            menu: "メニュー".into(),
            menu_close: "戻る".into(),
            placement_playspace: "配置: 固定".into(),
            placement_head: "配置: 視線".into(),
            placement_hand: "配置: 手元".into(),
            recenter: "正面に戻す".into(),
            close: "閉じる ×".into(),
            empty_hint: "ローマ字で入力（日本語も英語もそのまま）".into(),
            kana: "五十音".into(),
            kana_hint: "濁音・半濁音・小文字は左のキーを先に押します".into(),
            flick: "フリック".into(),
            flick_hint: "中央はそのまま離します。ほかの文字は押したまま上下左右に動かして選びます"
                .into(),
            kana_direct: "変換停止中・かなで入力".into(),
            voiced: "濁音".into(),
            semi_voiced: "半濁音".into(),
            small_kana: "小文字".into(),
            kana_backspace: "消す".into(),
            kana_space: "空白".into(),
            kana_convert: "変換".into(),
            kana_commit: "確定".into(),
            draft_kept: "下書きを保持中".into(),
            more: "▼ 他の候補".into(),
            less: "▲ 閉じる".into(),
            shift: "Shift".into(),
            backspace: "BackSpace".into(),
            space: "Space / 変換".into(),
            enter: "確定 / Enter".into(),
            symbols: "記号".into(),
            palette: "和文".into(),
            phrases: "定型文".into(),
            letters: "ABC".into(),
            word_override: "英 / あ".into(),
            word_latin: "英".into(),
            word_japanese: "あ".into(),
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
            private_status: "Typed as is, not remembered".into(),
            private_hint: "Keys are typed as they are (no conversion, nothing remembered)".into(),
            drag_bar: "≡  Grip to move, both to resize  ≡".into(),
            menu: "Menu".into(),
            menu_close: "Back".into(),
            placement_playspace: "Place: fixed".into(),
            placement_head: "Place: view".into(),
            placement_hand: "Place: hand".into(),
            recenter: "Recenter".into(),
            close: "Close ×".into(),
            empty_hint: "Type romaji for Japanese or English".into(),
            kana: "Kana".into(),
            kana_hint: "For が, ぱ or っ, choose a key on the left first".into(),
            flick: "Flick".into(),
            flick_hint:
                "Tap for the center letter. Hold and slide up, down, left or right for the others."
                    .into(),
            kana_direct: "Conversion off, typing kana".into(),
            voiced: "か→が".into(),
            semi_voiced: "は→ぱ".into(),
            small_kana: "つ→っ".into(),
            kana_backspace: "Bksp".into(),
            kana_space: "Space".into(),
            kana_convert: "Convert".into(),
            kana_commit: "Commit".into(),
            draft_kept: "Draft kept".into(),
            more: "▼ More".into(),
            less: "▲ Less".into(),
            shift: "Shift".into(),
            backspace: "BackSpace".into(),
            space: "Space / Convert".into(),
            enter: "Enter / Commit".into(),
            symbols: "Symbols".into(),
            palette: "JP".into(),
            phrases: "Phrases".into(),
            letters: "ABC".into(),
            word_override: "英 / あ".into(),
            word_latin: "英".into(),
            word_japanese: "あ".into(),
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
