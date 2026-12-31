//! Validate the synthetic inputs and compare the two servers on the same cases.
use std::collections::HashSet;
use std::fmt::Write;
use trimasel_conversion::ConversionState;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selection {
    Initial,
    OneSpace,
    TwoSpaces,
}

/// Keep only the shape of decoded replies, never their text or IDs. A single
/// Space may not correspond to a single server call.
#[derive(Default)]
pub enum SpaceReplies {
    #[default]
    None,
    One {
        window: &'static str,
        words: &'static str,
    },
    Multiple,
}

impl SpaceReplies {
    pub fn record(&mut self, output: &trimasel_mozc::proto::mozc::commands::Output) {
        if !matches!(self, Self::None) {
            *self = Self::Multiple;
            return;
        }
        let window = match &output.candidate_window {
            None => "missing",
            Some(page) if page.candidate.is_empty() => "empty",
            Some(page) => match page.focused_index {
                None => "unfocused",
                Some(i) => match page.candidate.iter().find(|c| c.index == i) {
                    None => "outside",
                    Some(c) if c.id.is_none() => "no_id",
                    Some(_) => "focused",
                },
            },
        };
        // The flat list has its own offset. It cannot supply the page position.
        let words = match &output.all_candidate_words {
            None => "missing",
            Some(list) if list.candidates.is_empty() => "empty",
            Some(list) => match list.focused_index {
                None => "unfocused",
                Some(i) if (i as usize) < list.candidates.len() => "focused",
                Some(_) => "outside",
            },
        };
        *self = Self::One { window, words };
    }
}

impl std::fmt::Display for SpaceReplies {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::None => f.write_str("replies=0"),
            Self::One { window, words } => write!(f, "replies=1\twindow={window}\twords={words}"),
            Self::Multiple => f.write_str("replies=multiple"),
        }
    }
}

/// Describe the page TRIMASEL returns after a press of Space. The first five
/// candidates alone cannot distinguish an absent page from an empty one.
pub fn space_page(state: &ConversionState) -> (&'static str, Option<usize>) {
    let Some(page) = &state.candidates else {
        return ("missing", None);
    };
    let Some(focus) = page.focused else {
        return if page.candidates.is_empty() {
            ("empty", None)
        } else {
            ("unfocused", None)
        };
    };
    let selected = page
        .candidates
        .get(focus)
        .expect("selection outside the returned page");
    let segment = state.preedit.focused_segment().expect("focused segment");
    assert!(
        selected.text == state.preedit.segments[segment].text,
        "selection differs from the focused segment"
    );
    ("focused", Some(focus + 1))
}

pub fn rank(position: Option<usize>) -> String {
    position.map_or_else(|| "-".to_owned(), |n| n.to_string())
}

pub struct Observation<'a> {
    pub case: &'a str,
    pub committed: String,
    pub steps: Option<SpaceSteps>,
    /// First five entries on the returned page, in order. Empty if none were returned.
    pub top: Vec<String>,
    /// One-based position on the visible page when the server reports a selection.
    pub position: Option<usize>,
}

/// What the caller saw before Space and after the first press in this trial.
pub struct SpaceSteps {
    pub before: String,
    pub first: String,
    pub first_position: Option<usize>,
}

fn compare_positions(a: Option<usize>, b: Option<usize>) -> &'static str {
    match (a, b) {
        (Some(a), Some(b)) if a == b => "same",
        (Some(_), Some(_)) => "different",
        _ => "unknown",
    }
}

