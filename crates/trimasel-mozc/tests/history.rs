//! Check ranking through the same conversion interface used by the keyboard.
#![cfg(windows)]

mod common;

use trimasel_conversion::{ConversionEngine, EngineAction, EngineFlavor, HistoryMode, Key};
use trimasel_mozc::WindowsMozcBackend;

fn start_and_check_profile(engine: &mut WindowsMozcBackend, profile: &common::TestProfile) {
    engine.start().unwrap();
    // Check the live endpoint before training or clearing this disposable profile.
    profile
        .check_session(engine.server_pid().unwrap(), engine.endpoint().unwrap())
        .unwrap();
}

// Capture the order before committing. When observing only, preview the
// second entry and cancel it without confirming the choice.
fn top_five(engine: &mut WindowsMozcBackend, commit: Option<&str>) -> Vec<String> {
    let session = engine.create_session().unwrap();
    for c in "kisha".chars() {
        let state = engine.send_key(session, c.into()).unwrap();
        assert!(state.consumed && state.committed.is_none());
    }
    let initial = engine.send_action(session, EngineAction::Convert).unwrap();
    assert!(initial.committed.is_none());
    let opened = engine.send_key(session, Key::Space.into()).unwrap();
    assert!(opened.consumed && opened.committed.is_none());
    let page = opened.candidates.expect("kisha candidate list");
    let words: Vec<_> = page
        .candidates
        .iter()
        .take(5)
        .map(|c| c.text.clone())
        .collect();
    assert_eq!(words.len(), 5);
    assert_eq!(initial.preedit.text(), words[0]);
    if let Some(word) = commit {
        let choice = page.candidates.iter().find(|c| c.text == word).unwrap();
        let result = engine.commit_candidate(session, choice.id).unwrap();
        assert_eq!(result.committed.as_deref(), Some(word));
        assert!(result.is_idle());
    } else {
        let preview = engine
            .send_action(
                session,
                EngineAction::HighlightCandidate(page.candidates[1].id),
            )
            .unwrap();
        assert!(preview.committed.is_none());
        assert_eq!(preview.preedit.text(), words[1]);
        let result = engine.revert(session).unwrap();
        assert!(result.committed.is_none() && result.is_idle());
    }
    engine.delete_session(session).unwrap();
    words
}

#[test]
#[ignore = "requires both Windows conversion bundles"]
fn upstream_and_mozkey_order_after_restart_and_history_clear() {
    let _guard = common::serial();
    for (flavor, dir) in [
        (EngineFlavor::Mozkey, common::mozkey_bundle()),
        (EngineFlavor::UpstreamMozc, common::upstream_bundle()),
    ] {
        let profile = common::TestProfile::new("history");
        let mut config = common::config_without_model(flavor, dir, &profile);
        config.zenz.enabled = false;
        config.zenz.history = HistoryMode::Learn;
        let mut engine = WindowsMozcBackend::windows(config);
        start_and_check_profile(&mut engine, &profile);

        let fresh = top_five(&mut engine, None);
        let choice = &fresh[1];
        assert_ne!(choice, &fresh[0]);
        let after_cancel = top_five(&mut engine, Some(choice));
        assert_eq!(
            after_cancel, fresh,
            "{flavor:?}: preview trained the ranking"
        );
        let learned = top_five(&mut engine, None);
        assert_eq!(&learned[0], choice, "{flavor:?}: committed choice");
        eprintln!("{flavor:?} fresh={fresh:?} learned={learned:?}");
        engine.stop();

        start_and_check_profile(&mut engine, &profile);
        let restarted = top_five(&mut engine, None);
        assert_eq!(restarted, learned, "{flavor:?}: restart after commit");
        engine.clear_user_history().unwrap();
        let cleared = top_five(&mut engine, None);
        assert_eq!(cleared, fresh, "{flavor:?}: clear");
        engine.stop();

        start_and_check_profile(&mut engine, &profile);
        let reopened = top_five(&mut engine, None);
        assert_eq!(reopened, fresh, "{flavor:?}: restart after clear");
        eprintln!("{flavor:?} restarted={restarted:?} cleared={cleared:?} reopened={reopened:?}");
        engine.stop();
    }
}
