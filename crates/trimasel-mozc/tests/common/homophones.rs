//! Validate the comparison inputs before starting either conversion engine.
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
