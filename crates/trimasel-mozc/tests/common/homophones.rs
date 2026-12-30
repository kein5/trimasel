//! Validate the synthetic inputs and compare the two servers on the same cases.
use std::collections::HashSet;

const CONTROLS: [&str; 2] = [
    "atsui\tあつい\t淹れたてのお茶が\t熱い",
    "atsui\tあつい\t今日は気温が高くて\t暑い",
];

pub fn is_control(line: &str) -> bool {
    CONTROLS.contains(&line)
}

pub fn cases(data: &str) -> Vec<&str> {
    let mut seen = HashSet::new();
    let lines: Vec<_> = data.lines().collect();
    for &line in &lines {
        let fields: Vec<_> = line.split('\t').collect();
        assert_eq!(fields.len(), 4, "expected four fields in {line:?}");
        assert!(
            fields.iter().all(|field| !field.trim().is_empty()),
            "empty field in {line:?}"
        );
        assert!(
            seen.insert((fields[0], fields[2])),
            "duplicate input in {line:?}"
        );
    }
    assert_eq!(
        lines.iter().filter(|line| is_control(line)).count(),
        CONTROLS.len(),
        "missing tea or weather control"
    );
    assert!(lines.len() >= 18, "incomplete homophone evaluation");
    lines
}

pub struct Observation<'a> {
    pub case: &'a str,
    pub committed: String,
    /// One-based position on the visible page after the second Space.
    pub position: Option<usize>,
}

// The comparison is diagnostic. Passing the per-server checks alone does
// not establish that the servers select the same position or commit.
pub fn space_report(
    enabled: bool,
    mozkey: &[Observation<'_>],
    upstream: &[Observation<'_>],
) -> String {
    use std::fmt::Write;

    assert_eq!(mozkey.len(), upstream.len(), "different case counts");
    let mut report = String::new();
    let mut position_diffs = 0;
    let mut commit_diffs = 0;
    for (old, new) in mozkey.iter().zip(upstream) {
        assert_eq!(old.case, new.case, "different cases");
        let left = old.position.expect("missing selection in Mozkey");
        let right = new.position.expect("missing selection in upstream Mozc");
        if left == right && old.committed == new.committed {
            continue;
        }
        position_diffs += usize::from(left != right);
        commit_diffs += usize::from(old.committed != new.committed);
        writeln!(
            report,
            "space-diff\t{enabled}\t{}\t{left}\t{right}\t{}\t{}",
            old.case, old.committed, new.committed,
        )
        .unwrap();
    }
    writeln!(
        report,
        "space-summary\t{enabled}\tcases={}\tposition_diffs={position_diffs}\tcommit_diffs={commit_diffs}",
        mozkey.len(),
    )
    .unwrap();
    report
}
