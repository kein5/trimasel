//! License texts TRIMASEL shows (design Section 6.2, places 2 and 4).
//!
//! The license screen is built from the same files that ship in the
//! package: `LICENSE` and `NOTICE.md` are compiled in, so the screen and the
//! files cannot drift apart. The attribution of an optional model is added
//! while that model is installed.

use crate::catalog::{Lang, ModelSpec};

/// TRIMASEL's own license (`LICENSE`).
pub const TRIMASEL_LICENSE: &str = {
    // Bound the bytes checked by the ZIP builder so a truncated license
    // cannot match a prefix of the embedded license screen.
    let framed = concat!(
        "TRIMASEL_LICENSE_BEGIN\0",
        include_str!("../../../LICENSE"),
        "\0TRIMASEL_LICENSE_END"
    );
    let body = framed.split_at("TRIMASEL_LICENSE_BEGIN\0".len()).1;
    body.split_at(body.len() - "\0TRIMASEL_LICENSE_END".len()).0
};

/// Third-party notices (`NOTICE.md`).
pub const NOTICE_MD: &str = {
    // Bound the bytes checked by the ZIP builder so a truncated notice
    // cannot match a prefix of the embedded license screen.
    let framed = concat!(
        "TRIMASEL_NOTICE_BEGIN\0",
        include_str!("../../../NOTICE.md"),
        "\0TRIMASEL_NOTICE_END"
    );
    let body = framed.split_at("TRIMASEL_NOTICE_BEGIN\0".len()).1;
    body.split_at(body.len() - "\0TRIMASEL_NOTICE_END".len()).0
};

/// One block of the license screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LicenseSection {
    pub title: String,
    pub body: &'static str,
}

/// Contents of the About / License screen, in display order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LicenseScreen {
    pub sections: Vec<LicenseSection>,
}

/// Builds the license screen. `installed` lists the optional models that
/// [`ModelStore::check`](crate::ModelStore::check) reported as ready.
pub fn license_screen(lang: Lang, installed: &[&ModelSpec]) -> LicenseScreen {
    let version = env!("CARGO_PKG_VERSION");
    let mut sections = vec![LicenseSection {
        title: match lang {
            Lang::En => format!("TRIMASEL {version} (MIT License)"),
            Lang::Ja => format!("TRIMASEL {version}（MITライセンス）"),
        },
        body: TRIMASEL_LICENSE,
    }];
    for spec in installed {
        sections.push(LicenseSection {
            title: match lang {
                Lang::En => format!("Installed optional model: {}", spec.name_en),
                Lang::Ja => format!("導入済みの任意モデル: {}", spec.name_ja),
            },
            body: spec.attribution(lang),
        });
    }
    sections.push(LicenseSection {
        title: match lang {
            Lang::En => "Third-party notices".to_owned(),
            Lang::Ja => "サードパーティ製コンポーネントの表記".to_owned(),
        },
        body: NOTICE_MD,
    });
    LicenseScreen { sections }
}

/// Write this marker at the start of a line or after a hyphen and whitespace
/// so both this check and the ZIP builder recognize it in `NOTICE.md`.
pub const PENDING_MARKER: &str = "[PENDING:";

fn is_pending_line(line: &str) -> bool {
    let line = line.trim_start();
    let line = match line.strip_prefix('-') {
        Some(rest) if rest.starts_with(char::is_whitespace) => rest.trim_start(),
        _ => line,
    };
    // Fold ASCII only. Accept dotted and dotless I explicitly so the
    // release check has the same meaning in every locale.
    [PENDING_MARKER, "[PENDİNG:", "[PENDıNG:"]
        .iter()
        .any(|marker| {
            line.get(..marker.len())
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(marker))
        })
}

/// Lines of `NOTICE.md` that still carry a pending marker. A release
/// package must not be built while any remain.
pub fn pending_notice_lines() -> Vec<&'static str> {
    pending_lines_in(NOTICE_MD)
}

