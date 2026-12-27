//! Visual snapshot tests of the keyboard canvas (Issue #7 acceptance:
//! deterministic headless snapshots across key states).
//!
//! - Scene snapshots (`tests/snapshots/*.scene.txt`) cover layout, colors,
//!   states, and text placement without depending on fonts.
//! - Raster fingerprints with no fonts (`raster-nofont.txt`) cover the
//!   `tiny-skia` output bit for bit.
//! - With the fonts of the machine running the test, rendering twice must
//!   give identical pixels, and Japanese legends must produce ink.
//!
//! Set `TRIMASEL_UPDATE_SNAPSHOTS=1` to rewrite the golden files and
//! `TRIMASEL_SNAPSHOT_DIR=<folder>` to also write PNG images for review.

use std::path::{Path, PathBuf};

use trimasel_ui::layout::Target;
use trimasel_ui::samples::sample_views;
use trimasel_ui::{
    KeyKind, KeyboardView, Layer, Layout, NoFonts, Renderer, RgbaImage, Strings, Theme,
    build_scene, png, system_fonts,
};

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("snapshots")
}

fn updating() -> bool {
    std::env::var_os("TRIMASEL_UPDATE_SNAPSHOTS").is_some()
}

fn check_golden(name: &str, actual: &str) {
    let path = golden_dir().join(name);
    if updating() {
        std::fs::create_dir_all(golden_dir()).unwrap();
        std::fs::write(&path, actual).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("missing golden file {}", path.display()))
        .replace("\r\n", "\n");
    if expected != actual {
        let line = expected
            .lines()
            .zip(actual.lines())
            .position(|(a, b)| a != b)
            .unwrap_or(expected.lines().count().min(actual.lines().count()));
        panic!(
            "{name} differs from the golden file at line {}:\n  expected: {:?}\n  actual:   {:?}",
            line + 1,
            expected.lines().nth(line),
            actual.lines().nth(line)
        );
    }
}

fn sample(layout: &Layout, name: &str) -> KeyboardView {
    sample_views(layout)
        .into_iter()
        .find(|(n, _)| *n == name)
        .unwrap()
        .1
}

#[test]
fn beam_opacity_scales_the_fade_and_edges_without_changing_rgb() {
    for (alpha, top, bottom, edge) in [(255, 40, 190, 63), (128, 20, 95, 32), (0, 0, 0, 0)] {
        let beam = trimasel_ui::beam_image(trimasel_ui::Color::rgba(10, 20, 30, alpha), 3, 2);
        assert_eq!(beam.pixel(1, 0), [10, 20, 30, top]);
        assert_eq!(beam.pixel(1, 1), [10, 20, 30, bottom]);
        assert_eq!(beam.pixel(0, 1), [10, 20, 30, edge]);
        assert_eq!(beam.pixel(2, 1), [10, 20, 30, edge]);
    }
}

#[test]
fn scene_snapshots_match_golden_files() {
    let layout = Layout::standard();
    let (theme, strings) = (Theme::default(), Strings::japanese());
    for (name, view) in sample_views(&layout) {
        let scene = build_scene(&layout, &view, &theme, &strings);
        check_golden(&format!("{name}.scene.txt"), &scene.snapshot());
    }
}

#[test]
fn raster_without_fonts_is_bit_exact() {
    let layout = Layout::standard();
    let (theme, strings) = (Theme::default(), Strings::japanese());
    let mut renderer = Renderer::new(&NoFonts);
    let mut lines = String::new();
    for (name, view) in sample_views(&layout) {
        let img = renderer.render(&build_scene(&layout, &view, &theme, &strings));
        assert_eq!((img.width, img.height), (1600, 800));
        lines.push_str(&format!("{name} {:016x}\n", img.fingerprint()));
    }
    check_golden("raster-nofont.txt", &lines);
}

