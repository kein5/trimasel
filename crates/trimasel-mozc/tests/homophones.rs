//! Check the shared data without requiring the Windows bundles or a model.
#[path = "common/homophones.rs"]
mod homophones;

const DATA: &str = include_str!("data/homophones.tsv");

#[test]
fn control_pairs_are_identified_by_content_after_reordering() {
    let mut lines = homophones::cases(DATA);
    lines.reverse();
    let reordered = lines.join("\n");
    let controls: Vec<_> = homophones::cases(&reordered)
        .into_iter()
        .filter(|line| homophones::is_control(line))
        .collect();
    assert_eq!(controls.len(), 2);
    assert!(controls.iter().any(|line| line.ends_with("\t熱い")));
    assert!(controls.iter().any(|line| line.ends_with("\t暑い")));
}

#[test]
#[should_panic(expected = "missing tea or weather control")]
fn changing_a_control_answer_cannot_weaken_the_comparison() {
    homophones::cases(&DATA.replace("\t暑い", "\t熱い"));
}

#[test]
#[should_panic(expected = "duplicate input")]
fn repeating_a_case_cannot_replace_coverage() {
    homophones::cases(&format!(
        "{}\n{}",
        DATA.trim_end(),
        DATA.lines().next().unwrap()
    ));
}

#[test]
#[should_panic(expected = "expected four fields")]
fn an_extra_column_cannot_silently_replace_the_expected_commit() {
    homophones::cases(&format!("{}\textra", DATA.trim_end()));
}

fn after_space<'a>(case: &'a str, position: usize, committed: &str) -> homophones::Observation<'a> {
    homophones::Observation {
        case,
        steps: None,
        position: Some(position),
        committed: committed.to_owned(),
        top: Vec::new(),
    }
}

fn with_page() -> trimasel_conversion::ConversionState {
    use trimasel_conversion::{
        Candidate, CandidateId, CandidateList, ConversionState, PreeditSegment, SegmentStyle,
    };

    let mut state = ConversionState::default();
    state.preedit.segments.push(PreeditSegment {
        text: "雨".into(),
        reading: None,
        style: SegmentStyle::Highlight,
    });
    // Neither the text nor the first five entries identify the selection.
    state.candidates = Some(CandidateList {
        total: 12,
        candidates: (0..6)
            .map(|i| Candidate {
                id: CandidateId(20 + i),
                text: "雨".into(),
                annotation: None,
            })
            .collect(),
        focused: None,
    });
    state
}

#[test]
fn space_distinguishes_a_missing_page_from_a_missing_selection() {
    let mut state = with_page();
    assert_eq!(homophones::space_page(&state), ("unfocused", None));
    state.candidates.as_mut().unwrap().focused = Some(5);
    assert_eq!(homophones::space_page(&state), ("focused", Some(6)));
    state.candidates.as_mut().unwrap().focused = Some(0);
    assert_eq!(homophones::space_page(&state), ("focused", Some(1)));

    let page = state.candidates.as_mut().unwrap();
    page.focused = None;
    page.candidates.clear();
    assert_eq!(homophones::space_page(&state), ("empty", None));
    state.candidates = None;
    assert_eq!(homophones::space_page(&state), ("missing", None));
}

#[test]
#[should_panic(expected = "selection differs from the focused segment")]
fn space_still_checks_the_selected_text() {
    let mut state = with_page();
    state.candidates.as_mut().unwrap().focused = Some(0);
    state.preedit.segments[0].text = "飴".into();
    homophones::space_page(&state);
}

#[test]
#[should_panic(expected = "selection outside the returned page")]
fn space_rejects_a_selection_outside_the_page() {
    homophones::space_page(&trimasel_conversion::ConversionState {
        candidates: Some(trimasel_conversion::CandidateList {
            focused: Some(0),
            ..Default::default()
        }),
        ..Default::default()
    });
}

