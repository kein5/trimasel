//! Mixed-language evaluation suite (Issue #8): runs the language decision
//! over `tests/data/mixed_eval.tsv`, prints accuracy and false-positive
//! figures, and fails when a figure falls below its regression threshold.
//!
//! Run with `cargo test -p trimasel-modeless --test eval -- --nocapture` to
//! see the report.

use std::collections::BTreeMap;

use trimasel_modeless::{Context, Decision, Language, Stage, classify};

/// Regression thresholds. They sit a little below the figures measured when
/// the suite was written (see `docs/m3-modeless-romaji.md`); raise them
/// when the classifier improves.
const MIN_OVERALL: f64 = 0.93;
const MAX_JAPANESE_FALSE_POSITIVE: f64 = 0.02;
const MIN_ENGLISH_RECALL: f64 = 0.95;
const MIN_AMBIGUOUS: f64 = 0.90;
const MIN_MIXED_EXACT: f64 = 0.85;

struct Case {
    category: String,
    previous: Option<Language>,
    input: String,
    expected: String,
}

fn cases(data: &str) -> Vec<Case> {
    data.lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(|line| {
            let cols: Vec<&str> = line.split('\t').collect();
            assert_eq!(cols.len(), 4, "bad line: {line:?}");
            let previous = match cols[1] {
                "ja" => Some(Language::Japanese),
                "en" => Some(Language::English),
                "-" => None,
                other => panic!("bad previous {other:?}"),
            };
            Case {
                category: cols[0].to_owned(),
                previous,
                input: cols[2].to_owned(),
                expected: cols[3].to_owned(),
            }
        })
        .collect()
}

fn label(d: &Decision) -> String {
    let tag = |l: Language| match l {
        Language::Japanese => "ja",
        Language::English => "en",
    };
    if d.runs.len() == 1 {
        return tag(d.runs[0].language).to_owned();
    }
    d.runs
        .iter()
        .map(|r| format!("{}:{}", tag(r.language), r.text))
        .collect::<Vec<_>>()
        .join("|")
}

fn ratio(hit: usize, total: usize) -> f64 {
    assert!(total > 0, "cannot score an empty evaluation group");
    hit as f64 / total as f64
}

#[test]
fn mixed_language_evaluation() {
    evaluate_mixed(cases(include_str!("data/mixed_eval.tsv")));
}

#[test]
#[should_panic(expected = "no examples for mixed")]
fn missing_mixed_cases_cannot_pass_the_threshold() {
    let mut data = cases(include_str!("data/mixed_eval.tsv"));
    data.retain(|case| case.category != "mixed");
    evaluate_mixed(data);
}

fn evaluate_mixed(cases: Vec<Case>) {
    let mut per_category: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    let mut failures = Vec::new();
    let (mut ok, mut ja_total, mut ja_wrong, mut en_total, mut en_hit) = (0, 0, 0, 0, 0);
    for case in &cases {
        let ctx = Context::new(Stage::Final).with_previous(case.previous);
        let got = label(&classify(&case.input, &ctx));
        let hit = got == case.expected;
        let entry = per_category.entry(case.category.as_str()).or_default();
        entry.1 += 1;
        if hit {
            entry.0 += 1;
            ok += 1;
        } else {
            failures.push(format!(
                "  {:<13} prev={:<8} {:<28} expected {:<40} got {}",
                case.category,
                format!("{:?}", case.previous),
                case.input,
                case.expected,
                got
            ));
        }
        if case.expected == "ja" {
            ja_total += 1;
            ja_wrong += usize::from(got != "ja");
        }
        if case.expected == "en" {
            en_total += 1;
            en_hit += usize::from(got == "en");
        }
    }

    let overall = ratio(ok, cases.len());
    let ja_fp = 1.0 - ratio(ja_total - ja_wrong, ja_total);
    let en_recall = ratio(en_hit, en_total);
    let (amb_hit, amb_total) = per_category
        .get("ambiguous")
        .copied()
        .expect("no examples for ambiguous");
    let (mix_hit, mix_total) = per_category
        .get("mixed")
        .copied()
        .expect("no examples for mixed");
    let ambiguous = ratio(amb_hit, amb_total);
    let mixed = ratio(mix_hit, mix_total);

    println!("Mixed-language evaluation: {} cases", cases.len());
    for (category, (hit, total)) in &per_category {
        println!(
            "  {category:<13} {hit:>3}/{total:<3} {:6.1}%",
            100.0 * ratio(*hit, *total)
        );
    }
    println!(
        "  overall accuracy          {:6.1}% (min {:.1}%)",
        100.0 * overall,
        100.0 * MIN_OVERALL
    );
    println!(
        "  Japanese false positives  {:6.1}% ({ja_wrong}/{ja_total}, max {:.1}%)",
        100.0 * ja_fp,
        100.0 * MAX_JAPANESE_FALSE_POSITIVE
    );
    println!(
        "  English recall            {:6.1}% ({en_hit}/{en_total}, min {:.1}%)",
        100.0 * en_recall,
        100.0 * MIN_ENGLISH_RECALL
    );
    println!(
        "  ambiguous short words     {:6.1}% (min {:.1}%)",
        100.0 * ambiguous,
        100.0 * MIN_AMBIGUOUS
    );
    println!(
        "  mixed tokens (exact runs) {:6.1}% (min {:.1}%)",
        100.0 * mixed,
        100.0 * MIN_MIXED_EXACT
    );
    println!("Errors:\n{}", failures.join("\n"));

    assert!(overall >= MIN_OVERALL, "overall accuracy {overall:.3}");
    assert!(
        ja_fp <= MAX_JAPANESE_FALSE_POSITIVE,
        "Japanese false positives {ja_fp:.3}"
    );
    assert!(
        en_recall >= MIN_ENGLISH_RECALL,
        "English recall {en_recall:.3}"
    );
    assert!(ambiguous >= MIN_AMBIGUOUS, "ambiguous {ambiguous:.3}");
    assert!(mixed >= MIN_MIXED_EXACT, "mixed {mixed:.3}");
}