#[test]
fn key_states_are_visible_in_pixels() {
    let layout = Layout::standard();
    let (theme, strings) = (Theme::default(), Strings::japanese());
    let mut renderer = Renderer::new(&NoFonts);
    let mut render = |name: &str| {
        renderer.render(&build_scene(
            &layout,
            &sample(&layout, name),
            &theme,
            &strings,
        ))
    };
    let idle = render("idle");
    let hovered = render("hovered");
    let pressed = render("press_locked");
    let grid = render("candidate_grid");
    // A point inside the cap, away from the legend and the border.
    let probe = |img: &RgbaImage, t: Target| {
        let cap = layout.cap_rect(t);
        img.pixel((cap.x + 10.0) as u32, (cap.y + cap.h / 2.0) as u32)
    };
    let rgb = |c: trimasel_ui::Color| [c.r, c.g, c.b, 255];
    let k = Target::Key(layout.find_char(Layer::Letters, 'k').unwrap());
    let enter = Target::Key(layout.find_key(Layer::Letters, KeyKind::Enter).unwrap());
    let backspace = Target::Key(layout.find_key(Layer::Letters, KeyKind::Backspace).unwrap());
    assert_eq!(probe(&idle, k), rgb(theme.key));
    assert_eq!(probe(&hovered, k), rgb(theme.hover_fill));
    assert_eq!(probe(&pressed, enter), rgb(theme.hand[1]));
    assert_eq!(probe(&pressed, backspace), rgb(theme.hand[0]));
    assert_eq!(probe(&grid, Target::GridCell(7)), rgb(theme.hover_fill));
    // The hover border uses the hovering hand's color.
    let cap = layout.cap_rect(k);
    let border = hovered.pixel((cap.x + cap.w / 2.0) as u32, (cap.y + 2.0) as u32);
    assert_eq!(border, rgb(theme.hand[1]));
}

#[test]
fn rendering_with_system_fonts_is_deterministic() {
    let layout = Layout::standard();
    let (theme, strings) = (Theme::default(), Strings::japanese());
    let provider = system_fonts(None);
    let mut a = Renderer::new(provider.as_ref());
    let mut b = Renderer::new(provider.as_ref());
    let out_dir = std::env::var_os("TRIMASEL_SNAPSHOT_DIR").map(PathBuf::from);
    if let Some(dir) = &out_dir {
        std::fs::create_dir_all(dir).unwrap();
    }
    for (name, view) in sample_views(&layout) {
        let scene = build_scene(&layout, &view, &theme, &strings);
        let first = a.render(&scene);
        let again = a.render(&scene);
        let fresh = b.render(&scene);
        assert_eq!(first, again, "{name}: cached glyphs change nothing");
        assert_eq!(first, fresh, "{name}: same fonts give the same pixels");
        if let Some(dir) = &out_dir {
            let png = png::encode_rgba(first.width, first.height, &first.data);
            std::fs::write(dir.join(format!("{name}.png")), png).unwrap();
        }
    }
    if a.face_count() == 0 {
        eprintln!("no system fonts found; legend ink was not checked");
        return;
    }
    // The Japanese legend of the space key ("Space / 変換") produces ink.
    let img = a.render(&build_scene(
        &layout,
        &sample(&layout, "idle"),
        &theme,
        &strings,
    ));
    let space = layout.cap_rect(Target::Key(
        layout.find_key(Layer::Letters, KeyKind::Space).unwrap(),
    ));
    let mut ink = 0;
    for y in space.y as u32..space.bottom() as u32 {
        for x in space.x as u32..space.right() as u32 {
            if img.pixel(x, y)[0] > 200 {
                ink += 1;
            }
        }
    }
    assert!(ink > 200, "legend pixels in the space key: {ink}");
}

#[test]
fn expanded_candidate_tracks_the_laser_and_locked_press_above_the_grid() {
    use trimasel_ui::Item;
    let layout = Layout::standard();
    let mut view = sample(&layout, "candidate_grid");
    view.candidates.truncate(2);
    view.candidates[0].text = "東京都千代田区丸の内一丁目一番地甲".into();
    view.candidates[1].text = "東京都千代田区丸の内一丁目一番地乙".into();
    view.hover = [None, Some(Target::GridCell(1))];
    for index in [1, 0] {
        let scene = build_scene(&layout, &view, &Theme::default(), &Strings::japanese());
        assert!(scene.items.iter().any(|item| matches!(item,
            Item::Text {rect, text, ..} if rect.y >= layout.strip.y
                && rect.bottom() <= layout.strip.bottom() && rect.right() <= layout.more.x
                && text == &view.candidates[index].text)));
        view.pressed[0] = Some(Target::GridCell(0));
    }
    view.candidates.truncate(1);
    for (base, mark) in [
        ('は', '\u{3099}'),
        ('は', '\u{309a}'),
        ('ﾊ', 'ﾞ'),
        ('ﾊ', 'ﾟ'),
        ('葛', '\u{e0100}'),
        ('❤', '\u{fe0f}'),
        ('✈', '\u{fe0e}'),
    ] {
        let text = format!("{}{base}{mark}{}", "あ".repeat(29), "い".repeat(29));
        view.candidates[0].text = text.clone();
        let scene = build_scene(&layout, &view, &Theme::default(), &Strings::japanese());
        let lines: Vec<_> = scene
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Text { rect, text, .. }
                    if rect.y >= layout.strip.y
                        && rect.bottom() <= layout.strip.bottom()
                        && rect.x > layout.strip.x
                        && rect.right() <= layout.more.x =>
                {
                    Some(text.as_str())
                }
                _ => None,
            })
            .collect();
        assert!(lines.len() > 1);
        assert_eq!(lines.concat(), text);
        assert!(lines.iter().all(|line| !line.starts_with(mark)));
    }
    view.grid_open = false;
    assert!(view.hit_context().more_enabled);
}