fn pending_lines_in(notice: &str) -> Vec<&str> {
    // Like Get-Content, skip one initial UTF-8 BOM and accept CR, LF and CRLF.
    notice
        .strip_prefix('\u{feff}')
        .unwrap_or(notice)
        .split(['\r', '\n'])
        .filter(|line| is_pending_line(line))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{CATALOG, ZENZ_V3_2_SMALL};

    const DESIGN_MD: &str = include_str!("../../../docs/design.md");
    const CARGO_LOCK: &str = include_str!("../../../Cargo.lock");
    const OPTIONAL_HEADING: &str = "## 6. Optional components downloaded on request";

    /// The English part of NOTICE.md before and after the heading for
    /// optional downloads.
    fn split_at_optional() -> (&'static str, &'static str) {
        NOTICE_MD
            .split_once(OPTIONAL_HEADING)
            .expect("NOTICE.md has the optional-components heading")
    }

    #[test]
    fn notice_carries_the_attribution_of_every_downloadable_model() {
        // Design Section 6.2, place 4: English text under the heading for
        // optional components; the Japanese section repeats it in Japanese.
        let (_, optional) = split_at_optional();
        for spec in CATALOG {
            assert!(optional.contains(spec.attribution_en), "{}", spec.id);
            assert!(NOTICE_MD.contains(spec.attribution_ja), "{}", spec.id);
        }
    }

    #[test]
    fn design_document_and_catalog_use_the_same_attribution_text() {
        assert!(DESIGN_MD.contains(ZENZ_V3_2_SMALL.attribution_en));
        assert!(DESIGN_MD.contains(ZENZ_V3_2_SMALL.attribution_ja));
        assert!(DESIGN_MD.contains(ZENZ_V3_2_SMALL.download_url));
    }

    #[test]
    fn notice_reproduces_the_required_upstream_notices() {
        for required in [
            // Mozc / Mozkey (BSD-3-Clause) and the Mozkey line (V1 rule 5).
            "Copyright 2010-2018, Google Inc.",
            "Neither the name of Google Inc. nor the names of its",
            "Includes code from Mozkey (https://github.com/koyasi777/mozkey), \
             distributed under the same BSD-3-Clause terms as Mozc.",
            "Copyright 2026 Mozkey contributors.",
            "simplified_azik.LICENSE",
            "shingetsu.LICENSE",
            "seoto.LICENSE",
            "seoto.BSD-LICENSE",
            // dictionary_oss: IPAdic (NAIST), ICOT, Okinawa.
            "Copyright 2000, 2001, 2002, 2003 Nara Institute of Science",
            "NO WARRANTY",
            "Public Domain Dataです。",
            // Components from Mozc's credits.
            "Copyright 2008 Google Inc.",
            "Copyright (c) 2019 Yibo Cai",
            "Copyright 2022 Google LLC",
            "KEN_ALL.CSV",
            "JIGYOSYO.CSV",
            "Copyright (c) 2009-2014 by the contributors listed in CREDITS.TXT",
            "Copyright 2024 Mozilla Foundation",
            "Copyright (c) 2023 Jeffrey Quesnelle and Bowen Peng",
            "Copyright (c) 2023 https://github.com/cmp-nct",
            "Copyright (c) 2011, Hiroyuki Komatsu, Shoji Ogura, Tsuyoshi Horo",
            "Tamachi phonetic kanji alphabet development team",
            "Copyright (c) Microsoft Corporation. All rights reserved.",
            // llama.cpp and vendored code.
            "Copyright (c) 2023-2026 The ggml authors",
            "Copyright (c) 2017 yhirose",
            "Copyright (c) 2013-2025 Niels Lohmann",
            "Copyright (c) 2012-2021 Yann Collet",
            "Copyright (c) 2021 William Casarin",
            // Rust crates.
            "Copyright (c) 2018 Carl Lerche",
            "Copyright (c) Microsoft Corporation.",
            "UNICODE LICENSE V3",
            // Apache-2.0 (Abseil, prost) in full.
            "Version 2.0, January 2004",
            "END OF TERMS AND CONDITIONS",
        ] {
            assert!(NOTICE_MD.contains(required), "NOTICE.md lacks: {required}");
        }
    }

    #[test]
    fn notice_names_no_excluded_component_as_shipped() {
        // Qt (LGPL-3.0) and the `daily` dictionary are excluded (V1 rule 5).
        let (shipped, _) = split_at_optional();
        for line in shipped.lines().filter(|l| l.starts_with('|')) {
            assert!(!line.contains("Qt"), "{line}");
            assert!(!line.contains("LGPL"), "{line}");
            assert!(!line.contains("daily"), "{line}");
        }
    }

    #[test]
    fn every_crate_in_cargo_lock_is_listed_in_notice() {
        let mut missing = Vec::new();
        for block in CARGO_LOCK.split("[[package]]").skip(1) {
            let field = |key: &str| {
                block.lines().find_map(|l| {
                    l.strip_prefix(key)
                        .and_then(|v| v.trim().strip_prefix("= "))
                        .map(|v| v.trim_matches('"'))
                })
            };
            let (Some(name), Some(version)) = (field("name "), field("version ")) else {
                continue;
            };
            if field("source ").is_none() {
                continue; // a TRIMASEL workspace crate
            }
            let listed = NOTICE_MD
                .lines()
                .any(|l| l.contains(&format!("`{name}`")) && l.contains(version));
            if !listed {
                missing.push(format!("{name} {version}"));
            }
        }
        assert!(
            missing.is_empty(),
            "add these crates to NOTICE.md (Rust crates table) after checking their licenses: {missing:?}"
        );
    }

    #[test]
    fn license_screen_shows_model_attribution_only_while_installed() {
        let version = env!("CARGO_PKG_VERSION");
        let without = license_screen(Lang::En, &[]);
        assert_eq!(without.sections.len(), 2);
        assert_eq!(
            without.sections[0].title,
            format!("TRIMASEL {version} (MIT License)")
        );
        assert_eq!(without.sections[0].body, include_str!("../../../LICENSE"));
        assert_eq!(without.sections[1].body, NOTICE_MD);

        let with = license_screen(Lang::Ja, &[&ZENZ_V3_2_SMALL]);
        assert_eq!(with.sections.len(), 3);
        assert_eq!(
            with.sections[0].title,
            format!("TRIMASEL {version}（MITライセンス）")
        );
        assert_eq!(with.sections[1].body, ZENZ_V3_2_SMALL.attribution_ja);
        assert!(with.sections[1].title.contains(ZENZ_V3_2_SMALL.name_ja));
    }

    #[test]
    fn pending_items_keep_their_indentation_and_order() {
        let notice = "  -  [PENDING: first]  \n-\t[PENDING: second]\r\n\t-\u{3000}[PENDING: third]\n\
                      -[PENDING: no space]\n- - [PENDING: nested]\n";
        assert_eq!(
            pending_lines_in(notice),
            [
                "  -  [PENDING: first]  ",
                "-\t[PENDING: second]",
                "\t-\u{3000}[PENDING: third]",
            ]
        );
    }

    #[test]
    fn pending_items_follow_file_and_line_boundaries() {
        let notice = "\u{feff}[PENDING: first]\rtext\r[PENDING: second]\r\n\
                      \u{feff}[PENDING: not at file start]\n[PENDING: last]";
        assert_eq!(
            pending_lines_in(notice),
            ["[PENDING: first]", "[PENDING: second]", "[PENDING: last]"]
        );
    }

    #[test]
    fn all_ascii_and_turkish_case_variants_block_release() {
        let mut labels = vec![String::new()];
        for choices in ["Pp", "Ee", "Nn", "Dd", "Iiİı", "Nn", "Gg"] {
            labels = labels
                .iter()
                .flat_map(|prefix| choices.chars().map(move |c| format!("{prefix}{c}")))
                .collect();
        }
        assert_eq!(labels.len(), 256);
        for label in labels {
            let line = format!("  -\t[{label}: check]");
            assert_eq!(pending_lines_in(&line), [line.as_str()]);
        }
        for text in [
            "[PENDiNG]",
            "See [pending:",
            "-[pendıng:",
            "[PENDİNGS:",
            "[PENDI\u{307}NG:",
            "[PENDあNG:",
        ] {
            assert!(!is_pending_line(text), "{text}");
        }
    }

    #[test]
    fn pending_markers_are_recognized_only_at_line_start() {
        assert!(is_pending_line("[PENDING: x]"));
        assert!(is_pending_line("  - [PENDING: x]"));
        assert!(!is_pending_line("Lines marked `[PENDING: …]` are open."));
        assert!(!is_pending_line("[PENDING] without a colon"));
        // Every marker in NOTICE.md closes on the same line.
        for line in pending_notice_lines() {
            assert!(line.trim_end().ends_with(']'), "{line}");
        }
    }
}
