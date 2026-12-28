//! Real download of the pinned Zenz model through WinHTTP (Windows only).
//!
//! Never runs by default. It downloads 73.9 MB from Hugging Face, so it
//! needs both `--ignored` and `TRIMASEL_TEST_ALLOW_NETWORK=1`:
//!
//! ```bat
//! set TRIMASEL_TEST_ALLOW_NETWORK=1
//! cargo test -p trimasel-models --test network -- --ignored --nocapture
//! ```

use std::path::PathBuf;

struct DownloadDir(PathBuf);

impl DownloadDir {
    fn create(path: PathBuf) -> std::io::Result<Self> {
        std::fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for DownloadDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn scratch(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("zenz-{name}-{}", std::process::id()))
}

#[test]
fn a_download_cannot_replace_an_existing_test_folder() {
    let path = scratch("collision");
    let dir = DownloadDir::create(path.clone()).unwrap();
    let marker = path.join("existing");
    std::fs::write(&marker, b"keep").unwrap();
    assert!(matches!(
        DownloadDir::create(path.clone()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists
    ));
    assert_eq!(std::fs::read(marker).unwrap(), b"keep");
    drop(dir);
    assert!(!path.exists());
}

#[cfg(windows)]
#[test]
#[ignore = "downloads 73.9 MB; run with --ignored and TRIMASEL_TEST_ALLOW_NETWORK=1"]
fn pinned_zenz_model_downloads_and_verifies() {
    use std::ops::ControlFlow;
    use trimasel_models::{ModelState, ModelStore, ZENZ_V3_2_SMALL};
    use trimasel_platform::windows::WinHttpDownloader;

    assert!(
        std::env::var("TRIMASEL_TEST_ALLOW_NETWORK").as_deref() == Ok("1"),
        "real model download requires TRIMASEL_TEST_ALLOW_NETWORK=1"
    );
    let dir = DownloadDir::create(scratch("download")).expect("create fresh download folder");
    let store = ModelStore::new(&dir.0);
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
}
