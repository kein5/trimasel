//! Model folder: consent-gated download, verification, manual placement,
//! and removal, with a fake downloader (no network).

use std::cell::RefCell;
use std::fs;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use trimasel_models::{
    InstallError, Mismatch, ModelSpec, ModelState, ModelStore, Progress, ZENZ_V3_2_SMALL,
};
use trimasel_platform::{DownloadError, DownloadRequest, DownloadSink, Downloader};

const CONTENT: &[u8] = b"TRIMASEL test model bytes, not a real GGUF file.\n";

/// A small stand-in for the pinned model (size and SHA-256 of `CONTENT`).
const TEST_SPEC: ModelSpec = ModelSpec {
    id: "test-model",
    name_en: "Test model",
    name_ja: "試験用モデル",
    author: "TRIMASEL tests",
    page_url: "https://example.invalid/test-model",
    revision: "0000000",
    download_url: "https://example.invalid/test-model/resolve/0000000/model.gguf",
    upstream_file_name: "model.gguf",
    local_file_name: "test-model.gguf",
    attribution_file_name: "test-model.ATTRIBUTION.txt",
    size: 49,
    sha256: "f2e06d864e84963bd4ea01bc2baad379916d00ef58c5ee360c52496a5df31db5",
    license_en: "Test license",
    license_ja: "試験用ライセンス",
    license_url_en: "https://example.invalid/license",
    license_url_ja: "https://example.invalid/license.ja",
    attribution_en: "Test model attribution",
    attribution_ja: "試験用モデルの帰属表示",
};

