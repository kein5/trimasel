//! Sample keyboard states for snapshot tests and the desktop preview
//! (`trimasel --render-preview`).

use crate::geom::Point;
use crate::layout::{KeyKind, Layer, Layout, Target};
use crate::view::{
    ButtonLook, CandidateView, DeliveryMode, EngineStatus, KeyboardView, PanelButton, PanelText,
    PanelView, PlacementView, PreviewView, Reticle, SegmentLook, SegmentView, ShiftState, WordSide,
    wrap_text,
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

    // The word being typed stays as typed: the `英` side of the key is lit.
    let mut word_latin = ready.clone();
    word_latin.word = Some(WordSide::Latin);
    word_latin.preview.context = "今日は".into();
    word_latin.preview.segments = vec![SegmentView {
        text: "make".into(),
        look: SegmentLook::Composing,
    }];
    word_latin.preview.caret = Some(4);
    word_latin.candidates = candidates(&["make", "まけ", "負け"], Some(0));

    // Keys are typed as they are; nothing typed is shown.
    let mut private_typing = ready.clone();
    private_typing.private = true;

    let mut menu = ready.clone();
    menu.hover[1] = Some(Target::MenuItem(1));
    menu.panel = Some(PanelView {
        title: "メニュー".into(),
        items: vec![
            PanelButton::new("パスワードなどを入力する")
                .detail("オン：変換せず、覚えません")
                .look(ButtonLook::On),
            PanelButton::new("変換の学習を消す").detail("よく使う変換と「英／あ」の選び方"),
            PanelButton::new("文脈から漢字を選ぶ（Zenz）")
                .detail("確認中…")
                .enabled(false),
            PanelButton::new("ライセンス").detail("TRIMASELと同梱物の表記"),
            PanelButton::new("保存データを消して終了").detail("TRIMASELを削除する前に使います"),
            PanelButton::new("変換の設定")
                .detail("入力中の変換と学習")
                .enabled(false),
        ],
        buttons: vec![PanelButton::new("キーボードに戻る")],
        ..PanelView::default()
    });

    // A long text read page by page; the first choice unlocks on the last
    // page.
    let mut text_panel = ready.clone();
    text_panel.panel = Some(PanelView {
        title: "Zenzモデルをダウンロードしますか？".into(),
        note: "ページ 1 / 3".into(),
        lines: wrap_text(
            "Zenzは、入力中の語の前後にある文章から、より適した漢字を選ぶ機能です。\n\n\
             ダウンロードサイズ：73,871,936バイト（73.9 MB）\n\
             SHA-256：29c223d4c23327b80fd13ebb5ab2555057a46317997d5da391584ffbef0db673",
            PanelText::Small.columns(),
        ),
        text: PanelText::Small,
        buttons: vec![
            PanelButton::new("ダウンロード（73.9 MB）")
                .look(ButtonLook::Primary)
                .enabled(false),
            PanelButton::new("ファイルから追加…"),
            PanelButton::new("今はしない"),
            PanelButton::new("前のページ").enabled(false),
            PanelButton::new("次のページ"),
        ],
        ..PanelView::default()
    });

    // A notice that waits for its answer: the menu button is locked.
    let mut notice = ready.clone();
    notice.pressed[0] = Some(Target::PanelButton(0));
    notice.panel = Some(PanelView {
        title: "文字を送れませんでした".into(),
        lines: vec![
            "入力先のウィンドウが受け取りませんでした。".into(),
            "まだ送れていない文字：今日は".into(),
        ],
        buttons: vec![
            PanelButton::new("もう一度送る").look(ButtonLook::Primary),
            PanelButton::new("この文字を捨てる").look(ButtonLook::Danger),
        ],
        modal: true,
        ..PanelView::default()
    });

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
        ("word_latin", word_latin),
        ("private_typing", private_typing),
        ("menu", menu),
        ("text_panel", text_panel),
        ("notice", notice),
    ]
}