#[test]
fn space_report_distinguishes_position_changes_from_commit_changes() {
    let old = [
        after_space("match", 1, "朝"),
        after_space("moved", 2, "音"),
        after_space("changed", 3, "川"),
        after_space("both", 2, "熱い"),
        after_space("same rank", 2, "雨"),
    ];
    let new = [
        after_space("match", 1, "朝"),
        after_space("moved", 6, "音"),
        after_space("changed", 3, "皮"),
        after_space("both", 4, "アツい"),
        after_space("same rank", 2, "飴"),
    ];
    assert_eq!(
        homophones::space_report(homophones::Selection::TwoSpaces, true, &old, &new),
        "space-diff\ttrue\tmoved\t2\t6\t音\t音\n\
         space-diff\ttrue\tchanged\t3\t3\t川\t皮\n\
         space-diff\ttrue\tboth\t2\t4\t熱い\tアツい\n\
         space-diff\ttrue\tsame rank\t2\t2\t雨\t飴\n\
         space-summary\ttrue\tcases=5\tposition_diffs=2\tcommit_diffs=3\n"
    );
    assert_eq!(
        homophones::space_report(homophones::Selection::TwoSpaces, false, &old, &old),
        "space-summary\tfalse\tcases=5\tposition_diffs=0\tcommit_diffs=0\n"
    );
}

#[test]
fn first_space_compares_commits_even_when_no_selection_is_visible() {
    let mut old = [
        after_space("same", 1, "朝"),
        after_space("hidden", 1, "雨"),
        after_space("one side", 1, "道"),
        after_space("both", 1, "会う"),
    ];
    let mut new = [
        after_space("same", 1, "朝"),
        after_space("hidden", 1, "飴"),
        after_space("one side", 2, "道"),
        after_space("both", 3, "合う"),
    ];
    old[1].position = None;
    new[1].position = None;
    old[2].position = None;
    assert_eq!(
        homophones::space_report(homophones::Selection::OneSpace, true, &old, &new),
        "first-space-diff\ttrue\thidden\t-\t-\t雨\t飴\n\
         first-space-diff\ttrue\tone side\t-\t2\t道\t道\n\
         first-space-diff\ttrue\tboth\t1\t3\t会う\t合う\n\
         first-space-summary\ttrue\tcases=4\tposition_diffs=1\tcommit_diffs=2\tpositions_compared=2\n"
    );
}

#[test]
#[should_panic(expected = "different case counts")]
fn space_report_cannot_skip_a_missing_result() {
    homophones::space_report(
        homophones::Selection::TwoSpaces,
        false,
        &[after_space("one", 1, "朝")],
        &[],
    );
}

#[test]
#[should_panic(expected = "different cases")]
fn space_report_cannot_compare_different_contexts() {
    let a = [after_space("ame\tあめ\t空から降る\t雨", 1, "雨")];
    let b = [after_space("ame\tあめ\t口に入れてなめる\t飴", 1, "雨")];
    homophones::space_report(homophones::Selection::TwoSpaces, true, &a, &b);
}

#[test]
#[should_panic(expected = "missing selection")]
fn space_report_needs_an_explicit_position_on_both_servers() {
    let old = [after_space("one", 1, "朝")];
    let mut new = [after_space("one", 1, "朝")];
    new[0].position = None;
    homophones::space_report(homophones::Selection::TwoSpaces, false, &old, &new);
}

fn initial_page<'a>(case: &'a str, entries: &[&str]) -> homophones::Observation<'a> {
    homophones::Observation {
        case,
        steps: None,
        position: None,
        committed: "雨".to_owned(),
        top: entries.iter().map(|item| (*item).to_owned()).collect(),
    }
}