/// Fresh folder under Cargo's per-target temporary directory.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("trimasel-models")
        .join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn files_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .map(|rd| {
            rd.map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// Serves a fixed body in small chunks and records what was asked.
struct FakeServer {
    body: Vec<u8>,
    content_length: Option<u64>,
    fail_after: Option<(usize, DownloadError)>,
    chunk: usize,
    urls: RefCell<Vec<String>>,
    stopped: RefCell<bool>,
}

impl FakeServer {
    fn serving(body: &[u8]) -> Self {
        Self {
            body: body.to_vec(),
            content_length: Some(body.len() as u64),
            fail_after: None,
            chunk: 7,
            urls: RefCell::new(Vec::new()),
            stopped: RefCell::new(false),
        }
    }
}

impl Downloader for FakeServer {
    fn download(
        &self,
        request: &DownloadRequest<'_>,
        sink: &mut dyn DownloadSink,
    ) -> Result<(), DownloadError> {
        self.urls.borrow_mut().push(request.url.to_owned());
        if sink.on_response(self.content_length).is_break() {
            *self.stopped.borrow_mut() = true;
            return Err(DownloadError::Stopped);
        }
        for (i, chunk) in self.body.chunks(self.chunk).enumerate() {
            if let Some((at, e)) = &self.fail_after
                && i == *at
            {
                return Err(e.clone());
            }
            if sink.on_data(chunk).is_break() {
                *self.stopped.borrow_mut() = true;
                return Err(DownloadError::Stopped);
            }
        }
        Ok(())
    }
}

fn no_cancel() -> impl FnMut(Progress) -> ControlFlow<()> {
    |_| ControlFlow::Continue(())
}

#[test]
fn first_start_without_a_model_needs_no_network_and_creates_nothing() {
    let dir = scratch("first-start").join("models");
    let store = ModelStore::new(&dir);
    // `check` takes no downloader at all: it cannot reach the network.
    assert_eq!(store.check(&TEST_SPEC).unwrap(), ModelState::Missing);
    assert_eq!(store.check(&ZENZ_V3_2_SMALL).unwrap(), ModelState::Missing);
    assert!(!dir.exists());
}

#[test]
fn consent_for_another_folder_is_rejected_before_download() {
    let root = scratch("consent-folder");
    let shown = ModelStore::new(root.join("shown"));
    let other = ModelStore::new(root.join("other"));
    let server = FakeServer::serving(CONTENT);
    let consent = shown.consent_request(&TEST_SPEC).accept();

    let result = other.download(consent, &server, &mut no_cancel());

    assert!(server.urls.borrow().is_empty());
    assert!(!other.folder().exists());
    assert!(!shown.folder().exists());
    assert!(matches!(
        result,
        Err(InstallError::Io(e)) if e.kind() == std::io::ErrorKind::InvalidInput
    ));
}

#[test]
fn download_with_consent_installs_the_model_and_its_attribution() {
    let dir = scratch("download-ok");
    let store = ModelStore::new(&dir);
    let server = FakeServer::serving(CONTENT);
    let mut seen = Vec::new();
    let consent = store.consent_request(&TEST_SPEC).accept();
    let model = store
        .download(consent, &server, &mut |p| {
            seen.push(p);
            ControlFlow::Continue(())
        })
        .unwrap();

    assert_eq!(*server.urls.borrow(), vec![TEST_SPEC.download_url]);
    assert_eq!(model.path(), dir.join("test-model.gguf"));
    assert_eq!(fs::read(model.path()).unwrap(), CONTENT);
    assert_eq!(
        fs::read_to_string(model.attribution_path()).unwrap(),
        TEST_SPEC.attribution_file_text()
    );
    assert_eq!(
        files_in(&dir),
        vec!["test-model.ATTRIBUTION.txt", "test-model.gguf"]
    );
    assert_eq!(seen.last().unwrap().received, 49);
    assert!(seen.iter().all(|p| p.total == 49));
    assert!(seen.windows(2).all(|w| w[0].received < w[1].received));
    assert_eq!(store.check(&TEST_SPEC).unwrap(), ModelState::Ready(model));
}

#[test]
fn checksum_mismatch_is_rejected_and_nothing_is_left_behind() {
    let dir = scratch("download-bad-hash");
    let store = ModelStore::new(&dir);
    let mut tampered = CONTENT.to_vec();
    tampered[0] ^= 1;
    let server = FakeServer::serving(&tampered);
    let err = store
        .download(
            store.consent_request(&TEST_SPEC).accept(),
            &server,
            &mut no_cancel(),
        )
        .unwrap_err();
    assert!(
        matches!(err, InstallError::Mismatch(Mismatch::Sha256 { .. })),
        "{err}"
    );
    assert_eq!(files_in(&dir), Vec::<String>::new());
    assert_eq!(store.check(&TEST_SPEC).unwrap(), ModelState::Missing);
}

#[test]
fn a_body_longer_than_pinned_is_stopped_while_it_arrives() {
    let dir = scratch("download-too-long");
    let store = ModelStore::new(&dir);
    let mut server = FakeServer::serving(&[CONTENT, b"and more"].concat());
    server.content_length = None; // the server does not announce a length
    let err = store
        .download(
            store.consent_request(&TEST_SPEC).accept(),
            &server,
            &mut no_cancel(),
        )
        .unwrap_err();
    assert!(
        matches!(err, InstallError::Mismatch(Mismatch::Size { .. })),
        "{err}"
    );
    assert!(*server.stopped.borrow());
    assert_eq!(files_in(&dir), Vec::<String>::new());
}

#[test]
fn a_truncated_body_is_rejected() {
    let dir = scratch("download-truncated");
    let store = ModelStore::new(&dir);
    let mut server = FakeServer::serving(&CONTENT[..30]);
    server.content_length = None;
    let err = store
        .download(
            store.consent_request(&TEST_SPEC).accept(),
            &server,
            &mut no_cancel(),
        )
        .unwrap_err();
    assert!(
        matches!(
            err,
            InstallError::Mismatch(Mismatch::Size {
                expected: 49,
                actual: 30
            })
        ),
        "{err}"
    );
    assert_eq!(files_in(&dir), Vec::<String>::new());
}

#[test]
fn a_wrong_announced_length_stops_before_the_body() {
    let dir = scratch("download-wrong-length");
    let store = ModelStore::new(&dir);
    let mut server = FakeServer::serving(CONTENT);
    server.content_length = Some(1_000_000);
    let err = store
        .download(
            store.consent_request(&TEST_SPEC).accept(),
            &server,
            &mut no_cancel(),
        )
        .unwrap_err();
    assert!(
        matches!(
            err,
            InstallError::UnexpectedLength {
                expected: 49,
                announced: 1_000_000
            }
        ),
        "{err}"
    );
    assert!(*server.stopped.borrow());
    assert_eq!(files_in(&dir), Vec::<String>::new());
}

#[test]
fn overlapping_download_cannot_take_over_the_partial_file() {
    let store = ModelStore::new(scratch("overlapping"));
    let second = FakeServer::serving(CONTENT);
    let mut attempted = false;
    let mut progress = |_: Progress| {
        if !attempted {
            attempted = true;
            let result = store.download(
                store.consent_request(&TEST_SPEC).accept(),
                &second,
                &mut no_cancel(),
            );
            assert!(
                matches!(result, Err(InstallError::Io(e)) if e.kind() == std::io::ErrorKind::AlreadyExists)
            );
        }
        ControlFlow::Continue(())
    };
    let model = store
        .download(
            store.consent_request(&TEST_SPEC).accept(),
            &FakeServer::serving(CONTENT),
            &mut progress,
        )
        .unwrap();
    assert!(attempted);
    assert!(second.urls.borrow().is_empty());
    assert_eq!(fs::read(model.path()).unwrap(), CONTENT);
}

#[test]
fn manual_copy_preserves_an_existing_partial_until_check() {
    let base = scratch("manual-partial");
    let source = base.join("source.gguf");
    fs::write(&source, CONTENT).unwrap();
    let store = ModelStore::new(base.join("models"));
    fs::create_dir_all(store.folder()).unwrap();
    let part = store.folder().join("test-model.gguf.part");
    fs::write(&part, b"unfinished").unwrap();
    let result = store.install_from_file(&TEST_SPEC, &source);
    assert!(
        matches!(result, Err(InstallError::Io(e)) if e.kind() == std::io::ErrorKind::AlreadyExists)
    );
    assert_eq!(fs::read(&part).unwrap(), b"unfinished");
    assert_eq!(store.check(&TEST_SPEC).unwrap(), ModelState::Missing);
    assert!(!part.exists());
    store.install_from_file(&TEST_SPEC, &source).unwrap();
}

#[test]
fn cancel_deletes_the_partial_file() {
    let dir = scratch("download-cancel");
    let store = ModelStore::new(&dir);
    let server = FakeServer::serving(CONTENT);
    let err = store
        .download(
            store.consent_request(&TEST_SPEC).accept(),
            &server,
            &mut |p| {
                if p.received >= 14 {
                    ControlFlow::Break(())
                } else {
                    ControlFlow::Continue(())
                }
            },
        )
        .unwrap_err();
    assert!(matches!(err, InstallError::Cancelled), "{err}");
    assert_eq!(files_in(&dir), Vec::<String>::new());
}

#[test]
fn corrupt_replacements_leave_the_verified_model_ready_offline() {
    let dir = scratch("corrupt-replacement");
    let store = ModelStore::new(&dir);
    let download = |server: &FakeServer| {
        store.download(
            store.consent_request(&TEST_SPEC).accept(),
            server,
            &mut no_cancel(),
        )
    };
    let installed = download(&FakeServer::serving(CONTENT)).unwrap();
    let mut damaged = CONTENT.to_vec();
    damaged[0] ^= 1;
    for body in [damaged.as_slice(), &CONTENT[..30]] {
        let mut server = FakeServer::serving(body);
        server.content_length = None;
        let error = download(&server).unwrap_err();
        if body.len() == CONTENT.len() {
            assert!(matches!(
                error,
                InstallError::Mismatch(Mismatch::Sha256 { .. })
            ));
        } else {
            assert!(matches!(
                error,
                InstallError::Mismatch(Mismatch::Size { .. })
            ));
        }

        // Inspect before check() can remove partials or repair attribution.
        assert_eq!(
            files_in(&dir),
            vec!["test-model.ATTRIBUTION.txt", "test-model.gguf"]
        );
        assert_eq!(fs::read(installed.path()).unwrap(), CONTENT);
        assert_eq!(
            fs::read_to_string(installed.attribution_path()).unwrap(),
            TEST_SPEC.attribution_file_text()
        );
        let reopened = ModelStore::new(&dir);
        assert_eq!(
            reopened.check(&TEST_SPEC).unwrap(),
            ModelState::Ready(installed.clone())
        );
    }
}

#[test]
fn a_network_failure_keeps_the_previous_model() {
    let dir = scratch("download-network-failure");
    let store = ModelStore::new(&dir);
    store
        .download(
            store.consent_request(&TEST_SPEC).accept(),
            &FakeServer::serving(CONTENT),
            &mut no_cancel(),
        )
        .unwrap();

    let mut server = FakeServer::serving(CONTENT);
    server.fail_after = Some((
        3,
        DownloadError::Io {
            code: 12029,
            context: "test",
        },
    ));
    let err = store
        .download(
            store.consent_request(&TEST_SPEC).accept(),
            &server,
            &mut no_cancel(),
        )
        .unwrap_err();
    assert!(
        matches!(err, InstallError::Download(DownloadError::Io { .. })),
        "{err}"
    );
    assert!(matches!(
        store.check(&TEST_SPEC).unwrap(),
        ModelState::Ready(_)
    ));
    assert_eq!(
        files_in(&dir),
        vec!["test-model.ATTRIBUTION.txt", "test-model.gguf"]
    );
}

#[test]
fn the_pinned_model_is_requested_only_from_its_pinned_https_url() {
    let dir = scratch("download-pinned-url");
    let store = ModelStore::new(&dir);
    // The fake body does not match the real model, so the install fails
    // after the request; only the requested URL matters here.
    let server = FakeServer::serving(CONTENT);
    let consent = store.consent_request(&ZENZ_V3_2_SMALL).accept();
    let _ = store.download(consent, &server, &mut no_cancel());
    assert_eq!(
        *server.urls.borrow(),
        vec![
            "https://huggingface.co/Miwa-Keita/zenz-v3.2-small-gguf/resolve/ef3e66e3665fe6a19598e6578e9b88a994b647fd/ggml-model-Q5_K_M.gguf"
        ]
    );
    assert_eq!(files_in(&dir), Vec::<String>::new());
}

#[test]
fn a_directory_at_the_model_path_blocks_download_before_network_use() {
    let dir = scratch("blocked-destination");
    let store = ModelStore::new(&dir);
    let path = store.model_path(&TEST_SPEC);
    fs::create_dir(&path).unwrap();
    let server = FakeServer::serving(CONTENT);

    let result = store.download(
        store.consent_request(&TEST_SPEC).accept(),
        &server,
        &mut no_cancel(),
    );

    assert!(matches!(
        result,
        Err(InstallError::Io(e)) if e.kind() == std::io::ErrorKind::InvalidInput
    ));
    assert!(server.urls.borrow().is_empty());
    assert_eq!(
        store.check(&TEST_SPEC).unwrap_err().kind(),
        std::io::ErrorKind::InvalidInput
    );
    assert!(path.is_dir());
    assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
}

#[test]
fn a_blocked_model_destination_is_reported_before_checking_manual_sources() {
    let base = scratch("blocked-manual-destination");
    let store = ModelStore::new(base.join("models"));
    let dest = store.model_path(&TEST_SPEC);
    fs::create_dir_all(&dest).unwrap();

    for source in [
        base.join("external.gguf"),
        store.folder().join("local.gguf"),
    ] {
        for bytes in [CONTENT, b"short"] {
            fs::write(&source, bytes).unwrap();
            let err = store.install_from_file(&TEST_SPEC, &source).unwrap_err();
            assert!(
                matches!(&err, InstallError::Io(e) if e.kind() == std::io::ErrorKind::InvalidInput),
                "{err:?}"
            );
            assert_eq!(fs::read(&source).unwrap(), bytes);
        }
    }
    assert!(dest.is_dir());
    assert!(!store.folder().join("test-model.gguf.part").exists());
}

#[test]
fn a_blocked_attribution_path_prevents_download_and_manual_replacement() {
    assert_blocked_attribution("blocked-attribution", "test-model.ATTRIBUTION.txt");
    assert_blocked_attribution("blocked-attribution-temp", "test-model.ATTRIBUTION.txt.tmp");
}

fn assert_blocked_attribution(case: &str, blocked: &str) {
    let dir = scratch(case);
    let store = ModelStore::new(&dir);
    let attribution = dir.join(blocked);
    fs::create_dir(&attribution).unwrap();
    let server = FakeServer::serving(CONTENT);
    let dest = store.model_path(&TEST_SPEC);
    fs::write(&dest, b"previous").unwrap();

    let result = store.download(
        store.consent_request(&TEST_SPEC).accept(),
        &server,
        &mut no_cancel(),
    );
    assert_eq!(fs::read(&dest).unwrap(), b"previous");
    assert!(server.urls.borrow().is_empty());
    assert!(matches!(result, Err(InstallError::Io(_))));

    let source = dir.join(TEST_SPEC.upstream_file_name);
    fs::write(&source, CONTENT).unwrap();
    assert!(matches!(
        store.install_from_file(&TEST_SPEC, &source),
        Err(InstallError::Io(_))
    ));
    assert_eq!(fs::read(&dest).unwrap(), b"previous");
    fs::remove_file(&dest).unwrap();
    assert!(store.check(&TEST_SPEC).is_err());
    assert_eq!(fs::read(source).unwrap(), CONTENT);
    assert!(!dest.exists());
    assert!(attribution.is_dir());
}

#[test]
fn blocked_temp_only_matters_when_attribution_needs_updating() {
    let dir = scratch("attribution-up-to-date");
    let store = ModelStore::new(&dir);
    let source = dir.join(TEST_SPEC.upstream_file_name);
    let attribution = store.attribution_path(&TEST_SPEC);
    fs::create_dir(dir.join("test-model.ATTRIBUTION.txt.tmp")).unwrap();
    fs::write(&source, CONTENT).unwrap();
    fs::write(&attribution, "outdated").unwrap();
    assert!(store.check(&TEST_SPEC).is_err());
    assert!(source.exists());

    fs::write(&attribution, TEST_SPEC.attribution_file_text()).unwrap();
    assert!(matches!(
        store.check(&TEST_SPEC).unwrap(),
        ModelState::Ready(_)
    ));
    assert_eq!(fs::read(store.model_path(&TEST_SPEC)).unwrap(), CONTENT);
}

#[test]
fn check_reports_a_damaged_model_and_leaves_it_in_place() {
    let dir = scratch("check-damaged");
    let store = ModelStore::new(&dir);
    let path = dir.join("test-model.gguf");
    fs::write(&path, b"short").unwrap();
    assert_eq!(
        store.check(&TEST_SPEC).unwrap(),
        ModelState::Invalid {
            path: path.clone(),
            mismatch: Mismatch::Size {
                expected: 49,
                actual: 5
            }
        }
    );
    let mut same_size = CONTENT.to_vec();
    same_size[48] = b'!';
    fs::write(&path, &same_size).unwrap();
    assert!(matches!(
        store.check(&TEST_SPEC).unwrap(),
        ModelState::Invalid {
            mismatch: Mismatch::Sha256 { .. },
            ..
        }
    ));
    assert!(path.is_file());
    assert!(!store.attribution_path(&TEST_SPEC).exists());
}

#[test]
fn check_distinguishes_a_blocked_source_path_from_a_missing_model() {
    let dir = scratch("blocked-source-name");
    let store = ModelStore::new(&dir);
    let source = dir.join(TEST_SPEC.upstream_file_name);
    fs::create_dir(&source).unwrap();

    assert_eq!(
        store.check(&TEST_SPEC).unwrap_err().kind(),
        std::io::ErrorKind::InvalidInput
    );
    assert!(source.is_dir());
    assert!(!store.model_path(&TEST_SPEC).exists());
    assert!(!store.attribution_path(&TEST_SPEC).exists());

    fs::write(store.model_path(&TEST_SPEC), CONTENT).unwrap();
    assert!(matches!(
        store.check(&TEST_SPEC).unwrap(),
        ModelState::Ready(_)
    ));
    assert!(source.is_dir());
}

#[test]
fn check_adopts_a_file_placed_under_its_source_name() {
    let dir = scratch("check-adopt");
    let store = ModelStore::new(&dir);
    fs::write(dir.join("model.gguf"), CONTENT).unwrap();
    let ModelState::Ready(model) = store.check(&TEST_SPEC).unwrap() else {
        panic!("expected the placed file to be adopted");
    };
    assert_eq!(model.path(), dir.join("test-model.gguf"));
    assert_eq!(
        files_in(&dir),
        vec!["test-model.ATTRIBUTION.txt", "test-model.gguf"]
    );
}

#[test]
fn check_restores_a_missing_attribution_file_and_removes_stale_partials() {
    let dir = scratch("check-restore");
    let store = ModelStore::new(&dir);
    fs::write(dir.join("test-model.gguf"), CONTENT).unwrap();
    fs::write(dir.join("test-model.gguf.part"), b"interrupted").unwrap();
    assert!(matches!(
        store.check(&TEST_SPEC).unwrap(),
        ModelState::Ready(_)
    ));
    assert_eq!(
        fs::read_to_string(store.attribution_path(&TEST_SPEC)).unwrap(),
        TEST_SPEC.attribution_file_text()
    );
    assert_eq!(
        files_in(&dir),
        vec!["test-model.ATTRIBUTION.txt", "test-model.gguf"]
    );
}

#[test]
fn restoring_attribution_does_not_overwrite_a_linked_model() {
    let dir = scratch("linked-attribution-temp");
    let store = ModelStore::new(&dir);
    let model = store.model_path(&TEST_SPEC);
    let temp = dir.join("test-model.ATTRIBUTION.txt.tmp");
    fs::write(&model, CONTENT).unwrap();
    fs::hard_link(&model, &temp).unwrap();

    assert!(matches!(
        store.check(&TEST_SPEC).unwrap(),
        ModelState::Ready(_)
    ));
    assert_eq!(fs::read(&model).unwrap(), CONTENT);
    assert_eq!(
        fs::read_to_string(store.attribution_path(&TEST_SPEC)).unwrap(),
        TEST_SPEC.attribution_file_text()
    );
    assert!(!temp.exists());
}

#[test]
fn install_from_a_file_elsewhere_copies_it() {
    let base = scratch("manual-copy");
    let source = base.join("Downloads").join("ggml-model-Q5_K_M.gguf");
    fs::create_dir_all(source.parent().unwrap()).unwrap();
    fs::write(&source, CONTENT).unwrap();
    let store = ModelStore::new(base.join("models"));
    let model = store.install_from_file(&TEST_SPEC, &source).unwrap();
    assert_eq!(fs::read(model.path()).unwrap(), CONTENT);
    assert!(source.is_file(), "your copy stays where it was");
    assert!(model.attribution_path().is_file());
    assert_eq!(
        files_in(store.folder()),
        vec!["test-model.ATTRIBUTION.txt", "test-model.gguf"]
    );
}

#[test]
fn install_from_a_file_in_the_model_folder_renames_it() {
    let dir = scratch("manual-rename");
    let store = ModelStore::new(&dir);
    fs::write(dir.join("my copy.gguf"), CONTENT).unwrap();
    store
        .install_from_file(&TEST_SPEC, &dir.join("my copy.gguf"))
        .unwrap();
    assert_eq!(
        files_in(&dir),
        vec!["test-model.ATTRIBUTION.txt", "test-model.gguf"]
    );
    // Installing the active file again only re-verifies it.
    store
        .install_from_file(&TEST_SPEC, &dir.join("test-model.gguf"))
        .unwrap();
    assert_eq!(fs::read(dir.join("test-model.gguf")).unwrap(), CONTENT);
}

#[test]
fn bare_filename_in_the_model_folder_is_renamed() {
    const CHILD: &str = "TRIMASEL_TEST_BARE_FILENAME";
    if std::env::var_os(CHILD).is_some() {
        ModelStore::new(".")
            .install_from_file(&TEST_SPEC, Path::new("local.gguf"))
            .unwrap();
        return;
    }

    let dir = scratch("bare-filename");
    fs::write(dir.join("local.gguf"), CONTENT).unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .current_dir(&dir)
        .env(CHILD, "1")
        .args(["--exact", "bare_filename_in_the_model_folder_is_renamed"])
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(
        fs::read(dir.join(TEST_SPEC.local_file_name)).unwrap(),
        CONTENT
    );
    assert!(!dir.join("local.gguf").exists());
}

#[test]
fn install_from_a_wrong_file_installs_nothing() {
    let base = scratch("manual-wrong");
    let source = base.join("other.gguf");
    fs::write(&source, b"not the model").unwrap();
    let store = ModelStore::new(base.join("models"));
    let err = store.install_from_file(&TEST_SPEC, &source).unwrap_err();
    assert!(
        matches!(err, InstallError::Mismatch(Mismatch::Size { .. })),
        "{err}"
    );
    assert_eq!(files_in(store.folder()), Vec::<String>::new());
}

#[test]
fn a_bad_manual_replacement_keeps_the_verified_model() {
    let base = scratch("manual-bad-replacement");
    let source = base.join("replacement.gguf");
    let store = ModelStore::new(base.join("models"));
    fs::write(&source, CONTENT).unwrap();
    let model = store.install_from_file(&TEST_SPEC, &source).unwrap();
    let attribution = fs::read(model.attribution_path()).unwrap();

    let mut tampered = CONTENT.to_vec();
    tampered[0] ^= 1;
    fs::write(&source, &tampered).unwrap();
    let err = store.install_from_file(&TEST_SPEC, &source).unwrap_err();
    assert!(
        matches!(err, InstallError::Mismatch(Mismatch::Sha256 { .. })),
        "{err}"
    );
    assert_eq!(fs::read(model.path()).unwrap(), CONTENT);
    assert_eq!(fs::read(model.attribution_path()).unwrap(), attribution);
    assert_eq!(fs::read(&source).unwrap(), tampered);
    assert_eq!(
        files_in(store.folder()),
        vec!["test-model.ATTRIBUTION.txt", "test-model.gguf"]
    );
}

#[test]
fn remove_deletes_model_attribution_and_partials() {
    let dir = scratch("remove");
    let store = ModelStore::new(&dir);
    store
        .download(
            store.consent_request(&TEST_SPEC).accept(),
            &FakeServer::serving(CONTENT),
            &mut no_cancel(),
        )
        .unwrap();
    fs::write(dir.join("test-model.gguf.part"), b"x").unwrap();
    fs::write(dir.join("test-model.ATTRIBUTION.txt.tmp"), b"partial").unwrap();
    fs::write(dir.join("unrelated.txt"), b"x").unwrap();
    store.remove(&TEST_SPEC).unwrap();
    assert_eq!(files_in(&dir), vec!["unrelated.txt"]);
    assert_eq!(store.check(&TEST_SPEC).unwrap(), ModelState::Missing);
    // Removing twice is fine.
    store.remove(&TEST_SPEC).unwrap();
}

#[test]
fn remove_cleans_partials_even_when_attribution_removal_fails() {
    let dir = scratch("remove-blocked");
    let store = ModelStore::new(&dir);
    let attribution = dir.join("test-model.ATTRIBUTION.txt");
    fs::create_dir(&attribution).unwrap();
    fs::write(dir.join("test-model.gguf"), CONTENT).unwrap();
    fs::write(dir.join("test-model.gguf.part"), b"x").unwrap();
    fs::write(dir.join("test-model.ATTRIBUTION.txt.tmp"), b"partial").unwrap();

    store.remove(&TEST_SPEC).unwrap_err();
    assert!(attribution.is_dir());
    fs::remove_dir(attribution).unwrap();
    assert!(files_in(&dir).is_empty());
    store.remove(&TEST_SPEC).unwrap();
}

#[test]
fn remove_keeps_attribution_when_model_removal_fails() {
    let dir = scratch("remove-blocked-model");
    let store = ModelStore::new(&dir);
    fs::create_dir(dir.join("test-model.gguf")).unwrap();
    let attribution = dir.join("test-model.ATTRIBUTION.txt");
    fs::write(&attribution, b"credit").unwrap();

    store.remove(&TEST_SPEC).unwrap_err();
    assert_eq!(fs::read(attribution).unwrap(), b"credit");
}