#[test]
fn long_composition_keeps_the_caret_and_focused_segment_visible() {
    use trimasel_ui::{SegmentLook, SegmentView};
    let layout = Layout::standard();
    let theme = Theme::default();
    let mut view = KeyboardView::default();
    view.preview.context = "前🦀".into();
    for text in ["か", "な"] {
        view.preview.segments.push(SegmentView {
            text: text.into(),
            look: SegmentLook::Composing,
        });
    }
    for (cursor, expected) in [
        (None, None),
        (Some(0), Some(2)),
        (Some(1), Some(3)),
        (Some(2), Some(4)),
        (Some(3), Some(4)),
        (Some(usize::MAX), Some(4)),
    ] {
        view.preview.caret = cursor;
        let scene = build_scene(&layout, &view, &theme, &Strings::japanese());
        let caret = scene.items.iter().find_map(|item| match item {
            trimasel_ui::Item::Spans { caret, .. } => caret.map(|(at, _)| at),
            _ => None,
        });
        assert_eq!(caret, expected, "cursor {cursor:?}");
    }

    let mut renderer = Renderer::new(system_fonts(None).as_ref());
    if renderer.face_count() == 0 {
        return;
    }
    let mut view = KeyboardView::default();
    view.preview.context = "context ".repeat(20);
    view.preview.segments.push(SegmentView {
        text: "abcdefghij".repeat(15),
        look: SegmentLook::Composing,
    });
    let visible = |image: &RgbaImage, color: trimasel_ui::Color| {
        (80..180).any(|y| (40..1560).any(|x| image.pixel(x, y) == [color.r, color.g, color.b, 255]))
    };
    for caret in [0, 5, 75, 148, 150] {
        view.preview.caret = Some(caret);
        let image = renderer.render_keyboard(&layout, &view, &theme, &Strings::english());
        assert!(visible(&image, theme.caret), "caret {caret}");
    }
    view.preview.segments.insert(
        0,
        SegmentView {
            text: "focus".into(),
            look: SegmentLook::Focused,
        },
    );
    let image = renderer.render_keyboard(&layout, &view, &theme, &Strings::english());
    assert!(visible(&image, theme.focused_segment));
}

#[test]
fn candidate_suffix_remains_distinct_in_both_layouts() {
    let layout = Layout::standard();
    let mut renderer = Renderer::new(system_fonts(None).as_ref());
    if renderer.face_count() == 0 {
        return;
    }
    let mut view = sample(&layout, "candidate_grid");
    view.candidates.truncate(1);
    view.hover = [None, None];
    for grid in [false, true] {
        view.grid_open = grid;
        let mut render = |suffix| {
            view.candidates[0].text = format!("{}{}", "abcdefgh".repeat(6), suffix);
            renderer.render_keyboard(&layout, &view, &Theme::default(), &Strings::english())
        };
        let a = render('A');
        let b = render('B');
        let cell = layout.cap_rect(if grid {
            Target::GridCell(0)
        } else {
            Target::Candidate(0)
        });
        assert!(
            (cell.y as u32..cell.bottom() as u32)
                .any(|y| (cell.x as u32..cell.right() as u32)
                    .any(|x| a.pixel(x, y) != b.pixel(x, y)))
        );
    }
}

