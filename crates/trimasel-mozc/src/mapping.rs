//! Translation between TRIMASEL's engine-neutral types and Mozc messages.

use trimasel_conversion::{
    Candidate, CandidateId, CandidateList, ConversionState, Key, KeyStroke, Preedit,
    PreeditSegment, SegmentStyle,
};

use crate::proto::mozc::commands::{
    self, CompositionMode, KeyEvent, Output, key_event::ModifierKey, key_event::SpecialKey,
    preedit::segment::Annotation, result::ResultType,
};

/// Builds a Mozc `KeyEvent` for one key stroke in Hiragana mode.
pub(crate) fn key_event(stroke: KeyStroke) -> KeyEvent {
    let mut event = KeyEvent {
        mode: Some(CompositionMode::Hiragana as i32),
        activated: Some(true),
        ..KeyEvent::default()
    };
    let special = match stroke.key {
        Key::Char(c) => {
            event.key_code = Some(c as u32);
            None
        }
        Key::Space => Some(SpecialKey::Space),
        Key::Enter => Some(SpecialKey::Enter),
        Key::Backspace => Some(SpecialKey::Backspace),
        Key::Delete => Some(SpecialKey::Del),
        Key::Escape => Some(SpecialKey::Escape),
        Key::Tab => Some(SpecialKey::Tab),
        Key::Left => Some(SpecialKey::Left),
        Key::Right => Some(SpecialKey::Right),
        Key::Up => Some(SpecialKey::Up),
        Key::Down => Some(SpecialKey::Down),
        Key::Home => Some(SpecialKey::Home),
        Key::End => Some(SpecialKey::End),
    };
    event.special_key = special.map(|s| s as i32);
    let m = stroke.modifiers;
    // Mozc expects SHIFT only for special keys or non-printable
    // combinations; for printable characters the shifted character itself
    // is sent (KeyEvent documentation, case E).
    let printable = matches!(stroke.key, Key::Char(_));
    if m.shift && !printable {
        event.modifier_keys.push(ModifierKey::Shift as i32);
    }
    if m.ctrl {
        event.modifier_keys.push(ModifierKey::Ctrl as i32);
    }
    if m.alt {
        event.modifier_keys.push(ModifierKey::Alt as i32);
    }
    event
}

/// A function key, used for transliteration shortcuts of the MS-IME keymap.
pub(crate) fn function_key(special: SpecialKey) -> KeyEvent {
    KeyEvent {
        special_key: Some(special as i32),
        mode: Some(CompositionMode::Hiragana as i32),
        activated: Some(true),
        ..KeyEvent::default()
    }
}

fn style(annotation: i32) -> SegmentStyle {
    match Annotation::try_from(annotation) {
        Ok(Annotation::Highlight) => SegmentStyle::Highlight,
        Ok(Annotation::Underline) => SegmentStyle::Underline,
        _ => SegmentStyle::Plain,
    }
}

