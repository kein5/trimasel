//! Sample keyboard states for snapshot tests and the desktop preview
//! (`trimasel --render-preview`).

use crate::geom::Point;
use crate::layout::{KeyKind, Layer, Layout, Target};
use crate::view::{
    CandidateView, DeliveryMode, EngineStatus, KeyboardView, PlacementView, PreviewView, Reticle,
    SegmentLook, SegmentView, ShiftState,
};

fn key(layout: &Layout, c: char) -> Target {
    Target::Key(layout.find_char(Layer::Letters, c).expect("letter key"))
}

fn candidates(texts: &[&str], focused: Option<usize>) -> Vec<CandidateView> {
    texts
        .iter()
        .enumerate()
        .map(|(i, t)| CandidateView {
            text: (*t).to_owned(),
            annotation: None,
            focused: focused == Some(i),
        })
        .collect()
}

/// Named sample states covering the visual states of design Sections
/// 3.4 and 3.5 (Issue #7 acceptance criteria).
pub fn sample_views(layout: &Layout) -> Vec<(&'static str, KeyboardView)> {
    let ready = KeyboardView {
        engine: EngineStatus::Ready,
        ..KeyboardView::default()
    };

    let idle = ready.clone();

    let mut hovered = ready.clone();
    hovered.hover = [Some(key(layout, 'a')), Some(key(layout, 'k'))];
    hovered.preview = PreviewView {
        context: String::new(),
        segments: vec![SegmentView {
            text: "こんにちh".into(),
            look: SegmentLook::Composing,
        }],
        caret: Some(5),
    };
    hovered.reticles = vec![
        Reticle {
            hand: 0,
            point: layout.keys[layout.find_char(Layer::Letters, 'a').unwrap()]
                .rect
                .center(),
        },
        Reticle {
            hand: 1,
            point: Point::new(
                layout.keys[layout.find_char(Layer::Letters, 'k').unwrap()]
                    .rect
                    .center()
                    .x
                    + 12.0,
                layout.keys[layout.find_char(Layer::Letters, 'k').unwrap()]
                    .rect
                    .center()
                    .y
                    - 8.0,
            ),
        },
    ];

    let mut press_locked = ready.clone();
    let enter = Target::Key(layout.find_key(Layer::Letters, KeyKind::Enter).unwrap());
    let backspace = Target::Key(layout.find_key(Layer::Letters, KeyKind::Backspace).unwrap());
    press_locked.pressed = [Some(backspace), Some(enter)];
    press_locked.preview.segments = vec![SegmentView {
        text: "ありがとう".into(),
        look: SegmentLook::Composing,
    }];
    press_locked.preview.caret = Some(5);
    press_locked.candidates = candidates(&["ありがとう", "有難う", "有り難う", "アリガトウ"], None);

    let mut preedit_segments = ready.clone();
    preedit_segments.preview = PreviewView {
        context: "明日の集合は".into(),
        segments: vec![
            SegmentView {
                text: "駅前の".into(),
                look: SegmentLook::Composing,
            },
            SegmentView {
                text: "広場".into(),
                look: SegmentLook::Focused,
            },
            SegmentView {
                text: "で".into(),
                look: SegmentLook::Composing,
            },
        ],
        caret: None,
    };
    preedit_segments.candidates = candidates(
        &[
            "広場",
            "ひろば",
            "ヒロバ",
            "広葉",
            "弘場",
            "広庭",
            "hiroba",
            "ﾋﾛﾊﾞ",
            "廣場",
        ],
        Some(0),
    );
    preedit_segments.digits_select = true;
    preedit_segments.hover[1] = Some(Target::Candidate(1));

    let mut candidate_grid = preedit_segments.clone();
    candidate_grid.grid_open = true;
    candidate_grid.hover = [None, Some(Target::GridCell(7))];
    candidate_grid.candidates = candidates(
        &[
            "広場",
            "ひろば",
            "ヒロバ",
            "広葉",
            "弘場",
            "広庭",
            "hiroba",
            "ﾋﾛﾊﾞ",
            "廣場",
            "ＨＩＲＯＢＡ",
            "Hiroba",
            "HIROBA",
        ],
        Some(0),
    );

    let mut symbols_shift = ready.clone();
    symbols_shift.layer = Layer::Symbols;
    symbols_shift.placement = PlacementView::Head;
    let mut caps = ready.clone();
    caps.shift = ShiftState::Locked;
    caps.preview.segments = vec![SegmentView {
        text: "VRChat".into(),
        look: SegmentLook::Composing,
    }];
    caps.preview.caret = Some(6);

    let mut draft_direct = ready.clone();
    draft_direct.engine = EngineStatus::Direct;
    draft_direct.delivery = DeliveryMode::Generic;
    draft_direct.draft_kept = true;
    draft_direct.placement = PlacementView::Hand;
    draft_direct.preview.segments = vec![SegmentView {
        text: "あとでおくる".into(),
        look: SegmentLook::Composing,
    }];
    draft_direct.preview.caret = Some(6);

    let mut starting = KeyboardView {
        engine: EngineStatus::Starting,
        delivery: DeliveryMode::Astarot,
        ..KeyboardView::default()
    };
    starting.preview.context = "チャット欄の入力済みテキスト、".into();

    vec![
        ("idle", idle),
        ("hovered", hovered),
        ("press_locked", press_locked),
        ("preedit_segments", preedit_segments),
        ("candidate_grid", candidate_grid),
        ("symbols_layer", symbols_shift),
        ("caps_lock", caps),
        ("draft_direct", draft_direct),
        ("starting_context", starting),
    ]
}
