//! What the keyboard's menu needs from the application: the optional Zenz
//! model (its state, the download consent text, the download itself), the
//! license texts, and erasing saved data before an uninstall.
//!
//! Nothing here uses the network except [`ModelStore::download`], and that
//! call is reached only from the accept button of the consent screen
//! (design Section 5.3, D2).

use std::ops::ControlFlow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use trimasel_models::{
    Consent, InstallError, Lang, ModelSpec, ModelState, ModelStore, Progress, VerifiedModel,
    license_screen,
};
use trimasel_overlay::{ConsentText, LicenseText, MenuServices, ModelStatus, UiLanguage};
use trimasel_platform::{Downloader, StoragePaths};

/// How long "erase saved data" waits for a running download to stop.
const WORKER_STOP_WAIT: Duration = Duration::from_secs(3);
/// Attempts to delete the data folders. Windows releases the files of the
/// stopped conversion server a moment after its process ends.
const REMOVE_TRIES: u32 = 20;
const REMOVE_RETRY: Duration = Duration::from_millis(100);

/// Heading that starts the Japanese half of a bilingual text in this
/// repository.
const JAPANESE_HEADING: &str = "# 日本語";

/// Remove document navigation and inline markup from the notices for
/// display. Leave quoted license lines untouched.
fn display_notices(body: &str) -> String {
    let mut fenced = false;
    let mut result = String::new();
    for line in body.split_inclusive('\n') {
        if line.starts_with("```") {
            fenced = !fenced;
        } else if fenced {
            result.push_str(line);
        } else if line.trim() == "[日本語](#日本語)" {
            result.truncate(result.trim_end().len());
            result.push('\n');
        } else {
            let text = line
                .strip_prefix("### ")
                .or_else(|| line.strip_prefix("## "))
                .or_else(|| line.strip_prefix("# "))
                .unwrap_or(line);
            result.push_str(&text.replace('`', "").replace("**", ""));
        }
    }
    result
}

/// Splits a long text at its `# ` and `## ` headings, so the license screen
/// can jump from one part to the next instead of turning every page. With
/// `japanese_first`, the parts from [`JAPANESE_HEADING`] on come first.
///
/// The first part shown keeps `title`; the others are named after their
/// heading. Lines inside a fenced block are never read as headings: license
/// texts are quoted in such blocks.
fn notice_parts(title: &str, body: &str, japanese_first: bool) -> Vec<LicenseText> {
    // (heading text, start of the part, starts the Japanese half)
    let mut starts: Vec<(&str, usize, bool)> = Vec::new();
    let (mut offset, mut fenced) = (0, false);
    for line in body.split_inclusive('\n') {
        let text = line.trim_end();
        let heading = if text.starts_with("```") {
            fenced = !fenced;
            None
        } else if fenced {
            None
        } else {
            text.strip_prefix("## ").or_else(|| text.strip_prefix("# "))
        };
        match heading {
            Some(heading) => starts.push((heading, offset, text == JAPANESE_HEADING)),
            // Text before the first heading is a part of its own.
            None if offset == 0 => starts.push(("", 0, false)),
            None => {}
        }
        offset += line.len();
    }
    let notices = body == trimasel_models::NOTICE_MD;
    let japanese = starts.iter().position(|(_, _, japanese)| *japanese);
    let mut parts: Vec<LicenseText> = starts
        .iter()
        .enumerate()
        .map(|(i, (heading, start, _))| {
            let end = starts.get(i + 1).map_or(body.len(), |(_, next, _)| *next);
            LicenseText {
                title: heading.replace('`', ""),
                body: if notices {
                    display_notices(body[*start..end].trim_end())
                } else {
                    body[*start..end].trim_end().to_owned()
                },
            }
        })
        .collect();
    if let Some(japanese) = japanese
        && japanese_first
    {
        parts.rotate_left(japanese);
    }
    parts.retain(|part| !part.body.is_empty());
    if let Some(first) = parts.first_mut() {
        first.title = title.to_owned();
    }
    parts
}

/// Stops conversion for good so its files can be deleted. An error says
/// why that is not possible right now.
pub type StopConversion = Box<dyn Fn() -> Result<(), String> + Send + Sync>;

struct Inner {
    spec: &'static ModelSpec,
    store: ModelStore,
    paths: StoragePaths,
    downloader: Box<dyn Downloader + Send + Sync>,
    status: Mutex<ModelStatus>,
    /// A download or file check runs on a worker thread.
    busy: AtomicBool,
    /// Asks the running download to stop.
    cancel: AtomicBool,
    stop_conversion: StopConversion,
}

impl Inner {
    fn status(&self) -> MutexGuard<'_, ModelStatus> {
        // A panicked worker must not take the menu down with it.
        self.status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn set_status(&self, status: ModelStatus) {
        *self.status() = status;
    }

    /// Publishes the worker's final status while clearing `busy` under the
    /// status lock, so a retry started right after observing the new status
    /// never races with a stale `busy` flag.
    fn finish_worker(&self, status: ModelStatus) {
        let mut current = self.status();
        self.busy.store(false, Ordering::SeqCst);
        *current = status;
    }

    /// What is in the model folder right now, without the network. A model
    /// found here is passed to the conversion server at the next start.
    fn local_status(&self) -> ModelStatus {
        match self.store.check(self.spec) {
            Ok(ModelState::Ready(_)) => ModelStatus::Ready { active: false },
            Ok(ModelState::Missing) => ModelStatus::Missing,
            Ok(ModelState::Invalid { mismatch, .. }) => ModelStatus::Invalid(mismatch.to_string()),
            Err(e) => ModelStatus::CheckFailed(format!("file error: {e}")),
        }
    }
}

/// Clears `busy` and reports failure if a worker thread unwinds before
/// calling [`WorkerGuard::finish`].
struct WorkerGuard {
    inner: Arc<Inner>,
    finished: bool,
}

impl WorkerGuard {
    fn finish(mut self, status: ModelStatus) {
        self.finished = true;
        self.inner.finish_worker(status);
    }
}

impl Drop for WorkerGuard {
    fn drop(&mut self) {
        if !self.finished {
            self.inner.finish_worker(ModelStatus::Failed(
                "background task stopped unexpectedly".into(),
            ));
        }
    }
}

/// The application's side of the menu. A clone is another handle to the
/// same state.
#[derive(Clone)]
pub struct AppServices {
    inner: Arc<Inner>,
    engine: Option<trimasel_conversion::SharedEngine>,
}

impl std::fmt::Debug for AppServices {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppServices")
            .field("model", &*self.inner.status())
            .finish_non_exhaustive()
    }
}

fn lang(language: UiLanguage) -> Lang {
    match language {
        UiLanguage::Japanese => Lang::Ja,
        UiLanguage::English => Lang::En,
    }
}

impl AppServices {
    pub fn with_engine(mut self, engine: trimasel_conversion::SharedEngine) -> Self {
        self.engine = Some(engine);
        self
    }

    /// `zenz_capable` is `true` when the installed conversion bundle can
    /// run Zenz. Then the model is `Checking` until
    /// [`AppServices::check_at_startup`] ran; otherwise it is `Unavailable`.
    pub fn new(
        spec: &'static ModelSpec,
        paths: StoragePaths,
        downloader: Box<dyn Downloader + Send + Sync>,
        zenz_capable: bool,
        stop_conversion: StopConversion,
    ) -> Self {
        let status = if zenz_capable {
            ModelStatus::Checking
        } else {
            ModelStatus::Unavailable
        };
        Self {
            engine: None,
            inner: Arc::new(Inner {
                spec,
                store: ModelStore::new(&paths.models),
                paths,
                downloader,
                status: Mutex::new(status),
                busy: AtomicBool::new(false),
                cancel: AtomicBool::new(false),
                stop_conversion,
            }),
        }
    }

    /// Checks the model folder before the conversion server starts and
    /// returns the verified model for it. Reading the file for its SHA-256
    /// takes a moment, so call this off the UI thread. No network use.
    pub fn check_at_startup(&self) -> Option<VerifiedModel> {
        let inner = &self.inner;
        if matches!(*inner.status(), ModelStatus::Unavailable) {
            return None;
        }
        let (status, model) = match inner.store.check(inner.spec) {
            Ok(ModelState::Ready(model)) => (ModelStatus::Ready { active: true }, Some(model)),
            Ok(ModelState::Missing) => (ModelStatus::Missing, None),
            Ok(ModelState::Invalid { mismatch, .. }) => {
                (ModelStatus::Invalid(mismatch.to_string()), None)
            }
            Err(e) => {
                eprintln!("trimasel: the model folder could not be checked: {e}");
                (ModelStatus::CheckFailed(format!("file error: {e}")), None)
            }
        };
        inner.set_status(status);
        model
    }

    /// Marks a worker as running and shows `status`. Returns `false` when
    /// Zenz is unavailable or a check or download is already running.
    fn begin(&self, status: ModelStatus) -> bool {
        let inner = &self.inner;
        let mut current = inner.status();
        if matches!(
            *current,
            ModelStatus::Unavailable | ModelStatus::Checking | ModelStatus::Downloading { .. }
        ) || inner.busy.swap(true, Ordering::SeqCst)
        {
            return false;
        }
        inner.cancel.store(false, Ordering::SeqCst);
        *current = status;
        true
    }