/// Converts a Mozc `Output` into TRIMASEL's `ConversionState`.
pub(crate) fn conversion_state(out: &Output) -> ConversionState {
    let committed = out
        .result
        .as_ref()
        .filter(|r| r.r#type == ResultType::String as i32)
        .map(|r| r.value.clone());

    let preedit = out
        .preedit
        .as_ref()
        .map(|p| Preedit {
            segments: p
                .segment
                .iter()
                .map(|s| PreeditSegment {
                    text: s.value.clone(),
                    reading: s.key.clone().filter(|k| !k.is_empty()),
                    style: style(s.annotation),
                })
                .collect(),
            cursor: (p.cursor as usize)
                .min(p.segment.iter().map(|s| s.value.chars().count()).sum()),
        })
        .unwrap_or_default();

    let candidates = out.candidate_window.as_ref().map(candidate_list);

    ConversionState {
        committed,
        preedit,
        candidates,
        consumed: out.consumed.unwrap_or(false),
        async_pending: out
            .callback
            .as_ref()
            .is_some_and(|cb| cb.session_command.is_some())
            || out.zenz_live_correction_pending(),
        zenz_applied: out.zenz_live_correction_applied(),
    }
}

fn candidate_list(window: &commands::CandidateWindow) -> CandidateList {
    let mut focused = None;
    let mut candidates = Vec::with_capacity(window.candidate.len());
    for c in &window.candidate {
        let Some(id) = c.id else { continue };
        if window.focused_index == Some(c.index) {
            focused = Some(candidates.len());
        }
        candidates.push(Candidate {
            id: CandidateId(id),
            text: c.value.clone(),
            annotation: c
                .annotation
                .as_ref()
                .and_then(|a| a.description.clone())
                .filter(|d| !d.is_empty()),
        });
    }
    CandidateList {
        candidates,
        focused,
        total: window.size as usize,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proto::mozc::commands::{
        CandidateWindow, Preedit as MozcPreedit, Result as MozcResult, candidate_window,
        preedit::Segment,
    };
    use trimasel_conversion::Modifiers;

    #[test]
    fn printable_keys_use_key_code_and_hiragana_mode() {
        let e = key_event('k'.into());
        assert_eq!(e.key_code, Some('k' as u32));
        assert_eq!(e.special_key, None);
        assert_eq!(e.mode, Some(CompositionMode::Hiragana as i32));
        assert!(e.modifier_keys.is_empty());
    }

    #[test]
    fn shift_is_sent_with_special_keys_only() {
        let e = key_event(KeyStroke::shifted(Key::Left));
        assert_eq!(e.special_key, Some(SpecialKey::Left as i32));
        assert_eq!(e.modifier_keys, vec![ModifierKey::Shift as i32]);
        let e = key_event(KeyStroke {
            key: Key::Char('A'),
            modifiers: Modifiers {
                shift: true,
                ..Modifiers::default()
            },
        });
        assert!(e.modifier_keys.is_empty());
    }

    #[test]
    fn focus_tracks_only_candidates_with_ids() {
        let mut window = CandidateWindow {
            focused_index: Some(10),
            size: 30,
            candidate: vec![
                candidate_window::Candidate {
                    index: 9,
                    ..Default::default()
                },
                candidate_window::Candidate {
                    index: 10,
                    id: Some(-3),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let page = candidate_list(&window);
        assert_eq!(page.focused, Some(0));
        assert_eq!(page.candidates.len(), 1);
        assert_eq!(page.candidates[0].id, CandidateId(-3));
        assert_eq!(page.total, 30);

        window.focused_index = Some(9);
        assert_eq!(candidate_list(&window).focused, None);
    }

    #[test]
    fn output_maps_to_state() {
        let out = Output {
            consumed: Some(true),
            result: Some(MozcResult {
                r#type: ResultType::String as i32,
                value: "記者".into(),
                ..Default::default()
            }),
            preedit: Some(MozcPreedit {
                cursor: 2,
                segment: vec![
                    Segment {
                        annotation: Annotation::Highlight as i32,
                        value: "会議".into(),
                        value_length: 2,
                        key: Some("かいぎ".into()),
                        ..Default::default()
                    },
                    Segment {
                        annotation: Annotation::Underline as i32,
                        value: "に".into(),
                        value_length: 1,
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }),
            candidate_window: Some(CandidateWindow {
                focused_index: Some(10),
                size: 30,
                candidate: vec![
                    candidate_window::Candidate {
                        index: 9,
                        value: "会議".into(),
                        id: Some(0),
                        ..Default::default()
                    },
                    candidate_window::Candidate {
                        index: 10,
                        value: "懐疑".into(),
                        id: Some(-3),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            }),
            ..Default::default()
        };
        let s = conversion_state(&out);
        assert_eq!(s.committed.as_deref(), Some("記者"));
        assert_eq!(s.preedit.text(), "会議に");
        assert_eq!(s.preedit.focused_segment(), Some(0));
        assert_eq!(s.preedit.segments[0].reading.as_deref(), Some("かいぎ"));
        let c = s.candidates.unwrap();
        assert_eq!(c.total, 30);
        assert_eq!(c.focused, Some(1));
        assert_eq!(c.candidates[1].id, CandidateId(-3));
        assert!(s.consumed);
        assert!(!s.async_pending);
    }

    #[test]
    fn preedit_cursor_stays_within_the_displayed_text() {
        let mut out = Output {
            preedit: Some(MozcPreedit {
                cursor: 1,
                segment: ["🦀", "かな"]
                    .into_iter()
                    .map(|value| Segment {
                        value: value.into(),
                        value_length: value.chars().count() as u32,
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(conversion_state(&out).preedit.cursor, 1);
        out.preedit.as_mut().unwrap().cursor = u32::MAX;
        assert_eq!(conversion_state(&out).preedit.cursor, 3);
        out.preedit.as_mut().unwrap().segment.clear();
        assert_eq!(conversion_state(&out).preedit.cursor, 0);
    }
}