#[test]
fn annotated_strip_keeps_body_and_note_ink_separate() {
    use trimasel_ui::{CandidateView, Item};
    let layout = Layout::standard();
    let mut renderer = Renderer::new(system_fonts(None).as_ref());
    let mut view = KeyboardView::default();
    for (strings, body, note) in [
        (Strings::japanese(), "お疲れ様", "ご挨拶"),
        (Strings::english(), "Flying", "Greeting"),
    ] {
        view.candidates = vec![CandidateView {
            text: body.into(),
            annotation: Some(note.into()),
            focused: false,
        }];
        let scene = build_scene(&layout, &view, &Theme::default(), &strings);
        let bounds = |label: &str| {
            scene
                .items
                .iter()
                .find_map(|item| match item {
                    Item::Text { text, rect, .. } if text == label => Some(*rect),
                    _ => None,
                })
                .unwrap()
        };
        let separated = bounds(body).bottom() <= bounds(note).y;
        if renderer.face_count() > 0 {
            // Remove drawing commands after layout so the body stays in its annotated position.
            let mut render = |omit: &[&str]| {
                let mut control = scene.clone();
                control.items.retain(
                    |item| !matches!(item, Item::Text {text,..} if omit.contains(&text.as_str())),
                );
                renderer.render(&control)
            };
            let blank = render(&[body, note]);
            let body_only = render(&[note]);
            let note_only = render(&[body]);
            let both = render(&[]);
            assert!(body_only.data != blank.data);
            assert!(note_only.data != blank.data);
            let cap = layout.cap_rect(Target::Candidate(0));
            let mut shared = 0;
            for y in cap.y as u32..cap.bottom() as u32 {
                for x in cap.x as u32..cap.right() as u32 {
                    let bg = blank.pixel(x, y);
                    let a = body_only.pixel(x, y);
                    let b = note_only.pixel(x, y);
                    if a != bg && b != bg {
                        shared += 1;
                    } else {
                        assert_eq!(both.pixel(x, y), if a != bg { a } else { b });
                    }
                }
            }
            assert_eq!(shared, 0, "{body} / {note}");
        }
        assert!(separated);
    }
}

#[test]
fn word_underline_tracks_the_selected_half_during_hover_and_press() {
    use trimasel_ui::WordSide;
    let layout = Layout::standard();
    let theme = Theme::default();
    let mut renderer = Renderer::new(&NoFonts);
    let mut view = sample(&layout, "word_latin");
    let key = Target::Key(
        layout
            .find_key(Layer::Letters, KeyKind::WordOverride)
            .unwrap(),
    );
    let cap = layout.cap_rect(key);
    view.hover = [Some(key), None];
    for side in [WordSide::Latin, WordSide::Japanese] {
        view.word = Some(side);
        for pressed in [false, true] {
            view.pressed = [pressed.then_some(key), None];
            let image = renderer.render_keyboard(&layout, &view, &theme, &Strings::japanese());
            let (bar, fill) = if pressed {
                (theme.legend_on_hand, theme.hand[0])
            } else {
                (theme.focus, theme.hover_fill)
            };
            for (half, at) in [(WordSide::Latin, 0.25), (WordSide::Japanese, 0.75)] {
                let c = if half == side { bar } else { fill };
                assert_eq!(
                    image.pixel((cap.x + cap.w * at) as u32, (cap.bottom() - 14.0) as u32),
                    [c.r, c.g, c.b, 255],
                    "{side:?}, pressed={pressed}"
                );
            }
        }
    }
}

#[test]
fn candidate_dots_hide_when_top_row_is_shifted_or_on_symbols() {
    use trimasel_ui::{Item, ShiftState};

    let layout = Layout::standard();
    let theme = Theme::default();
    let strings = Strings::japanese();
    let mut view = sample(&layout, "preedit_segments");
    assert!(view.digits_select);

    let count_dots = |v: &KeyboardView| {
        build_scene(&layout, v, &theme, &strings)
            .items
            .iter()
            .filter(|item| {
                matches!(
                    item,
                    Item::Fill {
                        rect,
                        radius,
                        color,
                    } if rect.y >= layout.keys_area.y
                        && (rect.w - 12.0).abs() < 1e-3
                        && (rect.h - 12.0).abs() < 1e-3
                        && (*radius - 6.0).abs() < 1e-3
                        && *color == theme.focus
                )
            })
            .count()
    };

    assert_eq!(count_dots(&view), 7);

    for shift in [ShiftState::Once, ShiftState::Locked] {
        view.shift = shift;
        let scene = build_scene(&layout, &view, &theme, &strings);
        assert_eq!(count_dots(&view), 0, "no dots under {shift:?}");
        for (i, expected) in ['!', '@', '#', '$', '%', '^', '&'].into_iter().enumerate() {
            let cap = layout.cap_rect(Target::Key(i));
            assert!(
                scene.items.iter().any(|item| matches!(
                    item,
                    Item::Text { rect, text, .. }
                        if *rect == cap && text == &expected.to_string()
                )),
                "top-row key {i} shows {expected} under {shift:?}"
            );
        }
    }

    view.shift = ShiftState::Off;
    view.layer = Layer::Symbols;
    assert_eq!(count_dots(&view), 0, "no dots on symbols layer");
}