#[test]
fn page_comparison_separates_missing_candidates_from_changed_order() {
    let old = [
        initial_page("no entries", &[]),
        initial_page("only upstream", &[]),
        initial_page("only mozkey", &["雨"]),
        initial_page("only mozkey pair", &["雨", "飴"]),
        initial_page("shorter", &["雨", "飴", "天"]),
        initial_page("longer", &["雨", "飴", "天", "あめ"]),
        initial_page("reordered", &["雨", "天", "飴"]),
        initial_page("unchanged", &["雨", "雨"]),
    ];
    let new = [
        initial_page("no entries", &[]),
        initial_page("only upstream", &["雨"]),
        initial_page("only mozkey", &[]),
        initial_page("only mozkey pair", &[]),
        initial_page("shorter", &["雨", "飴"]),
        initial_page("longer", &["雨", "飴", "天", "あめ", "アメ"]),
        initial_page("reordered", &["雨", "飴", "天"]),
        initial_page("unchanged", &["雨", "雨"]),
    ];
    assert_eq!(
        homophones::page_report(homophones::Selection::Initial, true, &old, &new),
        "page-diff\tInitial\ttrue\tonly upstream\t0\t1\t1\n\
         page-diff\tInitial\ttrue\tonly mozkey\t1\t0\t1\n\
         page-diff\tInitial\ttrue\tonly mozkey pair\t2\t0\t1\n\
         page-diff\tInitial\ttrue\tshorter\t3\t2\t3\n\
         page-diff\tInitial\ttrue\tlonger\t4\t5\t5\n\
         page-diff\tInitial\ttrue\treordered\t3\t3\t2\n\
         page-summary\tInitial\ttrue\tcases=8\tempty_mozkey=2\tempty_upstream=3\tboth_empty=1\tpage_diffs=6\n"
    );
}

#[test]
fn different_selections_can_share_the_same_page() {
    let mut old = after_space("rain", 1, "雨");
    let mut new = after_space("rain", 2, "飴");
    old.top = vec!["雨".to_owned(), "飴".to_owned()];
    new.top = old.top.clone();
    assert_eq!(
        homophones::page_report(homophones::Selection::TwoSpaces, false, &[old], &[new]),
        "page-summary\tTwoSpaces\tfalse\tcases=1\tempty_mozkey=0\tempty_upstream=0\tboth_empty=0\tpage_diffs=0\n"
    );
}

#[test]
#[should_panic(expected = "different cases")]
fn page_comparison_rejects_different_contexts() {
    let left = [initial_page("rain", &["雨"])];
    let right = [initial_page("candy", &["雨"])];
    homophones::page_report(homophones::Selection::Initial, true, &left, &right);
}

#[test]
#[should_panic(expected = "different case counts")]
fn page_comparison_rejects_incomplete_results() {
    let left = [initial_page("rain", &["雨"])];
    homophones::page_report(homophones::Selection::Initial, false, &left, &[]);
}

fn two_presses<'a>(
    case: &'a str,
    before: &str,
    first: &str,
    first_position: Option<usize>,
    committed: &str,
    position: usize,
) -> homophones::Observation<'a> {
    let mut row = after_space(case, position, committed);
    row.steps = Some(homophones::SpaceSteps {
        before: before.to_owned(),
        first: first.to_owned(),
        first_position,
    });
    row
}

#[test]
fn compare_space_steps_even_if_a_difference_disappears_before_commit() {
    let old = [
        two_presses("preview", "朝", "麻", None, "朝", 2),
        two_presses("first", "音", "音", Some(1), "音", 2),
        two_presses("second", "川", "川", Some(1), "川", 2),
        two_presses("position", "雨", "雨", Some(6), "飴", 3),
    ];
    let new = [
        two_presses("preview", "麻", "麻", None, "朝", 2),
        two_presses("first", "音", "おと", None, "音", 2),
        two_presses("second", "川", "川", Some(1), "皮", 2),
        two_presses("position", "雨", "雨", Some(1), "飴", 2),
    ];
    assert_eq!(
        homophones::step_report(homophones::Selection::TwoSpaces, true, &old, &new),
        "space-steps\tTwoSpaces\ttrue\tcase=1/4\tbefore_equal=false\tfirst_equal=true\tfirst_position=unknown\tcommit_equal=true\tfinal_position=same\n\
         space-steps\tTwoSpaces\ttrue\tcase=2/4\tbefore_equal=true\tfirst_equal=false\tfirst_position=unknown\tcommit_equal=true\tfinal_position=same\n\
         space-steps\tTwoSpaces\ttrue\tcase=3/4\tbefore_equal=true\tfirst_equal=true\tfirst_position=same\tcommit_equal=false\tfinal_position=same\n\
         space-steps\tTwoSpaces\ttrue\tcase=4/4\tbefore_equal=true\tfirst_equal=true\tfirst_position=different\tcommit_equal=true\tfinal_position=different\n"
    );
}