#[test]
fn chat_evaluation() {
    let mut seen: std::collections::HashSet<_> = cases(include_str!("data/mixed_eval.tsv"))
        .into_iter()
        .map(|case| case.input.to_ascii_lowercase())
        .collect();
    score_groups(
        &mut seen,
        cases(include_str!("data/chat_eval.tsv")),
        &[
            ("ja", 20, 20),
            ("en", 19, 20),
            ("mixed", 16, 20),
            ("syntax", 12, 12),
        ],
    );
}

#[test]
fn boundary_evaluation() {
    let mut seen = cases(include_str!("data/mixed_eval.tsv"))
        .into_iter()
        .chain(cases(include_str!("data/chat_eval.tsv")))
        .chain(cases(include_str!("data/switch_eval.tsv")))
        .map(|case| case.input.to_ascii_lowercase())
        .collect();
    score_groups(
        &mut seen,
        cases(include_str!("data/boundary_eval.tsv")),
        &[("particle", 11, 16), ("verb", 11, 16)],
    );
}

fn score_groups(
    seen: &mut std::collections::HashSet<String>,
    data: Vec<Case>,
    groups: &[(&str, usize, usize)],
) {
    let mut scores = BTreeMap::<String, (usize, usize)>::new();
    for case in data {
        assert!(
            seen.insert(case.input.to_ascii_lowercase()),
            "duplicate input: {}",
            case.input
        );
        let ctx = Context::new(Stage::Final).with_previous(case.previous);
        let got = label(&classify(&case.input, &ctx));
        let (hits, total) = scores.entry(case.category).or_default();
        *total += 1;
        if got == case.expected {
            *hits += 1;
        } else {
            println!("{} expected {} got {got}", case.input, case.expected);
        }
    }
    // Preserve each category's first result without freezing its mistakes.
    for &(category, minimum, count) in groups {
        let (hits, total) = scores[category];
        println!("chat {category}: {hits}/{total}");
        assert_eq!(total, count, "{category}");
        assert!(hits >= minimum, "{category}: {hits}/{total}");
    }
    assert_eq!(scores.len(), groups.len());
}

#[test]
fn language_switch_evaluation() {
    let mut seen: std::collections::HashSet<_> = cases(include_str!("data/mixed_eval.tsv"))
        .into_iter()
        .chain(cases(include_str!("data/chat_eval.tsv")))
        .map(|case| case.input.to_ascii_lowercase())
        .collect();
    let switches = cases(include_str!("data/switch_eval.tsv"));
    assert_eq!(switches.len(), 24);
    for (previous, expected) in [(Language::Japanese, "en"), (Language::English, "ja")] {
        let mut hits = 0;
        let mut count = 0;
        for case in switches.iter().filter(|c| c.previous == Some(previous)) {
            assert_eq!(case.expected, expected);
            assert!(
                seen.insert(case.input.to_ascii_lowercase()),
                "duplicate input: {}",
                case.input
            );
            let got = label(&classify(
                &case.input,
                &Context::new(Stage::Final).with_previous(case.previous),
            ));
            count += 1;
            if got == expected {
                hits += 1;
            } else {
                println!("{} expected {expected} got {got}", case.input);
            }
        }
        println!("switch to {expected}: {hits}/{count}");
        assert_eq!(count, 12);
        assert_eq!(hits, count, "switch to {expected}");
    }
}
