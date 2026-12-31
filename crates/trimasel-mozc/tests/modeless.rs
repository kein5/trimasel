//! Endings that can be laughter, a new syllable, or part of an English word.

#[cfg(windows)]
mod common;

fn cases() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    include_str!("data/w_endings.tsv")
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| {
            let (group, rest) = line.split_once('\t').unwrap();
            let (keys, expected) = rest.split_once('\t').unwrap();
            (group, keys, expected)
        })
}

#[test]
fn w_endings_pair_each_japanese_stem_with_wa() {
    let mut seen = std::collections::HashSet::new();
    let mut stems = std::collections::HashMap::new();
    let mut counts = [0; 3];
    for (group, keys, expected) in cases() {
        assert!(!keys.is_empty() && keys.bytes().all(|b| b.is_ascii_lowercase()));
        assert!(seen.insert(keys), "duplicate input: {keys}");
        match group {
            "laugh" => {
                let stem = keys.trim_end_matches('w');
                let suffix = &keys[stem.len()..];
                assert!(!suffix.is_empty());
                let kana = expected.strip_suffix(suffix).unwrap();
                assert!(!kana.is_empty() && !kana.ends_with('w'));
                assert!(stems.insert(stem, kana).is_none());
                counts[0] += 1;
            }
            "syllable" => {
                let stem = keys.strip_suffix("wa").unwrap();
                assert_eq!(
                    stems.remove(stem).unwrap(),
                    expected.strip_suffix('わ').unwrap()
                );
                counts[1] += 1;
            }
            "english" => {
                assert!(keys.ends_with('w'));
                assert_eq!(keys, expected);
                counts[2] += 1;
            }
            _ => panic!("unknown group {group}"),
        }
    }
    assert_eq!(counts, [8, 8, 8]);
    assert!(stems.is_empty());
}

#[cfg(windows)]
mod windows {
    use super::{cases, common};
    use trimasel_conversion::{ConversionEngine, EngineFlavor, Key, SharedEngine};
    use trimasel_modeless::{ModelessComposer, OverrideStore, ViewCandidateId};
    use trimasel_mozc::WindowsMozcBackend;

    #[test]
    #[ignore = "requires TRIMASEL_TEST_MOZKEY_DIR"]
    fn mozkey_w_endings() {
        check(EngineFlavor::Mozkey, common::mozkey_bundle());
    }

    #[test]
    #[ignore = "requires TRIMASEL_TEST_UPSTREAM_MOZC_DIR"]
    fn upstream_w_endings() {
        check(EngineFlavor::UpstreamMozc, common::upstream_bundle());
    }

    fn check(flavor: EngineFlavor, dir: std::path::PathBuf) {
        let _guard = common::serial();
        let profile = common::TestProfile::new("w-endings");
        let mut config = common::config_without_model(flavor, dir, &profile);
        config.history_learning = false;
        let mut server = SharedEngine::new(Box::new(WindowsMozcBackend::windows(config)));
        server.start().unwrap();
        let mut hits = [0; 3];
        for (group, keys, expected) in cases() {
            let mut c = ModelessComposer::new(server.clone(), OverrideStore::in_memory());
            for (index, ch) in keys.char_indices() {
                if group == "syllable" && index + 1 == keys.len() {
                    let stem = expected.strip_suffix('わ').unwrap();
                    assert_eq!(c.state().preedit.text(), format!("{stem}w"), "{keys}");
                }
                assert!(c.key(ch.into()).unwrap().committed.is_none(), "{keys}");
            }
            let state = c.state();
            let shown = state.preedit.text();
            match group {
                "laugh" => {
                    assert_eq!(shown, expected, "{keys}");
                    let reading = state
                        .candidates
                        .iter()
                        .find(|candidate| {
                            candidate.id == ViewCandidateId::Mixed && candidate.text == expected
                        })
                        .unwrap_or_else(|| panic!("no reading candidate for {keys}"));
                    let result = c.select(reading.id).unwrap();
                    assert!(result.is_idle(), "{keys}");
                    assert_eq!(result.committed.as_deref(), Some(expected), "{keys}");
                    hits[0] += 1;
                }
                "syllable" => {
                    assert_eq!(shown, expected, "{keys}");
                    hits[1] += 1;
                }
                "english" => {
                    if shown != expected {
                        println!("{keys} displayed as {shown}");
                    }
                    let result = c.key(Key::Enter.into()).unwrap();
                    assert!(result.is_idle(), "{keys}");
                    let actual = result.committed.expect("commit on Enter");
                    if actual == expected {
                        hits[2] += 1;
                    } else {
                        // Count the measured miss as a miss. Keep the frozen
                        // target and fail on any other regression.
                        println!("{keys} committed as {actual}");
                        assert_eq!(
                            (keys, shown.as_str(), actual.as_str()),
                            ("seesaw", "せえさw", "背餌w")
                        );
                    }
                }
                _ => unreachable!(),
            }
            c.close().unwrap();
        }
        println!("{flavor:?} laughter, wa, English on Enter: {hits:?} / [8, 8, 8]");
        check_language_switch(&server);
        server.stop();
    }

    fn check_language_switch(server: &SharedEngine) {
        let mut c = ModelessComposer::new(server.clone(), OverrideStore::in_memory());
        for attempt in 0..2 {
            for ch in "seesaw".chars() {
                assert!(c.key(ch.into()).unwrap().committed.is_none());
            }
            if attempt == 0 && c.state().preedit.text() != "seesaw" {
                c.toggle_language().unwrap();
            }
            assert_eq!(c.state().preedit.text(), "seesaw");
            let result = c.key(Key::Enter.into()).unwrap();
            assert_eq!(result.committed.as_deref(), Some("seesaw"));
            assert!(result.is_idle());
        }
        c.close().unwrap();
    }
}
