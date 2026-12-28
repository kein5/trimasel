//! File behavior of the override store (`overrides.json`).

mod fake;

use trimasel_modeless::{Language, OverrideStore};

#[test]
fn choices_survive_a_restart() {
    let dir = fake::temp_dir("store-restart");
    let path = dir.join("profile").join("overrides.json");
    let mut s = OverrideStore::open(&path).unwrap();
    assert!(s.is_empty(), "a missing file is an empty store");
    s.record("kein", Language::English).unwrap();
    s.record("tsuika \"quoted\" \\ token", Language::Japanese)
        .unwrap();
    assert_eq!(s.writes(), 2);
    assert!(!dir.join("profile").join("overrides.json.tmp").exists());

    let reopened = OverrideStore::open(&path).unwrap();
    assert_eq!(reopened.len(), 2);
    assert_eq!(reopened.get("kein").unwrap().prefer, Language::English);
    assert_eq!(
        reopened.get("tsuika \"quoted\" \\ token").unwrap().prefer,
        Language::Japanese
    );
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(
        text.contains("\"format\": \"trimasel-overrides\""),
        "{text}"
    );
    assert!(text.contains("\"version\": 1"), "{text}");
}

#[test]
fn failed_save_removes_temporary_history_and_allows_retry() {
    let dir = fake::temp_dir("store-save-error");
    let path = dir.join("overrides.json");
    let tmp = dir.join("overrides.json.tmp");
    let mut store = OverrideStore::open(&path).unwrap();
    std::fs::create_dir(&path).unwrap();

    assert!(store.record("example", Language::English).is_err());
    assert!(path.is_dir());
    assert_eq!(store.writes(), 0);
    assert!(!tmp.exists());

    std::fs::remove_dir(&path).unwrap();
    store.record("retry", Language::Japanese).unwrap();
    assert_eq!(store.writes(), 1);
    assert!(!tmp.exists());
    let reopened = OverrideStore::open(path).unwrap();
    assert_eq!(reopened.get("example").unwrap().prefer, Language::English);
    assert_eq!(reopened.get("retry").unwrap().prefer, Language::Japanese);
}

#[test]
fn saving_another_word_or_clearing_history_finishes_a_pending_removal() {
    for clear in [false, true] {
        let dir = fake::temp_dir(if clear {
            "clear-pending"
        } else {
            "save-pending"
        });
        let path = dir.join("overrides.json");
        let tmp = dir.join("overrides.json.tmp");
        let mut store = OverrideStore::open(&path).unwrap();
        store.record("make", Language::English).unwrap();
        std::fs::create_dir(&tmp).unwrap();
        assert!(store.forget("make").is_err());
        assert!(store.forget("make").is_err());
        std::fs::remove_dir(&tmp).unwrap();
        if clear {
            store.clear().unwrap();
        } else {
            store.record("other", Language::Japanese).unwrap();
        }
        let writes = store.writes();
        assert!(!store.forget("make").unwrap());
        assert_eq!(store.writes(), writes);
        assert_eq!(path.exists(), !clear);
        let reopened = OverrideStore::open(&path).unwrap();
        assert!(reopened.get("make").is_none());
        assert_eq!(reopened.get("other").is_some(), !clear);
    }
}