// Compare within one trial. The first press of a two-press sequence may
// start with a different preview than a separate one-press trial.
pub fn step_report(
    selection: Selection,
    enabled: bool,
    mozkey: &[Observation<'_>],
    upstream: &[Observation<'_>],
) -> String {
    assert_ne!(selection, Selection::Initial);
    assert_eq!(mozkey.len(), upstream.len(), "different case counts");
    let mut report = String::new();
    for (index, (old, new)) in mozkey.iter().zip(upstream).enumerate() {
        assert_eq!(old.case, new.case, "different cases");
        let a = old.steps.as_ref().expect("missing Mozkey steps");
        let b = new.steps.as_ref().expect("missing upstream steps");
        writeln!(
            report,
            "space-steps\t{selection:?}\t{enabled}\tcase={}/{}\tbefore_equal={}\tfirst_equal={}\tfirst_position={}\tcommit_equal={}\tfinal_position={}",
            index + 1,
            mozkey.len(),
            a.before == b.before,
            a.first == b.first,
            compare_positions(a.first_position, b.first_position),
            old.committed == new.committed,
            compare_positions(old.position, new.position),
        )
        .unwrap();
    }
    report
}

// The comparison is diagnostic. Passing the per-server checks alone does
// not establish that the servers select the same position or commit.
pub fn space_report(
    selection: Selection,
    enabled: bool,
    mozkey: &[Observation<'_>],
    upstream: &[Observation<'_>],
) -> String {
    assert_eq!(mozkey.len(), upstream.len(), "different case counts");
    let tag = match selection {
        Selection::OneSpace => "first-space",
        Selection::TwoSpaces => "space",
        Selection::Initial => panic!("no Space pressed"),
    };
    let mut report = String::new();
    let mut compared = 0;
    let mut position_diffs = 0;
    let mut commit_diffs = 0;
    for (old, new) in mozkey.iter().zip(upstream) {
        assert_eq!(old.case, new.case, "different cases");
        // The first Space can convert without opening a candidate list.
        if let (Some(left), Some(right)) = (old.position, new.position) {
            compared += 1;
            position_diffs += usize::from(left != right);
        } else {
            assert_eq!(
                selection,
                Selection::OneSpace,
                "missing selection after second Space"
            );
        }
        if old.position == new.position && old.committed == new.committed {
            continue;
        }
        commit_diffs += usize::from(old.committed != new.committed);
        writeln!(
            report,
            "{tag}-diff\t{enabled}\t{}\t{}\t{}\t{}\t{}",
            old.case,
            rank(old.position),
            rank(new.position),
            old.committed,
            new.committed,
        )
        .unwrap();
    }
    let coverage = if selection == Selection::OneSpace {
        format!("\tpositions_compared={compared}")
    } else {
        String::new()
    };
    writeln!(
        report,
        "{tag}-summary\t{enabled}\tcases={}\tposition_diffs={position_diffs}\tcommit_diffs={commit_diffs}{coverage}",
        mozkey.len(),
    )
    .unwrap();
    report
}

// A missing page can explain a difference without saying anything about ranking.
pub fn page_report(
    selection: Selection,
    enabled: bool,
    mozkey: &[Observation<'_>],
    upstream: &[Observation<'_>],
) -> String {
    assert_eq!(mozkey.len(), upstream.len(), "different case counts");
    let mut report = String::new();
    let mut empty_mozkey = 0;
    let mut empty_upstream = 0;
    let mut both_empty = 0;
    let mut page_diffs = 0;
    for (old, new) in mozkey.iter().zip(upstream) {
        assert_eq!(old.case, new.case, "different cases");
        let (a, b) = (&old.top, &new.top);
        empty_mozkey += usize::from(a.is_empty());
        empty_upstream += usize::from(b.is_empty());
        both_empty += usize::from(a.is_empty() && b.is_empty());
        if a == b {
            continue;
        }
        page_diffs += 1;
        let first = a.iter().zip(b).take_while(|(x, y)| x == y).count() + 1;
        writeln!(
            report,
            "page-diff\t{selection:?}\t{enabled}\t{}\t{}\t{}\t{first}",
            old.case,
            a.len(),
            b.len()
        )
        .unwrap();
    }
    writeln!(
        report,
        "page-summary\t{selection:?}\t{enabled}\tcases={}\tempty_mozkey={empty_mozkey}\tempty_upstream={empty_upstream}\tboth_empty={both_empty}\tpage_diffs={page_diffs}",
        mozkey.len()
    ).unwrap();
    report
}