    /// Runs `work` on a worker thread and shows the status it returns.
    /// Call [`AppServices::begin`] first.
    fn spawn(&self, name: &str, work: impl FnOnce(&Inner) -> ModelStatus + Send + 'static) {
        let inner = self.inner.clone();
        let spawned = std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                let guard = WorkerGuard {
                    inner,
                    finished: false,
                };
                let status = work(&guard.inner);
                guard.finish(status);
            });
        if let Err(e) = spawned {
            self.inner
                .finish_worker(ModelStatus::Failed(format!("no worker thread: {e}")));
        }
    }

    #[cfg(test)]
    fn wait_idle(&self) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while self.inner.busy.load(Ordering::SeqCst) {
            assert!(Instant::now() < deadline, "the worker did not finish");
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

/// The consent screen's text: everything D2 requires before a download, in
/// reading order.
fn consent_body(dialog: &trimasel_models::ConsentDialog, language: UiLanguage) -> String {
    let (separator, where_to_copy) = match language {
        UiLanguage::Japanese => ("：", "コピー先は、上の「保存先」のフォルダーです。"),
        UiLanguage::English => (
            ": ",
            "Copy it into the folder shown above under \"Saved in\".",
        ),
    };
    let mut body = String::from(match language {
        UiLanguage::Japanese => "ダウンロード後に TRIMASEL を再起動してください。\n\n",
        UiLanguage::English => "Restart TRIMASEL after the download.\n\n",
    });
    for paragraph in &dialog.paragraphs {
        body.push_str(paragraph);
        body.push_str("\n\n");
    }
    for field in &dialog.fields {
        // A value may have several lines (the license and its URL).
        let mut lines = field.value.lines();
        body.push_str(field.label);
        body.push_str(separator);
        body.push_str(lines.next().unwrap_or_default());
        body.push('\n');
        for line in lines {
            body.push_str("    ");
            body.push_str(line);
            body.push('\n');
        }
    }
    body.push('\n');
    body.push_str(dialog.attribution_heading);
    body.push('\n');
    body.push_str(dialog.attribution);
    body.push_str("\n\n");
    body.push_str(dialog.offline_hint);
    body.push('\n');
    body.push_str(where_to_copy);
    body
}

impl MenuServices for AppServices {
    fn needs_conversion_restart(&self) -> bool {
        self.engine
            .as_ref()
            .is_some_and(trimasel_conversion::ConversionEngine::needs_manual_restart)
    }

    fn restart_conversion(&self) -> bool {
        self.engine
            .as_ref()
            .is_some_and(|engine| engine.restart_if_needed())
    }

    fn apply_conversion(&self, preferences: trimasel_overlay::ConversionPreferences) -> bool {
        let verified = matches!(self.model_status(), ModelStatus::Ready { active: true });
        self.engine.as_ref().is_some_and(|shared| {
            shared.with_engine(|engine| {
                engine.zenz().is_some_and(|extension| {
                    extension
                        .apply_zenz_settings(&preferences.effective(verified))
                        .is_ok()
                })
            })
        })
    }

    fn model_status(&self) -> ModelStatus {
        self.inner.status().clone()
    }

    fn model_consent(&self, language: UiLanguage) -> ConsentText {
        let inner = &self.inner;
        let dialog = inner
            .store
            .consent_request(inner.spec)
            .dialog(lang(language));
        ConsentText {
            body: consent_body(&dialog, language),
            title: dialog.title.to_owned(),
            accept: dialog.accept_label,
            decline: dialog.decline_label.to_owned(),
            check_file: dialog.add_file_label.to_owned(),
        }
    }

    fn accept_model_download(&self) {
        let inner = &self.inner;
        // The consent token is created here and nowhere else: this method
        // is called only by the accept button of the consent screen.
        let consent: Consent<'static> = inner.store.consent_request(inner.spec).accept();
        if !self.begin(ModelStatus::Downloading {
            received: 0,
            total: inner.spec.size,
        }) {
            return;
        }
        self.spawn("trimasel-model-download", move |inner| {
            let mut on_progress = |p: Progress| {
                if inner.cancel.load(Ordering::SeqCst) {
                    return ControlFlow::Break(());
                }
                inner.set_status(ModelStatus::Downloading {
                    received: p.received,
                    total: p.total,
                });
                ControlFlow::Continue(())
            };
            match inner
                .store
                .download(consent, inner.downloader.as_ref(), &mut on_progress)
            {
                // The running conversion server started without the model.
                Ok(_) => ModelStatus::Ready { active: false },
                // Back to what the folder holds (nothing, or a file that
                // does not match).
                Err(InstallError::Cancelled) => inner.local_status(),
                Err(e) => ModelStatus::Failed(e.to_string()),
            }
        });
    }

    fn cancel_model_download(&self) {
        self.inner.cancel.store(true, Ordering::SeqCst);
    }

    fn check_model_file(&self) {
        if self.begin(ModelStatus::Checking) {
            self.spawn("trimasel-model-check", Inner::local_status);
        }
    }

    fn model_folder(&self) -> String {
        self.inner.store.folder().display().to_string()
    }

    fn licenses(&self, language: UiLanguage) -> Vec<LicenseText> {
        let inner = &self.inner;
        let installed: &[&ModelSpec] = if matches!(*inner.status(), ModelStatus::Ready { .. }) {
            &[inner.spec]
        } else {
            &[]
        };
        let japanese_first = language == UiLanguage::Japanese;
        license_screen(lang(language), installed)
            .sections
            .into_iter()
            .flat_map(|section| notice_parts(&section.title, section.body, japanese_first))
            .collect()
    }

    fn data_folder(&self) -> String {
        let paths = &self.inner.paths;
        let mut folders = paths.root.display().to_string();
        // The settings live elsewhere on systems with a separate config
        // folder.
        if let Some(config) = paths.config_file.parent()
            && !config.starts_with(&paths.root)
        {
            folders.push_str(" / ");
            folders.push_str(&config.display().to_string());
        }
        folders
    }

    fn remove_user_data(&self) -> Result<(), String> {
        let inner = &self.inner;
        // A download writes into the model folder; stop it first.
        inner.cancel.store(true, Ordering::SeqCst);
        let deadline = Instant::now() + WORKER_STOP_WAIT;
        while inner.busy.load(Ordering::SeqCst) {
            if Instant::now() >= deadline {
                return Err("the model download has not stopped yet".into());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        (inner.stop_conversion)()?;
        let mut last = String::new();
        for attempt in 0..REMOVE_TRIES {
            match inner.paths.remove_user_data() {
                Ok(_) => return Ok(()),
                // A folder that must not be deleted stays refused.
                Err(e) if e.kind() == std::io::ErrorKind::InvalidInput => {
                    return Err(e.to_string());
                }
                Err(e) => last = e.to_string(),
            }
            if attempt + 1 < REMOVE_TRIES {
                std::thread::sleep(REMOVE_RETRY);
            }
        }
        Err(last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::AtomicU32;
    use trimasel_models::sha256_hex;
    use trimasel_platform::{DownloadError, DownloadRequest, DownloadSink, UnsupportedDownloader};
    use trimasel_ui::{PanelView, Target};

    const BODY: &[u8] = b"a small stand-in for a model file";

    /// A catalog entry whose size and SHA-256 match [`BODY`].
    fn spec() -> &'static ModelSpec {
        Box::leak(Box::new(ModelSpec {
            id: "test-model",
            name_en: "Test model",
            name_ja: "試験用モデル",
            author: "nobody",
            page_url: "https://example.invalid/model",
            revision: "0",
            download_url: "https://example.invalid/model/file.gguf",
            upstream_file_name: "file.gguf",
            local_file_name: "test-model.gguf",
            attribution_file_name: "test-model.ATTRIBUTION.txt",
            size: BODY.len() as u64,
            sha256: Box::leak(sha256_hex(BODY).into_boxed_str()),
            license_en: "Test License",
            license_ja: "試験用ライセンス",
            license_url_en: "https://example.invalid/license",
            license_url_ja: "https://example.invalid/license.ja",
            attribution_en: "Test model by nobody.\nShared under the Test License.",
            attribution_ja: "nobody による試験用モデル。\n試験用ライセンスで提供されています。",
        }))
    }

    /// Serves `body` in two chunks and counts the requests.
    struct FakeDownloader {
        body: Vec<u8>,
        requests: Arc<AtomicU32>,
        /// Asks for a cancel after the first chunk.
        cancel: Option<AppServicesHandle>,
        fail: Option<DownloadError>,
    }

    type AppServicesHandle = Arc<Mutex<Option<AppServices>>>;

    impl Downloader for FakeDownloader {
        fn download(
            &self,
            request: &DownloadRequest<'_>,
            sink: &mut dyn DownloadSink,
        ) -> Result<(), DownloadError> {
            self.requests.fetch_add(1, Ordering::SeqCst);
            assert!(request.url.starts_with("https://"));
            if let Some(e) = &self.fail {
                return Err(e.clone());
            }
            if sink.on_response(Some(self.body.len() as u64)).is_break() {
                return Err(DownloadError::Stopped);
            }
            let (first, second) = self.body.split_at(self.body.len() / 2);
            for chunk in [first, second] {
                if sink.on_data(chunk).is_break() {
                    return Err(DownloadError::Stopped);
                }
                if let Some(handle) = &self.cancel
                    && let Some(services) = handle.lock().unwrap().as_ref()
                {
                    services.cancel_model_download();
                }
            }
            Ok(())
        }
    }

    struct Setup {
        services: AppServices,
        paths: StoragePaths,
        requests: Arc<AtomicU32>,
        stops: Arc<AtomicU32>,
        handle: AppServicesHandle,
    }

    impl Drop for Setup {
        fn drop(&mut self) {
            if let Some(parent) = self.paths.root.parent() {
                let _ = std::fs::remove_dir_all(parent);
            }
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let parent = std::env::temp_dir();
        // A previous run may have had the same PID. Only clean up a folder
        // this run created, never a directory left by another process.
        for serial in 0..1000 {
            let base = parent.join(format!(
                "trimasel-app-test-{}-{serial}-{name}",
                std::process::id()
            ));
            match std::fs::create_dir(&base) {
                Ok(()) => return base.join("trimasel"),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("cannot reserve {}: {e}", base.display()),
            }
        }
        panic!("no free test folder for {name}");
    }

    #[test]
    fn cleaning_up_a_second_run_preserves_the_first_profile() {
        let first = scratch("collision");
        let marker = first.join("settings");
        std::fs::create_dir(&first).unwrap();
        std::fs::write(&marker, "keep").unwrap();
        let second = scratch("collision");
        assert_ne!(first, second);
        std::fs::remove_dir_all(second.parent().unwrap()).unwrap();
        assert_eq!(std::fs::read_to_string(marker).unwrap(), "keep");
        std::fs::remove_dir_all(first.parent().unwrap()).unwrap();
    }

    fn setup(name: &str, body: &[u8], cancel: bool, fail: Option<DownloadError>) -> Setup {
        setup_for(spec(), name, body, cancel, fail)
    }

    fn setup_for(
        model: &'static ModelSpec,
        name: &str,
        body: &[u8],
        cancel: bool,
        fail: Option<DownloadError>,
    ) -> Setup {
        let paths = StoragePaths::under(scratch(name));
        let requests = Arc::new(AtomicU32::new(0));
        let stops = Arc::new(AtomicU32::new(0));
        let handle: AppServicesHandle = Arc::default();
        let stop_count = stops.clone();
        let services = AppServices::new(
            model,
            paths.clone(),
            Box::new(FakeDownloader {
                body: body.to_vec(),
                requests: requests.clone(),
                cancel: cancel.then(|| handle.clone()),
                fail,
            }),
            true,
            Box::new(move || {
                stop_count.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }),
        );
        *handle.lock().unwrap() = Some(services.clone());
        Setup {
            services,
            paths,
            requests,
            stops,
            handle,
        }
    }

    // Check the extracted files before supplying a model from outside the ZIP.
    fn check_package_layout(
        package: &std::path::Path,
        pending_notices: bool,
    ) -> Result<(), String> {
        let mut expected = Vec::new();
        for (dir, files, folders) in [
            (
                package.to_path_buf(),
                &[
                    "trimasel.exe",
                    "LICENSE",
                    "NOTICE.md",
                    "USER-GUIDE.md",
                    "MANIFEST.txt",
                ][..],
                &["mozc"][..],
            ),
            (
                package.join("mozc"),
                &[
                    "mozc_server.exe",
                    "mozc_zenz_scorer.exe",
                    "trimasel_mozc_launcher.exe",
                    "llama-server.exe",
                ][..],
                &[][..],
            ),
        ] {
            let mut remaining = files.len() + folders.len();
            for entry in std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))? {
                let entry = entry.map_err(|e| e.to_string())?;
                let kind = entry.file_type().map_err(|e| e.to_string())?;
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if !(kind.is_file() && files.contains(&name.as_ref())
                    || kind.is_dir() && folders.contains(&name.as_ref()))
                {
                    return Err(format!(
                        "unexpected package entry: {}",
                        entry.path().display()
                    ));
                }
                if kind.is_file() && entry.metadata().map_err(|e| e.to_string())?.len() == 0 {
                    return Err(format!("empty package file: {}", entry.path().display()));
                }
                if kind.is_file() && name != "MANIFEST.txt" {
                    let path = entry.path();
                    let bytes =
                        std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                    let hash = trimasel_models::sha256_hex(&bytes);
                    let relative = path
                        .strip_prefix(package)
                        .unwrap()
                        .to_string_lossy()
                        .replace('/', "\\");
                    expected.push(format!("{hash}  {:>10}  {relative}", bytes.len()));
                }
                remaining -= 1;
            }
            if remaining != 0 {
                return Err(format!("incomplete package: {}", dir.display()));
            }
        }
        // Compare the inventory as data. Never open paths supplied by the manifest.
        let manifest =
            std::fs::read_to_string(package.join("MANIFEST.txt")).map_err(|e| e.to_string())?;
        let mut lines: Vec<_> = manifest.lines().collect();
        let separator = lines
            .iter()
            .position(|line| line.is_empty())
            .ok_or("missing MANIFEST.txt file list")?;
        let warnings = lines[..separator]
            .iter()
            .copied()
            .filter(|line| line.trim_start().starts_with("NOT FOR RELEASE"));
        let expected_warning =
            pending_notices.then_some("NOT FOR RELEASE: NOTICE.md still lists pending items.");
        if warnings.ne(expected_warning) {
            return Err("MANIFEST.txt release warning does not match NOTICE.md".into());
        }
        let listed = &mut lines[separator + 1..];
        listed.sort_unstable();
        expected.sort_unstable();
        if listed != expected {
            return Err("extracted files do not match MANIFEST.txt".into());
        }
        Ok(())
    }

    #[test]
    fn offline_check_requires_a_complete_model_free_package() {
        let root = scratch("layout");
        std::fs::create_dir(&root).unwrap();
        std::fs::create_dir(root.join("mozc")).unwrap();
        let files = [
            "LICENSE",
            "NOTICE.md",
            "USER-GUIDE.md",
            "trimasel.exe",
            "mozc/mozc_server.exe",
            "mozc/mozc_zenz_scorer.exe",
            "mozc/trimasel_mozc_launcher.exe",
            "mozc/llama-server.exe",
        ];
        let hash = trimasel_models::sha256_hex(b"fixture");
        let mut manifest = String::from("Test package\r\n\r\n");
        for file in files {
            manifest.push_str(&format!(
                "{hash}           7  {}\r\n",
                file.replace('/', "\\")
            ));
            std::fs::write(root.join(file), b"fixture").unwrap();
        }
        let inventory = root.join("MANIFEST.txt");
        std::fs::write(&inventory, &manifest).unwrap();
        std::fs::remove_file(root.join("mozc/llama-server.exe")).unwrap();
        assert!(check_package_layout(&root, false).is_err());
        std::fs::write(root.join("mozc/llama-server.exe"), b"fixture").unwrap();
        check_package_layout(&root, false).unwrap();
        // Changing just the header leaves every entry in the inventory intact.
        let warning = "NOT FOR RELEASE: NOTICE.md still lists pending items.\r\n";
        for copies in 0..=2 {
            let header = format!("Test package\r\n{}", warning.repeat(copies));
            let changed = manifest.replacen("Test package\r\n", &header, 1);
            std::fs::write(&inventory, changed).unwrap();
            for pending in [false, true] {
                let result = check_package_layout(&root, pending);
                if copies == usize::from(pending) {
                    result.unwrap();
                } else {
                    assert!(result.unwrap_err().contains("release warning"));
                }
            }
        }
        std::fs::write(&inventory, &manifest).unwrap();

        let server = root.join("mozc/mozc_server.exe");
        std::fs::write(&server, b"Fixture").unwrap();
        assert!(check_package_layout(&root, false).is_err());
        std::fs::write(&server, b"fixture").unwrap();
        for invalid in [
            manifest.replace("7  LICENSE", "8  LICENSE"),
            manifest.replace("LICENSE", "NOTICE.md"),
            manifest
                .lines()
                .filter(|line| !line.ends_with("LICENSE"))
                .collect::<Vec<_>>()
                .join("\n"),
            format!("{manifest}{hash}           7  LICENSE\n"),
        ] {
            std::fs::write(&inventory, invalid).unwrap();
            assert!(check_package_layout(&root, false).is_err());
        }
        std::fs::write(&inventory, &manifest).unwrap();
        check_package_layout(&root, false).unwrap();
        for file in ["LICENSE", "trimasel.exe", "mozc/llama-server.exe"] {
            std::fs::write(root.join(file), b"").unwrap();
            assert!(
                check_package_layout(&root, false)
                    .unwrap_err()
                    .contains("empty package file")
            );
            std::fs::write(root.join(file), b"fixture").unwrap();
        }
        for extra in ["model.gguf", "mozc/hidden.GGUF"] {
            std::fs::write(root.join(extra), b"fixture").unwrap();
            assert!(check_package_layout(&root, false).is_err());
            std::fs::remove_file(root.join(extra)).unwrap();
        }
        std::fs::create_dir(root.join("mozc/models")).unwrap();
        assert!(check_package_layout(&root, false).is_err());
        std::fs::remove_dir_all(root.parent().unwrap()).unwrap();
    }

    fn matches_embedded_document(image: &[u8], marker: &str, document: &[u8]) -> bool {
        let start = format!("TRIMASEL_{marker}_BEGIN\0");
        let end = format!("\0TRIMASEL_{marker}_END");
        let mut found = false;
        for (offset, bytes) in image.windows(start.len()).enumerate() {
            if bytes == start.as_bytes() {
                let body = &image[offset + start.len()..];
                if !body
                    .strip_prefix(document)
                    .is_some_and(|tail| tail.starts_with(end.as_bytes()))
                {
                    return false;
                }
                found = true;
            }
        }
        found
    }

    fn check_embedded_documents(
        image: &[u8],
        license: &[u8],
        notice: &[u8],
    ) -> Result<(), &'static str> {
        if !matches_embedded_document(image, "LICENSE", license) {
            return Err("rebuild trimasel.exe with the packaged LICENSE");
        }
        if !matches_embedded_document(image, "NOTICE", notice) {
            return Err("rebuild trimasel.exe with the packaged NOTICE.md");
        }
        Ok(())
    }

    #[test]
    fn every_embedded_document_must_match_its_own_packaged_copy() {
        let license = b"TRIMASEL_LICENSE_BEGIN\0terms\r\n\0TRIMASEL_LICENSE_END";
        let notice = b"TRIMASEL_NOTICE_BEGIN\0credits\0TRIMASEL_NOTICE_END";
        let valid = [license.as_slice(), notice].concat();
        let check = |image: &[u8]| check_embedded_documents(image, b"terms\r\n", b"credits");
        assert_eq!(check(&valid.repeat(2)), Ok(()));
        // Even a line-ending difference matters between the executable and its ZIP.
        assert!(check_embedded_documents(&valid, b"terms\n", b"credits").is_err());
        for (missing, stale, truncated, name) in [
            (
                notice.as_slice(),
                b"TRIMASEL_LICENSE_BEGIN\0terms\r\nextra\0TRIMASEL_LICENSE_END".as_slice(),
                &license[..license.len() - 1],
                "LICENSE",
            ),
            (
                license.as_slice(),
                b"TRIMASEL_NOTICE_BEGIN\0credits extra\0TRIMASEL_NOTICE_END".as_slice(),
                &notice[..notice.len() - 1],
                "NOTICE.md",
            ),
        ] {
            assert!(check(missing).unwrap_err().ends_with(name));
            for extra in [stale, truncated] {
                let image = [valid.as_slice(), extra].concat();
                assert!(check(&image).unwrap_err().ends_with(name));
            }
        }
    }

    fn menu_actions(
        app: &AppServices,
        language: UiLanguage,
    ) -> impl FnMut(Target) -> PanelView + '_ {
        use trimasel_conversion::AsciiFallbackEngine;
        use trimasel_overlay::{EngineHost, KeyboardController, RecordingSink};
        use trimasel_ui::Layout;

        let layout = Layout::standard();
        let mut keyboard = KeyboardController::new(
            EngineHost::ready(Box::new(AsciiFallbackEngine::new())),
            Box::new(RecordingSink::new()),
        );
        keyboard.set_services(Box::new(app.clone()));
        keyboard.configure(language, &layout);
        move |target| {
            keyboard.activate(&layout, target, Instant::now());
            app.wait_idle();
            keyboard.poll(Instant::now(), false);
            keyboard.view().panel.unwrap()
        }
    }

    fn read_to_end(
        press: &mut impl FnMut(Target) -> PanelView,
        mut panel: PanelView,
        consent: &ConsentText,
    ) {
        let mut visible = String::new();
        assert!(panel.buttons[4].enabled);
        while panel.buttons[4].enabled {
            assert!(!panel.buttons[0].enabled);
            assert_eq!(press(Target::PanelButton(0)), panel);
            visible.push_str(&panel.lines.concat());
            let next = press(Target::PanelButton(4));
            assert_ne!(next.note, panel.note);
            panel = next;
        }
        visible.push_str(&panel.lines.concat());
        // Wrapping can move spaces and line breaks, but must preserve every other character.
        let compact = |s: &str| s.split_whitespace().collect::<String>();
        assert_eq!(compact(&visible), compact(&consent.body));
        assert!(panel.buttons[0].enabled);
    }

    fn read_consent_pages(app: &AppServices, language: UiLanguage, accept: bool) {
        let mut press = menu_actions(app, language);
        let menu = press(Target::Menu);
        let first = press(Target::MenuItem(2));
        read_to_end(&mut press, first, &app.model_consent(language));
        if accept {
            press(Target::PanelButton(0));
        } else {
            assert_eq!(press(Target::PanelButton(2)), menu);
            assert!(!press(Target::MenuItem(2)).buttons[0].enabled);
            assert_eq!(press(Target::PanelButton(2)), menu);
        }
    }

    fn check_packaged_consent(
        body: impl FnOnce() -> Vec<u8>,
    ) -> (AppServices, StoragePaths, Arc<AtomicU32>) {
        use trimasel_models::{NOTICE_MD, ZENZ_V3_2_SMALL};
        let spec = &ZENZ_V3_2_SMALL;
        let package = PathBuf::from(
            std::env::var_os("TRIMASEL_TEST_PACKAGE")
                .filter(|p| !p.is_empty())
                .expect("set TRIMASEL_TEST_PACKAGE to the extracted package folder"),
        );
        let pending = !trimasel_models::pending_notice_lines().is_empty();
        check_package_layout(&package, pending).unwrap();
        let check_document = |name: &str, source: &str| {
            let document = std::fs::read_to_string(package.join(name)).unwrap();
            assert!(
                document.replace("\r\n", "\n") == source.replace("\r\n", "\n"),
                "{name} differs from the source checkout"
            );
            document
        };
        let license = check_document("LICENSE", trimasel_models::TRIMASEL_LICENSE);
        check_document("USER-GUIDE.md", include_str!("../../../docs/user-guide.md"));
        let notice = check_document("NOTICE.md", NOTICE_MD);
        let exe = std::fs::read(package.join("trimasel.exe")).unwrap();
        check_embedded_documents(&exe, license.as_bytes(), notice.as_bytes()).unwrap();
        let body = body();
        let paths = StoragePaths::under(scratch("package"));
        let requests = Arc::new(AtomicU32::new(0));
        let app = AppServices::new(
            spec,
            paths.clone(),
            Box::new(FakeDownloader {
                body,
                requests: requests.clone(),
                cancel: None,
                fail: None,
            }),
            true,
            Box::new(|| Ok(())),
        );
        assert!(app.check_at_startup().is_none());
        let languages = [UiLanguage::English, UiLanguage::Japanese];
        for language in languages {
            let consent = app.model_consent(language);
            let attribution = spec.attribution(lang(language));
            for required in [
                spec.name(lang(language)),
                "73,871,936",
                spec.sha256,
                spec.download_url,
                spec.license(lang(language)),
                attribution,
            ] {
                assert!(consent.body.contains(required));
            }
            assert!(notice.replace("\r\n", "\n").contains(attribution));
            read_consent_pages(&app, language, false);
            app.wait_idle();
            assert_eq!(requests.load(Ordering::SeqCst), 0);
        }
        assert_eq!(requests.load(Ordering::SeqCst), 0);
        (app, paths, requests)
    }

    #[test]
    #[ignore = "set TRIMASEL_TEST_PACKAGE to check the package without a model"]
    fn packaged_consent_without_model() {
        let (app, paths, requests) = check_packaged_consent(Vec::new);
        app.wait_idle();
        assert_eq!(requests.load(Ordering::SeqCst), 0);
        assert!(!paths.models.exists());
        let _ = std::fs::remove_dir(paths.root.parent().unwrap());
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires TRIMASEL_TEST_MOZKEY_DIR and no other TRIMASEL conversion server"]
    fn mozkey_converts_after_declining_the_model() {
        use trimasel_conversion::{ConversionEngine, EngineFlavor, EngineHealth, SharedEngine};
        use trimasel_modeless::{ModelessControl, ModelessEngine, OverrideStore};
        use trimasel_overlay::{EngineHost, KeyboardController, RecordingSink, SinkEvent};
        use trimasel_ui::{KeyKind, Layer, Layout};

        let dir = PathBuf::from(
            std::env::var_os("TRIMASEL_TEST_MOZKEY_DIR").expect("set TRIMASEL_TEST_MOZKEY_DIR"),
        );
        assert!(dir.is_absolute());
        let bundle = crate::Bundle::detect(dir, false);
        assert!(bundle.zenz_capable);
        let paths = StoragePaths::under(scratch("decline"));
        let requests = Arc::new(AtomicU32::new(0));
        let app = AppServices::new(
            &trimasel_models::ZENZ_V3_2_SMALL,
            paths.clone(),
            Box::new(FakeDownloader {
                body: Vec::new(),
                requests: requests.clone(),
                cancel: None,
                fail: Some(DownloadError::Timeout),
            }),
            bundle.zenz_capable,
            Box::new(|| Ok(())),
        );
        let mut shared = SharedEngine::new(crate::make_engine(
            &paths,
            Some(bundle),
            &app,
            Default::default(),
        ));
        shared.start().unwrap();
        assert_eq!(shared.health(), EngineHealth::Ready);
        assert_eq!(shared.flavor(), EngineFlavor::Mozkey);
        let app = app.with_engine(shared.clone());
        assert_eq!(app.model_status(), ModelStatus::Missing);
        let control = ModelessControl::new();
        let engine = ModelessEngine::with_control(
            shared.clone(),
            OverrideStore::open(&paths.overrides_file).unwrap(),
            control.clone(),
        );
        let sink = RecordingSink::new();
        let sent = sink.handle();
        let mut keyboard =
            KeyboardController::new(EngineHost::ready(Box::new(engine)), Box::new(sink));
        keyboard.set_modeless_control(control);
        keyboard.set_services(Box::new(app.clone()));
        let layout = Layout::standard();
        let language = UiLanguage::Japanese;
        keyboard.configure(language, &layout);
        let consent = app.model_consent(language);
        for (accept, keys, reading, result) in [
            (false, "nihongo", "にほんご", "日本語"),
            (true, "toukyou", "とうきょう", "東京"),
        ] {
            let mut press = |target| {
                keyboard.activate(&layout, target, Instant::now());
                app.wait_idle();
                keyboard.poll(Instant::now(), false);
                keyboard.view().panel.unwrap()
            };
            let menu = press(Target::Menu);
            let first = press(Target::MenuItem(2));
            assert_eq!(first.title, consent.title);
            if accept {
                read_to_end(&mut press, first.clone(), &consent);
                assert_eq!(requests.load(Ordering::SeqCst), 0);
                press(Target::PanelButton(0));
                assert_eq!(
                    app.model_status(),
                    ModelStatus::Failed(InstallError::Download(DownloadError::Timeout).to_string())
                );
                // Retry returns to the consent screen without a second request.
                assert_eq!(press(Target::PanelButton(0)), first);
            }
            assert_eq!(press(Target::PanelButton(2)).title, menu.title);
            keyboard.activate(&layout, Target::Menu, Instant::now());
            assert!(!keyboard.panel_open());

            for ch in keys.chars() {
                let key = layout.find_char(Layer::Letters, ch).unwrap();
                keyboard.activate(&layout, Target::Key(key), Instant::now());
            }
            assert_eq!(keyboard.state().preedit.text(), reading);
            for kind in [KeyKind::Space, KeyKind::Enter] {
                let key = layout.find_key(Layer::Letters, kind).unwrap();
                keyboard.activate(&layout, Target::Key(key), Instant::now());
            }
            assert_eq!(
                std::mem::take(&mut *sent.lock().unwrap()),
                [SinkEvent::Text(result.into())]
            );
            app.wait_idle();
            assert_eq!(requests.load(Ordering::SeqCst), u32::from(accept));
            assert_no_model_files(&paths);
            assert_eq!(shared.health(), EngineHealth::Ready);
        }
        drop(keyboard);
        shared.stop();
        app.remove_user_data().unwrap();
        std::fs::remove_dir(paths.root.parent().unwrap()).unwrap();
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires TRIMASEL_TEST_MOZKEY_DIR, TRIMASEL_TEST_GGUF and no running Mozkey"]
    fn mozkey_starts_with_a_damaged_model_and_uses_the_offline_repair() {
        use trimasel_conversion::{EngineFlavor, EngineHealth, HistoryMode, Key};

        let dir = PathBuf::from(std::env::var_os("TRIMASEL_TEST_MOZKEY_DIR").unwrap());
        assert!(dir.is_absolute());
        let bundle = crate::Bundle::detect(dir, false);
        assert!(bundle.zenz_capable && bundle.mozkey);
        let spec = &trimasel_models::ZENZ_V3_2_SMALL;
        let source = std::env::var_os("TRIMASEL_TEST_GGUF").unwrap();
        let mut bytes = std::fs::read(source).unwrap();
        assert_eq!(bytes.len() as u64, spec.size);
        assert_eq!(sha256_hex(&bytes), spec.sha256);

        let s = setup_for(spec, "repair", &[], false, Some(DownloadError::Timeout));
        std::fs::create_dir_all(&s.paths.models).unwrap();
        let path = s.paths.models.join(spec.local_file_name);
        // Change only the copy. Keep its size and the user's choice fixed.
        *bytes.last_mut().unwrap() ^= 1;
        std::fs::write(&path, &bytes).unwrap();
        let start = || {
            let preferences = trimasel_overlay::ConversionPreferences {
                zenz: Some(true),
                history: HistoryMode::Off,
                ..Default::default()
            };
            let mut engine =
                crate::make_engine(&s.paths, Some(bundle.clone()), &s.services, preferences);
            engine.start().unwrap();
            assert_eq!(engine.health(), EngineHealth::Ready);
            assert_eq!(engine.flavor(), EngineFlavor::Mozkey);
            engine
        };

        let mut engine = start();
        assert!(matches!(s.services.model_status(), ModelStatus::Invalid(_)));
        assert!(!engine.zenz().unwrap().zenz_settings().enabled);
        let session = engine.create_session().unwrap();
        for c in "nihongo".chars() {
            engine.send_key(session, c.into()).unwrap();
        }
        let state = engine.send_key(session, Key::Space.into()).unwrap();
        assert!(!state.zenz_applied);
        let result = engine.send_key(session, Key::Enter.into()).unwrap();
        assert_eq!(result.committed.as_deref(), Some("日本語"));
        engine.delete_session(session).unwrap();
        engine.stop();
        drop(engine);
        s.services.wait_idle();
        assert_eq!(s.requests.load(Ordering::SeqCst), 0);
        assert!(std::fs::read(&path).unwrap() == bytes);

        *bytes.last_mut().unwrap() ^= 1;
        std::fs::write(&path, &bytes).unwrap();
        drop(bytes);
        let mut engine = start();
        assert_eq!(
            s.services.model_status(),
            ModelStatus::Ready { active: true }
        );
        assert!(engine.zenz().unwrap().zenz_settings().enabled);
        // The first correction may time out while the scorer loads the model.
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let session = engine.create_session().unwrap();
            engine.set_context(session, "淹れたてのお茶が", "").unwrap();
            for c in "atsui".chars() {
                engine.send_key(session, c.into()).unwrap();
            }
            let settled = engine
                .settle_async(session, Duration::from_secs(8))
                .unwrap();
            let result = engine.send_key(session, Key::Enter.into()).unwrap();
            engine.delete_session(session).unwrap();
            if settled.is_some_and(|state| state.zenz_applied) {
                assert_eq!(result.committed.as_deref(), Some("熱い"));
                break;
            }
            assert!(
                Instant::now() < deadline,
                "no correction after local repair"
            );
            std::thread::sleep(Duration::from_millis(500));
        }
        engine.stop();
        s.services.wait_idle();
        assert_eq!(s.requests.load(Ordering::SeqCst), 0);
    }

    fn assert_no_model_files(paths: &StoragePaths) {
        if paths.models.try_exists().unwrap() {
            assert!(std::fs::read_dir(&paths.models).unwrap().next().is_none());
        }
    }

    fn check_rejected_checksum(app: &AppServices, requests: &AtomicU32, actual: String) {
        let expected = app.inner.spec.sha256.to_owned();
        assert_ne!(actual, expected);
        let error = InstallError::Mismatch(trimasel_models::Mismatch::Sha256 { expected, actual });
        app.wait_idle();
        assert_eq!(app.model_status(), ModelStatus::Failed(error.to_string()));
        // Check before startup can remove a leftover partial file.
        assert_no_model_files(&app.inner.paths);
        assert!(app.check_at_startup().is_none());
        assert_eq!(app.model_status(), ModelStatus::Missing);
        assert_eq!(requests.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_corrupt_last_byte_is_rejected_despite_the_expected_size() {
        let mut damaged = BODY.to_vec();
        *damaged.last_mut().unwrap() ^= 1;
        let s = setup("checksum", &damaged, false, None);
        s.services.check_at_startup();
        s.services.accept_model_download();
        check_rejected_checksum(&s.services, &s.requests, sha256_hex(&damaged));
        drop(s.handle.lock().unwrap().take());
    }

    /// Replay the pinned payload through the same worker as the menu. The
    /// extracted package and the separately obtained model stay read-only.
    #[test]
    #[ignore = "set TRIMASEL_TEST_PACKAGE and TRIMASEL_TEST_GGUF for the offline package check"]
    fn packaged_zenz_consent_and_attribution() {
        let spec = &trimasel_models::ZENZ_V3_2_SMALL;
        let (app, paths, requests) = check_packaged_consent(|| {
            let file = std::env::var_os("TRIMASEL_TEST_GGUF")
                .expect("set TRIMASEL_TEST_GGUF to the pinned model");
            std::fs::read(file).expect("read TRIMASEL_TEST_GGUF")
        });
        let languages = [UiLanguage::English, UiLanguage::Japanese];
        read_consent_pages(&app, UiLanguage::Japanese, true);
        app.wait_idle();
        assert_eq!(app.model_status(), ModelStatus::Ready { active: false });
        let model = app.check_at_startup().expect("verified at restart");
        assert_eq!(model.path(), paths.models.join(spec.local_file_name));
        assert_eq!(
            std::fs::read_to_string(model.attribution_path()).unwrap(),
            spec.attribution_file_text()
        );
        for language in languages {
            assert_eq!(
                app.licenses(language)[1].body,
                spec.attribution(lang(language))
            );
        }
        assert_eq!(requests.load(Ordering::SeqCst), 1);
        // Use the verified test copy. Never edit the supplied model or package.
        let mut damaged = std::fs::read(model.path()).unwrap();
        app.remove_user_data().unwrap();
        assert!(!paths.root.exists());
        std::fs::remove_dir(paths.root.parent().unwrap()).unwrap();
        drop(app);

        *damaged.last_mut().unwrap() ^= 1;
        let actual = sha256_hex(&damaged);
        let (app, paths, requests) = check_packaged_consent(|| damaged);
        read_consent_pages(&app, UiLanguage::English, true);
        check_rejected_checksum(&app, &requests, actual);
        app.remove_user_data().unwrap();
        std::fs::remove_dir(paths.root.parent().unwrap()).unwrap();
    }

    #[test]
    fn startup_reports_a_blocked_model_source_without_network_access() {
        let s = setup("blocked-source", BODY, false, None);
        std::fs::create_dir_all(s.paths.models.join(spec().upstream_file_name)).unwrap();
        assert!(s.services.check_at_startup().is_none());
        assert!(matches!(
            s.services.model_status(),
            ModelStatus::CheckFailed(_)
        ));
        s.services.check_model_file();
        s.services.wait_idle();
        assert!(matches!(
            s.services.model_status(),
            ModelStatus::CheckFailed(_)
        ));
        assert_eq!(s.requests.load(Ordering::SeqCst), 0);
        drop(s.handle.lock().unwrap().take());
    }

    #[test]
    fn offline_trial_keeps_settings_and_learned_choices_separate() {
        use trimasel_modeless::{Language, OverrideStore};
        use trimasel_overlay::{Settings, SettingsFile};

        let s = setup("offline-trial", BODY, false, None);
        let paths = &s.paths;
        let saved = paths.root.with_file_name("saved");
        let trial = paths.root.with_file_name("trial");
        let original = Settings {
            language: UiLanguage::English,
            ..Settings::default()
        };
        SettingsFile::new(&paths.config_file)
            .save(&original)
            .unwrap();
        OverrideStore::open(&paths.overrides_file)
            .unwrap()
            .record("ame", Language::English)
            .unwrap();
        std::fs::rename(&paths.root, &saved).unwrap();

        let mut settings = SettingsFile::new(&paths.config_file);
        assert_eq!(settings.load().unwrap(), Settings::default());
        assert!(
            OverrideStore::open(&paths.overrides_file)
                .unwrap()
                .is_empty()
        );
        assert!(s.services.check_at_startup().is_none());
        assert_eq!(s.services.model_status(), ModelStatus::Missing);
        assert_eq!(s.requests.load(Ordering::SeqCst), 0);
        settings.save(&Settings::default()).unwrap();
        OverrideStore::open(&paths.overrides_file)
            .unwrap()
            .record("ame", Language::Japanese)
            .unwrap();

        std::fs::rename(&paths.root, &trial).unwrap();
        std::fs::rename(&saved, &paths.root).unwrap();
        assert_eq!(
            SettingsFile::new(&paths.config_file).load().unwrap(),
            original
        );
        let choice = |p: &StoragePaths| {
            OverrideStore::open(&p.overrides_file)
                .unwrap()
                .get("ame")
                .unwrap()
                .prefer
        };
        assert_eq!(choice(paths), Language::English);
        assert_eq!(choice(&StoragePaths::under(trial)), Language::Japanese);
        drop(s.handle.lock().unwrap().take());
        std::fs::remove_dir_all(paths.root.parent().unwrap()).unwrap();
    }

    #[test]
    fn startup_finds_no_model_and_uses_no_network() {
        let s = setup("startup", BODY, false, None);
        assert_eq!(s.services.model_status(), ModelStatus::Checking);
        assert!(s.services.check_at_startup().is_none());
        assert_eq!(s.services.model_status(), ModelStatus::Missing);
        assert_eq!(s.requests.load(Ordering::SeqCst), 0);
        // Reading the consent text and the licenses downloads nothing.
        let consent = s.services.model_consent(UiLanguage::Japanese);
        let _ = s.services.licenses(UiLanguage::Japanese);
        assert_eq!(s.requests.load(Ordering::SeqCst), 0);
        assert_eq!(consent.title, "Zenzモデルをダウンロードしますか？");
        drop(s.handle.lock().unwrap().take());
    }

    #[test]
    fn a_setup_without_mozkey_offers_no_model() {
        let paths = StoragePaths::under(scratch("unavailable"));
        let requests = Arc::new(AtomicU32::new(0));
        let services = AppServices::new(
            spec(),
            paths.clone(),
            Box::new(FakeDownloader {
                body: BODY.to_vec(),
                requests: requests.clone(),
                cancel: None,
                fail: None,
            }),
            false,
            Box::new(|| Ok(())),
        );
        assert_eq!(services.model_status(), ModelStatus::Unavailable);
        assert!(services.check_at_startup().is_none());
        assert_eq!(services.model_status(), ModelStatus::Unavailable);
        services.check_model_file();
        services.wait_idle();
        assert_eq!(services.model_status(), ModelStatus::Unavailable);
        services.accept_model_download();
        services.wait_idle();
        assert_eq!(requests.load(Ordering::SeqCst), 0);
        assert!(!paths.models.exists());
        assert_eq!(services.model_status(), ModelStatus::Unavailable);
        std::fs::remove_dir_all(paths.root.parent().unwrap()).unwrap();
    }

    #[test]
    fn the_consent_text_shows_what_d2_requires() {
        let s = setup("consent", BODY, false, None);
        for language in [UiLanguage::Japanese, UiLanguage::English] {
            let consent = s.services.model_consent(language);
            let spec = spec();
            assert!(consent.body.starts_with(match language {
                UiLanguage::Japanese => "ダウンロード後に",
                UiLanguage::English => "Restart TRIMASEL",
            }));
            for needed in [
                spec.sha256,
                spec.download_url,
                &s.services.model_folder(),
                &BODY.len().to_string(),
                spec.attribution(lang(language)).lines().next().unwrap(),
                spec.license(lang(language)),
            ] {
                assert!(
                    consent.body.contains(needed),
                    "{needed} in {}",
                    consent.body
                );
            }
            assert!(!consent.accept.is_empty() && !consent.decline.is_empty());
            assert!(!consent.check_file.is_empty());
        }
        drop(s.handle.lock().unwrap().take());
    }

    #[test]
    fn accepting_downloads_and_verifies_before_the_next_start() {
        let s = setup("download", BODY, false, None);
        s.services.check_at_startup();
        s.services.accept_model_download();
        s.services.wait_idle();
        assert_eq!(
            s.services.model_status(),
            ModelStatus::Ready { active: false }
        );
        assert_eq!(s.requests.load(Ordering::SeqCst), 1);
        let model = s.paths.models.join("test-model.gguf");
        assert_eq!(std::fs::read(&model).unwrap(), BODY);
        // Place 3 of the attribution: the file next to the model.
        assert!(s.paths.models.join("test-model.ATTRIBUTION.txt").is_file());
        // Place 2: the license screen lists the installed model.
        let licenses = s.services.licenses(UiLanguage::English);
        assert!(licenses[1].title.contains("Test model"));
        assert!(licenses[1].body.contains("Test License"));
        assert!(licenses[0].body.contains("MIT License"));
        // The next start returns the verified model for the launch configuration.
        assert!(s.services.check_at_startup().is_some());
        assert_eq!(
            s.services.model_status(),
            ModelStatus::Ready { active: true }
        );
        drop(s.handle.lock().unwrap().take());
    }

    #[test]
    fn startup_rechecks_an_installed_model_after_corruption_and_offline_repair() {
        let s = setup("offline-repair", BODY, false, None);
        let path = s.paths.models.join(spec().local_file_name);
        std::fs::create_dir_all(&s.paths.models).unwrap();
        std::fs::write(&path, BODY).unwrap();
        assert!(s.services.check_at_startup().is_some());

        // Keep the size unchanged so only a content check can detect the damage.
        let mut damaged = BODY.to_vec();
        damaged[0] ^= 1;
        std::fs::write(&path, damaged).unwrap();
        assert!(s.services.check_at_startup().is_none());
        assert!(matches!(s.services.model_status(), ModelStatus::Invalid(_)));
        assert!(
            s.services
                .licenses(UiLanguage::English)
                .iter()
                .all(|part| !part.title.contains("Test model"))
        );

        std::fs::write(&path, BODY).unwrap();
        s.services.check_model_file();
        s.services.wait_idle();
        assert_eq!(
            s.services.model_status(),
            ModelStatus::Ready { active: false }
        );
        assert!(s.services.check_at_startup().is_some());
        assert_eq!(
            s.services.model_status(),
            ModelStatus::Ready { active: true }
        );
        assert!(
            s.services
                .licenses(UiLanguage::English)
                .iter()
                .any(|part| part.title.contains("Test model"))
        );
        assert_eq!(s.requests.load(Ordering::SeqCst), 0);
        drop(s.handle.lock().unwrap().take());
    }

    #[test]
    fn a_file_that_does_not_match_is_deleted_and_reported() {
        let s = setup(
            "mismatch",
            b"something else entirely, same idea",
            false,
            None,
        );
        s.services.check_at_startup();
        s.services.accept_model_download();
        s.services.wait_idle();
        assert!(matches!(s.services.model_status(), ModelStatus::Failed(_)));
        assert!(!s.paths.models.join("test-model.gguf").exists());
        assert!(!s.paths.models.join("test-model.gguf.part").exists());
        // The licenses do not list a model that is not installed.
        let licenses = s.services.licenses(UiLanguage::Japanese);
        assert!(licenses.iter().all(|l| !l.title.contains("試験用モデル")));
        drop(s.handle.lock().unwrap().take());

        let s = setup("offline", BODY, false, Some(DownloadError::Timeout));
        s.services.check_at_startup();
        s.services.accept_model_download();
        s.services.wait_idle();
        assert_eq!(
            s.services.model_status(),
            ModelStatus::Failed("download failed: download timed out".into())
        );
        drop(s.handle.lock().unwrap().take());
    }

    #[test]
    fn retry_after_an_interrupted_download_requires_fresh_consent() {
        struct InterruptedOnce(Arc<AtomicU32>);
        impl Downloader for InterruptedOnce {
            fn download(
                &self,
                _: &DownloadRequest<'_>,
                sink: &mut dyn DownloadSink,
            ) -> Result<(), DownloadError> {
                let attempt = self.0.fetch_add(1, Ordering::SeqCst);
                assert!(sink.on_response(Some(BODY.len() as u64)).is_continue());
                let (start, end) = BODY.split_at(BODY.len() / 2);
                assert!(sink.on_data(start).is_continue());
                if attempt == 0 {
                    return Err(DownloadError::Timeout);
                }
                assert!(sink.on_data(end).is_continue());
                Ok(())
            }
        }

        for language in [UiLanguage::Japanese, UiLanguage::English] {
            let paths = StoragePaths::under(scratch("retry"));
            let requests = Arc::new(AtomicU32::new(0));
            let app = AppServices::new(
                spec(),
                paths.clone(),
                Box::new(InterruptedOnce(requests.clone())),
                true,
                Box::new(|| Ok(())),
            );
            assert!(app.check_at_startup().is_none());
            let mut press = menu_actions(&app, language);
            let menu = press(Target::Menu);
            let first = press(Target::MenuItem(2));
            let consent = app.model_consent(language);
            read_to_end(&mut press, first.clone(), &consent);
            assert_eq!(requests.load(Ordering::SeqCst), 0);
            let failure = press(Target::PanelButton(0));
            assert_eq!(
                app.model_status(),
                ModelStatus::Failed(InstallError::Download(DownloadError::Timeout).to_string())
            );
            assert_no_model_files(&paths);
            assert_eq!(requests.load(Ordering::SeqCst), 1);

            // Retry must return to page one. Declining leaves the failure visible.
            assert_eq!(press(Target::PanelButton(0)), first);
            let back = press(Target::PanelButton(2));
            assert_eq!(back.title, menu.title);
            assert_ne!(back.items[2].detail, menu.items[2].detail);
            assert_eq!(press(Target::MenuItem(2)), failure);
            assert_eq!(requests.load(Ordering::SeqCst), 1);
            let retry = press(Target::PanelButton(0));
            assert_eq!(retry, first);
            read_to_end(&mut press, retry, &consent);
            assert_eq!(requests.load(Ordering::SeqCst), 1);
            press(Target::PanelButton(0));
            assert_eq!(app.model_status(), ModelStatus::Ready { active: false });
            let model = app.check_at_startup().unwrap();
            assert_eq!(std::fs::read(model.path()).unwrap(), BODY);
            assert_eq!(requests.load(Ordering::SeqCst), 2);
            app.remove_user_data().unwrap();
            std::fs::remove_dir(paths.root.parent().unwrap()).unwrap();
        }
    }

    #[test]
    fn stopping_a_download_leaves_nothing_behind() {
        let s = setup("cancel", BODY, true, None);
        s.services.check_at_startup();
        s.services.accept_model_download();
        s.services.wait_idle();
        assert_eq!(s.services.model_status(), ModelStatus::Missing);
        assert!(!s.paths.models.join("test-model.gguf").exists());
        assert!(!s.paths.models.join("test-model.gguf.part").exists());
        drop(s.handle.lock().unwrap().take());
    }

    #[test]
    fn stopping_a_download_reports_a_check_failure_when_the_folder_is_blocked() {
        let s = setup("cancel-blocked", BODY, true, None);
        s.services.check_at_startup();
        std::fs::create_dir_all(s.paths.models.join(spec().upstream_file_name)).unwrap();
        s.services.accept_model_download();
        s.services.wait_idle();
        assert!(matches!(
            s.services.model_status(),
            ModelStatus::CheckFailed(detail) if detail.starts_with("file error:")
        ));
        assert!(!s.paths.models.join("test-model.gguf.part").exists());
        drop(s.handle.lock().unwrap().take());
    }

    #[test]
    fn a_file_copied_into_the_folder_is_found_without_the_network() {
        let s = setup("placed", BODY, false, None);
        s.services.check_at_startup();
        s.services.check_model_file();
        s.services.wait_idle();
        assert_eq!(s.services.model_status(), ModelStatus::Missing);

        std::fs::create_dir_all(&s.paths.models).unwrap();
        // Under the name it has at its source.
        std::fs::write(s.paths.models.join("file.gguf"), b"wrong").unwrap();
        s.services.check_model_file();
        s.services.wait_idle();
        assert!(matches!(s.services.model_status(), ModelStatus::Invalid(_)));

        std::fs::write(s.paths.models.join("file.gguf"), BODY).unwrap();
        s.services.check_model_file();
        s.services.wait_idle();
        assert_eq!(
            s.services.model_status(),
            ModelStatus::Ready { active: false }
        );
        assert!(s.paths.models.join("test-model.gguf").is_file());
        assert_eq!(s.requests.load(Ordering::SeqCst), 0);
        drop(s.handle.lock().unwrap().take());
    }

    #[test]
    fn long_notices_are_split_at_their_headings() {
        let body = "# Notices\n\nIntro.\n\n## 1. `a.exe`\n\nOne.\n\n```\n# not a heading\n## nor this\n```\n\n## 2. Texts\n\nTwo.\n\n---\n\n# 日本語\n\n前書き。\n\n## 1. `a.exe`\n\n一。\n";
        let titles = |parts: &[LicenseText]| -> Vec<String> {
            parts.iter().map(|p| p.title.clone()).collect()
        };

        let english = notice_parts("Third-party notices", body, false);
        assert_eq!(
            titles(&english),
            [
                "Third-party notices",
                "1. a.exe",
                "2. Texts",
                "日本語",
                "1. a.exe"
            ]
        );
        assert_eq!(english[0].body, "# Notices\n\nIntro.");
        assert!(english[1].body.contains("# not a heading\n## nor this"));
        // Nothing is lost: the parts hold every line of the text.
        let lines =
            |parts: &[LicenseText]| -> usize { parts.iter().map(|p| p.body.lines().count()).sum() };
        let blank_between = english.len() - 1;
        assert_eq!(
            lines(&english) + blank_between,
            body.trim_end().lines().count()
        );

        let japanese = notice_parts("表記", body, true);
        assert_eq!(
            titles(&japanese),
            ["表記", "1. a.exe", "Notices", "1. a.exe", "2. Texts"]
        );
        assert!(japanese[0].body.starts_with("# 日本語"));
        assert_eq!(lines(&japanese), lines(&english));

        // A text without headings stays one part.
        let plain = notice_parts("TRIMASEL", "MIT License\n\nPermission…\n", true);
        assert_eq!(plain.len(), 1);
        assert_eq!(plain[0].title, "TRIMASEL");
        assert_eq!(plain[0].body, "MIT License\n\nPermission…");
    }

    #[test]
    fn the_license_screen_starts_in_the_chosen_language() {
        let s = setup("licenses", BODY, false, None);
        let japanese = s.services.licenses(UiLanguage::Japanese);
        let english = s.services.licenses(UiLanguage::English);
        assert_eq!(japanese.len(), english.len());
        assert!(japanese.len() > 10, "{}", japanese.len());
        let version = env!("CARGO_PKG_VERSION");
        assert_eq!(
            japanese[0].title,
            format!("TRIMASEL {version}（MITライセンス）")
        );
        assert_eq!(
            english[0].title,
            format!("TRIMASEL {version} (MIT License)")
        );
        assert_eq!(japanese[1].title, "サードパーティ製コンポーネントの表記");
        assert!(japanese[1].body.starts_with("日本語"));
        assert_eq!(english[1].title, "Third-party notices");
        assert!(english[1].body.starts_with("Third-party notices"));
        assert!(!english[1].body.contains("[日本語](#日本語)"));
        assert_eq!(
            display_notices("```text\n# **verbatim** `x`\n```"),
            "# **verbatim** `x`\n"
        );
        // Both orders show the same text.
        let size = |parts: &[LicenseText]| -> usize { parts.iter().map(|p| p.body.len()).sum() };
        assert_eq!(size(&japanese), size(&english));
        drop(s.handle.lock().unwrap().take());
    }

    #[test]
    fn erasure_times_out_without_deleting_data_while_a_download_is_stalled() {
        use std::sync::mpsc;

        struct StalledDownload {
            started: mpsc::Sender<()>,
            resume: Mutex<mpsc::Receiver<()>>,
        }

        impl Downloader for StalledDownload {
            fn download(
                &self,
                _: &DownloadRequest<'_>,
                sink: &mut dyn DownloadSink,
            ) -> Result<(), DownloadError> {
                assert!(sink.on_response(Some(BODY.len() as u64)).is_continue());
                assert!(sink.on_data(&BODY[..1]).is_continue());
                self.started.send(()).unwrap();
                self.resume
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(15))
                    .unwrap();
                if sink.on_data(&BODY[1..]).is_break() {
                    return Err(DownloadError::Stopped);
                }
                Ok(())
            }
        }

        let paths = StoragePaths::under(scratch("erase-stalled"));
        std::fs::create_dir_all(&paths.mozc_profile).unwrap();
        std::fs::write(&paths.overrides_file, b"keep").unwrap();
        let (started, ready) = mpsc::channel();
        let (resume, paused) = mpsc::channel();
        let stops = Arc::new(AtomicU32::new(0));
        let count = stops.clone();
        let services = AppServices::new(
            spec(),
            paths.clone(),
            Box::new(StalledDownload {
                started,
                resume: Mutex::new(paused),
            }),
            true,
            Box::new(move || {
                count.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }),
        );
        assert!(services.check_at_startup().is_none());
        services.accept_model_download();
        ready.recv_timeout(Duration::from_secs(5)).unwrap();
        let partial = paths.models.join("test-model.gguf.part");
        assert!(partial.is_file());

        // Deletion must fail before stopping conversion or removing any files.
        assert!(services.remove_user_data().is_err());
        assert_eq!(stops.load(Ordering::SeqCst), 0);
        assert_eq!(std::fs::read(&paths.overrides_file).unwrap(), b"keep");
        assert!(partial.is_file());

        // The worker sees the cancellation as soon as the next chunk arrives.
        resume.send(()).unwrap();
        services.wait_idle();
        assert_eq!(services.model_status(), ModelStatus::Missing);
        assert!(!partial.exists());
        assert!(!paths.models.join(spec().local_file_name).exists());
        assert_eq!(std::fs::read(&paths.overrides_file).unwrap(), b"keep");

        services.remove_user_data().unwrap();
        assert_eq!(stops.load(Ordering::SeqCst), 1);
        assert!(!paths.root.exists());
        std::fs::remove_dir(paths.root.parent().unwrap()).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn removing_data_reports_a_locked_profile_and_succeeds_after_close() {
        use std::os::windows::fs::OpenOptionsExt;

        use trimasel_conversion::AsciiFallbackEngine;
        use trimasel_overlay::{AppCommand, EngineHost, KeyboardController, RecordingSink};
        use trimasel_ui::{Layout, Target};

        let s = setup("locked-profile", BODY, false, None);
        let layout = Layout::standard();
        let mut keyboard = KeyboardController::new(
            EngineHost::ready(Box::new(AsciiFallbackEngine::new())),
            Box::new(RecordingSink::new()),
        );
        keyboard.set_services(Box::new(s.services.clone()));
        keyboard.configure(UiLanguage::Japanese, &layout);
        let mut press = |target| {
            let command = keyboard.activate(&layout, target, Instant::now());
            (command, keyboard.view().panel)
        };
        std::fs::create_dir_all(&s.paths.mozc_profile).unwrap();
        let history = s.paths.mozc_profile.join("user_history.db");
        std::fs::write(&history, b"history").unwrap();
        let neighbor = s.paths.root.with_file_name("Mozc");
        std::fs::create_dir(&neighbor).unwrap();
        let other = neighbor.join("user_history.db");
        std::fs::write(&other, b"neighbor").unwrap();

        // Keep the handle open for the entire retry loop. Other files in the
        // same tree may already be gone when removal reports the failure.
        let lock = std::fs::File::options()
            .read(true)
            .share_mode(0)
            .open(&history)
            .unwrap();
        let (command, menu) = press(Target::Menu);
        assert_eq!(command, None);
        let (command, confirm) = press(Target::MenuItem(4));
        assert_eq!(command, None);
        assert_eq!(s.stops.load(Ordering::SeqCst), 0);
        let (command, failure) = press(Target::PanelButton(0));
        assert_eq!(command, None);
        let failure = failure.unwrap();
        assert_eq!(failure.title, "保存データを消せませんでした");
        let location = trimasel_ui::wrap_text(
            &format!("場所：{}", s.paths.root.display()),
            trimasel_ui::PanelText::Large.columns(),
        );
        assert!(
            failure
                .lines
                .windows(location.len())
                .any(|lines| lines == location)
        );
        let message = failure.lines.concat();
        let (_, detail) = message.split_once("詳細：").unwrap();
        assert!(!detail.trim().is_empty());
        assert_eq!(s.stops.load(Ordering::SeqCst), 1);
        assert_eq!(std::fs::read(&other).unwrap(), b"neighbor");

        drop(lock);
        assert_eq!(std::fs::read(&history).unwrap(), b"history");
        // Dismissing the error must not repeat a destructive action.
        assert_eq!(press(Target::PanelButton(0)), (None, menu));
        assert_eq!(press(Target::MenuItem(4)), (None, confirm));
        assert_eq!(s.stops.load(Ordering::SeqCst), 1);
        assert_eq!(std::fs::read(&history).unwrap(), b"history");
        assert_eq!(
            press(Target::PanelButton(0)),
            (Some(AppCommand::Exit), None)
        );
        assert_eq!(s.stops.load(Ordering::SeqCst), 2);
        assert!(!s.paths.root.try_exists().unwrap());
        assert_eq!(std::fs::read(&other).unwrap(), b"neighbor");
    }

    #[test]
    fn erasing_saved_data_stops_conversion_first_and_deletes_the_folders() {
        let s = setup("remove", BODY, false, None);
        std::fs::create_dir_all(&s.paths.mozc_profile).unwrap();
        std::fs::create_dir_all(&s.paths.models).unwrap();
        std::fs::write(&s.paths.overrides_file, "{}").unwrap();
        std::fs::write(&s.paths.config_file, "{}").unwrap();
        assert_eq!(s.services.data_folder(), s.paths.root.display().to_string());
        s.services.remove_user_data().unwrap();
        assert_eq!(s.stops.load(Ordering::SeqCst), 1);
        assert!(!s.paths.root.exists());
        drop(s.handle.lock().unwrap().take());

        // Conversion cannot stop yet: nothing is deleted.
        let paths = StoragePaths::under(scratch("remove-refused"));
        std::fs::create_dir_all(&paths.models).unwrap();
        let services = AppServices::new(
            spec(),
            paths.clone(),
            Box::new(UnsupportedDownloader),
            false,
            Box::new(|| Err("conversion is still starting".into())),
        );
        assert_eq!(
            services.remove_user_data(),
            Err("conversion is still starting".into())
        );
        assert!(paths.models.is_dir());
        let _ = std::fs::remove_dir_all(paths.root.parent().unwrap());
    }

    #[test]
    fn panicking_worker_releases_busy_and_reports_failure() {
        struct PanicOnceDownloader {
            panicked: AtomicBool,
            body: Vec<u8>,
        }

        impl Downloader for PanicOnceDownloader {
            fn download(
                &self,
                _request: &DownloadRequest<'_>,
                sink: &mut dyn DownloadSink,
            ) -> Result<(), DownloadError> {
                if !self.panicked.swap(true, Ordering::SeqCst) {
                    panic!("simulated downloader panic");
                }
                let _ = sink.on_response(Some(self.body.len() as u64));
                let _ = sink.on_data(&self.body);
                Ok(())
            }
        }

        let paths = StoragePaths::under(scratch("panic-worker"));
        let services = AppServices::new(
            spec(),
            paths.clone(),
            Box::new(PanicOnceDownloader {
                panicked: AtomicBool::new(false),
                body: BODY.to_vec(),
            }),
            true,
            Box::new(|| Ok(())),
        );
        assert!(services.check_at_startup().is_none());
        assert_eq!(services.model_status(), ModelStatus::Missing);

        services.accept_model_download();
        let deadline = Instant::now() + Duration::from_secs(5);
        while Arc::strong_count(&services.inner) > 1 {
            assert!(Instant::now() < deadline, "panicking worker did not exit");
            std::thread::sleep(Duration::from_millis(1));
        }

        assert!(
            !services.inner.busy.load(Ordering::SeqCst),
            "busy flag must be cleared when a worker panics"
        );
        assert!(
            matches!(services.model_status(), ModelStatus::Failed(_)),
            "expected Failed after worker panic, got {:?}",
            services.model_status()
        );

        // Retrying the download and erasing saved data both work afterwards.
        services.accept_model_download();
        services.wait_idle();
        assert_eq!(
            services.model_status(),
            ModelStatus::Ready { active: false }
        );
        services.remove_user_data().unwrap();
        assert!(!paths.root.exists());
        let _ = std::fs::remove_dir_all(paths.root.parent().unwrap());
    }
}
