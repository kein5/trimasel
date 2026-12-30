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
        position: Some(position),
        committed: committed.to_owned(),
    }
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
        homophones::space_report(true, &old, &new),
        "space-diff\ttrue\tmoved\t2\t6\t音\t音\n\
         space-diff\ttrue\tchanged\t3\t3\t川\t皮\n\
         space-diff\ttrue\tboth\t2\t4\t熱い\tアツい\n\
         space-diff\ttrue\tsame rank\t2\t2\t雨\t飴\n\
         space-summary\ttrue\tcases=5\tposition_diffs=2\tcommit_diffs=3\n"
    );
    assert_eq!(
        homophones::space_report(false, &old, &old),
        "space-summary\tfalse\tcases=5\tposition_diffs=0\tcommit_diffs=0\n"
    );
}

#[test]
#[should_panic(expected = "different case counts")]
fn space_report_cannot_skip_a_missing_result() {
    homophones::space_report(false, &[after_space("one", 1, "朝")], &[]);
}

#[test]
#[should_panic(expected = "different cases")]
fn space_report_cannot_compare_different_contexts() {
    let a = [after_space("ame\tあめ\t空から降る\t雨", 1, "雨")];
    let b = [after_space("ame\tあめ\t口に入れてなめる\t飴", 1, "雨")];
    homophones::space_report(true, &a, &b);
}

#[test]
#[should_panic(expected = "missing selection")]
fn space_report_needs_an_explicit_position_on_both_servers() {
    let old = [after_space("one", 1, "朝")];
    let mut new = [after_space("one", 1, "朝")];
    new[0].position = None;
    homophones::space_report(false, &old, &new);
}