#[test]
fn saved_choice_numbers_default_only_when_absent() {
    let path = fake::temp_dir("store-numbers").join("overrides.json");
    let document = |fields: &str| {
        format!(
            r#"{{"format":"trimasel-overrides","version":1,"entries":[{{"token":"kana","prefer":"english"{fields}}}]}}"#
        )
    };
    std::fs::write(&path, document("")).unwrap();
    let entry = OverrideStore::open(&path).unwrap().get("kana").unwrap();
    assert_eq!((entry.count, entry.seq), (1, 0));

    let largest = document(r#","count":18446744073709551615,"seq":18446744073709551615"#);
    std::fs::write(&path, largest).unwrap();
    let entry = OverrideStore::open(&path).unwrap().get("kana").unwrap();
    assert_eq!((entry.count, entry.seq), (u32::MAX, u64::MAX));

    for field in ["count", "seq"] {
        for value in ["-1", "1.5", "null", r#""2""#, "18446744073709551616"] {
            let body = document(&format!(r#","{field}":{value}"#));
            std::fs::write(&path, &body).unwrap();
            let err = OverrideStore::open(&path).unwrap_err();
            assert_eq!(
                err.kind(),
                std::io::ErrorKind::InvalidData,
                "{field}={value}"
            );
            assert_eq!(std::fs::read_to_string(&path).unwrap(), body);
        }
    }
}

#[test]
fn recording_after_the_largest_sequence_preserves_eviction_order() {
    let path = fake::temp_dir("store-sequence").join("overrides.json");
    std::fs::write(
        &path,
        r#"{"format":"trimasel-overrides","version":1,"entries":[
            {"token":"recent","prefer":"english","seq":18446744073709551615},
            {"token":"old","prefer":"english","seq":1}
        ]}"#,
    )
    .unwrap();
    let mut store = OverrideStore::open(&path).unwrap();
    store.set_capacity(2);
    store.record("new", Language::Japanese).unwrap();
    assert!(store.get("old").is_none());

    let mut reopened = OverrideStore::open(&path).unwrap();
    assert!(reopened.get("recent").unwrap().seq < reopened.get("new").unwrap().seq);
    reopened.set_capacity(2);
    reopened.record("latest", Language::English).unwrap();
    assert!(reopened.get("recent").is_none());
    assert_eq!(reopened.get("new").unwrap().prefer, Language::Japanese);
    assert_eq!(reopened.get("latest").unwrap().prefer, Language::English);
}

#[test]
fn repeated_tokens_keep_the_latest_choice_before_eviction() {
    let path = fake::temp_dir("store-repeated-token").join("overrides.json");
    let text = r#"{"format":"trimasel-overrides","version":1,"entries":[
        {"token":"make","prefer":"japanese","seq":8,"count":3},
        {"token":"make","prefer":"english","seq":2,"count":7},
        {"token":"Make","prefer":"english","seq":5},
        {"token":"Make","prefer":"japanese","seq":5}
    ]}"#;
    std::fs::write(&path, text).unwrap();

    let mut store = OverrideStore::open(&path).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    assert_eq!(store.len(), 2);
    let choice = store.get("make").unwrap();
    assert_eq!(
        (choice.prefer, choice.seq, choice.count),
        (Language::Japanese, 8, 3)
    );
    assert_eq!(store.get("Make").unwrap().prefer, Language::Japanese);
    store.set_capacity(1);
    assert!(store.get("make").is_some());
}

