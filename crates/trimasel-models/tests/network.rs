//! Real download of the pinned Zenz model through WinHTTP (Windows only).
//!
//! Never runs by default. It downloads 73.9 MB from Hugging Face, so it
//! needs both `--ignored` and `TRIMASEL_TEST_ALLOW_NETWORK=1`:
//!
//! ```bat
//! set TRIMASEL_TEST_ALLOW_NETWORK=1
//! cargo test -p trimasel-models --test network -- --ignored --nocapture
//! ```
#![cfg(windows)]

use std::ops::ControlFlow;
use std::path::PathBuf;

use trimasel_models::{ModelState, ModelStore, ZENZ_V3_2_SMALL};
use trimasel_platform::windows::WinHttpDownloader;

#[test]
#[ignore = "downloads 73.9 MB; run with --ignored and TRIMASEL_TEST_ALLOW_NETWORK=1"]
fn pinned_zenz_model_downloads_and_verifies() {
    if std::env::var("TRIMASEL_TEST_ALLOW_NETWORK").as_deref() != Ok("1") {
        eprintln!("SKIPPED: TRIMASEL_TEST_ALLOW_NETWORK is not 1");
        return;
    }
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA"))
        .join("trimasel-test")
        .join("models-download");
    let _ = std::fs::remove_dir_all(&dir);
    let store = ModelStore::new(&dir);
    let consent = store.consent_request(&ZENZ_V3_2_SMALL).accept();
    let mut last_percent = 0;
    let model = store
        .download(consent, &WinHttpDownloader::new(), &mut |p| {
            let percent = p.received * 100 / p.total;
            if percent >= last_percent + 10 {
                last_percent = percent;
                eprintln!("{percent}%");
            }
            ControlFlow::Continue(())
        })
        .expect("download and verification");
    assert_eq!(
        store.check(&ZENZ_V3_2_SMALL).unwrap(),
        ModelState::Ready(model)
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
