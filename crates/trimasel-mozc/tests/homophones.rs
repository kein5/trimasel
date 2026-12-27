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