#[test]
fn opening_an_oversized_store_keeps_the_latest_choices_without_rewriting_it() {
    use trimasel_modeless::store::DEFAULT_CAPACITY;

    let path = fake::temp_dir("store-capacity").join("overrides.json");
    let entries = (0..DEFAULT_CAPACITY + 2)
        .rev()
        .map(|i| format!(r#"{{"token":"item{i}","prefer":"english","seq":{i}}}"#))
        .collect::<Vec<_>>()
        .join(",");
    let text = format!(r#"{{"format":"trimasel-overrides","version":1,"entries":[{entries}]}}"#);
    std::fs::write(&path, &text).unwrap();

    let mut store = OverrideStore::open(&path).unwrap();
    assert_eq!(store.len(), DEFAULT_CAPACITY);
    assert!(store.get("item0").is_none());
    assert!(store.get("item1").is_none());
    assert!(store.get("item2").is_some());
    store.set_capacity(1);
    assert_eq!(store.len(), 1);
    let newest = format!("item{}", DEFAULT_CAPACITY + 1);
    assert!(store.get(&newest).is_some());
    assert_eq!(store.writes(), 0);
    assert_eq!(std::fs::read_to_string(path).unwrap(), text);
}

#[test]
fn opening_a_bom_prefixed_store_preserves_choices_until_the_next_save() {
    let path = fake::temp_dir("store-bom").join("overrides.json");
    let mut store = OverrideStore::open(&path).unwrap();
    store.record("kana", Language::English).unwrap();
    let saved = std::fs::read_to_string(&path).unwrap();
    let marked = format!("\u{feff}{saved}");
    std::fs::write(&path, &marked).unwrap();

    let mut reopened = OverrideStore::open(&path).unwrap();
    assert_eq!(reopened.get("kana").unwrap().prefer, Language::English);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), marked);
    reopened.record("sora", Language::Japanese).unwrap();
    assert!(
        !std::fs::read_to_string(&path)
            .unwrap()
            .starts_with('\u{feff}')
    );
    assert_eq!(OverrideStore::open(&path).unwrap().len(), 2);
}

#[test]
fn damaged_files_are_reported_and_left_alone() {
    let dir = fake::temp_dir("store-damaged");
    for (name, body) in [
        (
            "signed-escape.json",
            r#"{"format": "\u+074rimasel-overrides", "version": 1, "entries": []}"#,
        ),
        (
            "leading-zero.json",
            r#"{"format": "trimasel-overrides", "version": 01, "entries": []}"#,
        ),
        (
            "double-bom.json",
            "\u{feff}\u{feff}{\"format\":\"trimasel-overrides\",\"version\":1,\"entries\":[]}",
        ),
        ("bom-garbage.json", "\u{feff}not json"),
        ("garbage.json", "not json"),
        (
            "other.json",
            r#"{"format": "something-else", "version": 1, "entries": []}"#,
        ),
        (
            "future.json",
            r#"{"format": "trimasel-overrides", "version": 99, "entries": []}"#,
        ),
        (
            "entry.json",
            r#"{"format": "trimasel-overrides", "version": 1, "entries": [{"token": "a"}]}"#,
        ),
        (
            "duplicate-entries.json",
            r#"{"format":"trimasel-overrides","version":1,"entries":[{"token":"make","prefer":"english"}],"entries":[]}"#,
        ),
        (
            "duplicate-preference.json",
            r#"{"format":"trimasel-overrides","version":1,"entries":[{"token":"make","prefer":"english","pr\u0065fer":"japanese"}]}"#,
        ),
    ] {
        let path = dir.join(name);
        std::fs::write(&path, body).unwrap();
        let err = OverrideStore::open(&path).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData, "{name}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), body, "{name}");
    }
}

#[test]
fn clear_deletes_the_file() {
    let dir = fake::temp_dir("store-clear");
    let path = dir.join("overrides.json");
    let mut s = OverrideStore::open(&path).unwrap();
    s.record("discord", Language::Japanese).unwrap();
    assert!(path.exists());
    s.clear().unwrap();
    assert!(!path.exists());
    assert!(s.is_empty());
    s.clear().unwrap(); // clearing twice is fine
}

#[test]
fn saving_replaces_a_stale_temporary_file_without_changing_its_other_link() {
    let dir = fake::temp_dir("store-fresh-temp");
    let path = dir.join("overrides.json");
    let tmp = dir.join("overrides.json.tmp");
    let previous = dir.join("previous.json");
    let mut store = OverrideStore::open(&path).unwrap();
    store.record("kana", Language::English).unwrap();
    std::fs::copy(&path, &previous).unwrap();
    std::fs::hard_link(&previous, &tmp).unwrap();
    let before = std::fs::read(&previous).unwrap();

    store.record("sora", Language::Japanese).unwrap();

    assert!(std::fs::read(&previous).unwrap() == before);
    assert!(!tmp.exists());
    let reopened = OverrideStore::open(&path).unwrap();
    assert_eq!(reopened.get("kana").unwrap().prefer, Language::English);
    assert_eq!(reopened.get("sora").unwrap().prefer, Language::Japanese);
}

#[test]
fn clear_deletes_a_file_that_could_not_be_read() {
    let dir = fake::temp_dir("store-clear-damaged");
    let path = dir.join("overrides.json");
    let tmp = dir.join("overrides.json.tmp");
    std::fs::write(&path, "not json").unwrap();
    std::fs::write(&tmp, "left by an interrupted save").unwrap();
    let err = OverrideStore::open(&path).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);

    // The run goes on in memory and leaves the file as it is.
    let mut s = OverrideStore::in_memory_instead_of(&path);
    assert!(s.path().is_none());
    s.record("discord", Language::English).unwrap();
    assert_eq!(s.writes(), 0);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "not json");

    s.clear().unwrap();
    assert!(s.is_empty());
    assert!(!path.exists());
    assert!(!tmp.exists());
    s.clear().unwrap(); // clearing twice is fine

    // Later choices of this run stay in memory, as before clearing.
    s.record("discord", Language::English).unwrap();
    assert_eq!(s.writes(), 0);
    assert!(!path.exists());
    // The next start finds no file, so it opens an empty store.
    assert!(OverrideStore::open(&path).unwrap().is_empty());
}

#[test]
fn clear_reports_a_blocked_temporary_path_after_removing_history() {
    let dir = fake::temp_dir("store-clear-tmp-refused");
    let path = dir.join("overrides.json");
    let tmp = dir.join("overrides.json.tmp");
    let mut store = OverrideStore::open(&path).unwrap();
    store.record("example", Language::English).unwrap();
    std::fs::create_dir(&tmp).unwrap();

    assert!(store.clear().is_err());
    assert!(store.is_empty());
    assert!(!path.exists());
    assert!(tmp.is_dir());
}

#[test]
fn clear_reports_an_unread_file_it_cannot_delete() {
    // A folder in the file's place can be neither read nor deleted as a
    // file.
    let dir = fake::temp_dir("store-clear-refused");
    let path = dir.join("overrides.json");
    let tmp = dir.join("overrides.json.tmp");
    std::fs::write(&tmp, "left by an interrupted save").unwrap();
    std::fs::create_dir(&path).unwrap();
    assert!(OverrideStore::open(&path).is_err());

    let mut s = OverrideStore::in_memory_instead_of(&path);
    s.record("discord", Language::English).unwrap();
    assert!(s.clear().is_err());
    assert!(
        s.is_empty(),
        "the choices in memory are deleted all the same"
    );
    assert!(path.is_dir());
    assert!(!tmp.exists());
}