#[test]
fn matching_first_commits_do_not_imply_matching_positions() {
    let mut a = two_presses("one", "よる", "夜", None, "夜", 1);
    a.position = None;
    let b = two_presses("one", "よる", "夜", Some(1), "夜", 1);
    assert_eq!(
        homophones::step_report(homophones::Selection::OneSpace, false, &[a], &[b]),
        "space-steps\tOneSpace\tfalse\tcase=1/1\tbefore_equal=true\tfirst_equal=true\tfirst_position=unknown\tcommit_equal=true\tfinal_position=unknown\n"
    );
}

#[test]
#[should_panic(expected = "different cases")]
fn step_comparison_checks_the_case_before_comparing_the_text() {
    let a = two_presses("one", "よる", "夜", None, "夜", 1);
    let b = two_presses("two", "よる", "夜", None, "夜", 1);
    homophones::step_report(homophones::Selection::TwoSpaces, true, &[a], &[b]);
}

#[test]
fn a_flat_list_selection_does_not_supply_a_missing_window_position() {
    use trimasel_mozc::proto::mozc::commands::{
        CandidateList, CandidateWindow, CandidateWord, Output, candidate_window::Candidate,
    };
    let describe = |output: &Output| {
        let mut trace = homophones::SpaceReplies::default();
        trace.record(output);
        trace.to_string()
    };
    let mut output = Output::default();
    assert_eq!(
        describe(&output),
        "replies=1\twindow=missing\twords=missing"
    );
    output.all_candidate_words = Some(CandidateList {
        candidates: vec![CandidateWord::default()],
        focused_index: Some(0),
        ..Default::default()
    });
    assert_eq!(
        describe(&output),
        "replies=1\twindow=missing\twords=focused"
    );
    output.candidate_window = Some(CandidateWindow::default());
    assert_eq!(describe(&output), "replies=1\twindow=empty\twords=focused");

    // A window can start beyond the first page. Match indices, not array offsets.
    let mut page = CandidateWindow {
        size: 12,
        candidate: vec![Candidate {
            index: 10,
            value: "試験用".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    for (focus, id, expected) in [
        (None, None, "unfocused"),
        (Some(0), Some(-3), "outside"),
        (Some(10), None, "no_id"),
        (Some(10), Some(-3), "focused"),
    ] {
        page.focused_index = focus;
        page.candidate[0].id = id;
        output.candidate_window = Some(page.clone());
        assert_eq!(
            describe(&output),
            format!("replies=1\twindow={expected}\twords=focused")
        );
    }
}

#[test]
fn only_one_reply_can_explain_a_single_space_press() {
    use trimasel_mozc::proto::mozc::commands::{CandidateList, CandidateWord, Output};
    let mut replies = homophones::SpaceReplies::default();
    assert_eq!(replies.to_string(), "replies=0");
    for (count, index, expected) in [
        (0, None, "empty"),
        (1, None, "unfocused"),
        (1, Some(1), "outside"),
    ] {
        let output = Output {
            all_candidate_words: Some(CandidateList {
                candidates: vec![CandidateWord::default(); count],
                focused_index: index,
                ..Default::default()
            }),
            ..Default::default()
        };
        replies.record(&output);
        assert_eq!(
            replies.to_string(),
            format!("replies=1\twindow=missing\twords={expected}")
        );
        replies.record(&Output::default());
        replies.record(&output);
        assert_eq!(std::mem::take(&mut replies).to_string(), "replies=multiple");
    }
}
