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
fn damaged_files_are_reported_and_left_alone() {
    let dir = fake::temp_dir("store-damaged");
    for (name, body) in [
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
