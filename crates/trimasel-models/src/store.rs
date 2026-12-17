//! TRIMASEL's model folder (design Sections 5.3 and 5.4).
//!
//! - [`ModelStore::check`] looks only at local files. It never uses the
//!   network, so starting TRIMASEL without a model makes no network request.
//! - [`ModelStore::download`] needs a [`Consent`] from the consent dialog.
//! - [`ModelStore::install_from_file`] adds a file you copied yourself, for
//!   PCs without network access.
//!
//! A file becomes active only after its size and SHA-256 match the pinned
//! values. Downloads create `<name>.part` exclusively and try to remove
//! it on failure or cancellation. Every installed model gets its
//! attribution file next to it (design Section 6.2, place 3).

use std::fmt;
use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::time::Duration;

use trimasel_platform::{DownloadError, DownloadRequest, DownloadSink, Downloader};

use crate::catalog::ModelSpec;
use crate::consent::{Consent, ConsentRequest};
use crate::sha256::Sha256;

/// Time limit for each network step of a download (connect, each read).
pub const DOWNLOAD_STEP_TIMEOUT: Duration = Duration::from_secs(30);

const CHUNK: usize = 256 * 1024;

/// How a file differs from the pinned values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mismatch {
    Size { expected: u64, actual: u64 },
    Sha256 { expected: String, actual: String },
}

impl fmt::Display for Mismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Size { expected, actual } => {
                write!(f, "file has {actual} bytes, expected {expected}")
            }
            Self::Sha256 { expected, actual } => {
                write!(f, "SHA-256 is {actual}, expected {expected}")
            }
        }
    }
}

/// A model file whose size and SHA-256 matched the pinned values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedModel {
    path: PathBuf,
    attribution_path: PathBuf,
}

impl VerifiedModel {
    /// The model file, for the conversion server.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The attribution file next to the model.
    pub fn attribution_path(&self) -> &Path {
        &self.attribution_path
    }
}

/// What [`ModelStore::check`] found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelState {
    /// No model file. Zenz stays off; Japanese input works without it.
    Missing,
    /// The model is present and verified.
    Ready(VerifiedModel),
    /// A file is present but does not match. It is left in place (it may be
    /// a file you placed yourself); Zenz stays off until it is replaced or
    /// removed.
    Invalid { path: PathBuf, mismatch: Mismatch },
}

/// Download progress.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub received: u64,
    pub total: u64,
}

/// Why a download or install did not complete. The store tries to remove
/// any partial file it created for this attempt.
#[derive(Debug)]
pub enum InstallError {
    /// You cancelled.
    Cancelled,
    /// The network request failed.
    Download(DownloadError),
    /// The server announced a different size before sending the file.
    UnexpectedLength { expected: u64, announced: u64 },
    /// The received or chosen file does not match the pinned values.
    Mismatch(Mismatch),
    /// Reading or writing a local file failed.
    Io(io::Error),
}

impl fmt::Display for InstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("cancelled"),
            Self::Download(e) => write!(f, "download failed: {e}"),
            Self::UnexpectedLength {
                expected,
                announced,
            } => write!(f, "server announced {announced} bytes, expected {expected}"),
            Self::Mismatch(m) => write!(f, "file does not match: {m}"),
            Self::Io(e) => write!(f, "file error: {e}"),
        }
    }
}

impl std::error::Error for InstallError {}

impl From<io::Error> for InstallError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// The model folder (`%LOCALAPPDATA%\trimasel\models` by default; see
/// `StoragePaths::models`).
#[derive(Clone, Debug)]
pub struct ModelStore {
    folder: PathBuf,
}

struct PartFile {
    path: PathBuf,
    committed: bool,
    writer: Option<BufWriter<File>>,
    hasher: Sha256,
    written: u64,
    limit: u64,
}

impl PartFile {
    fn create(path: PathBuf, limit: u64) -> io::Result<Self> {
        let file = File::create_new(&path)?;
        Ok(Self {
            path,
            committed: false,
            writer: Some(BufWriter::with_capacity(CHUNK, file)),
            hasher: Sha256::new(),
            written: 0,
            limit,
        })
    }

    /// Appends `chunk`; refuses to grow past the pinned size.
    fn write(&mut self, chunk: &[u8]) -> Result<(), InstallError> {
        let after = self.written + chunk.len() as u64;
        if after > self.limit {
            return Err(InstallError::Mismatch(Mismatch::Size {
                expected: self.limit,
                actual: after,
            }));
        }
        self.writer
            .as_mut()
            .expect("writer present until commit")
            .write_all(chunk)?;
        self.hasher.update(chunk);
        self.written = after;
        Ok(())
    }

    /// Checks size and SHA-256, flushes to disk, and renames the file to
    /// `dest`.
    fn commit(mut self, spec: &ModelSpec, dest: &Path) -> Result<(), InstallError> {
        if self.written != spec.size {
            return Err(InstallError::Mismatch(Mismatch::Size {
                expected: spec.size,
                actual: self.written,
            }));
        }
        let actual = std::mem::take(&mut self.hasher).finalize_hex();
        if actual != spec.sha256 {
            return Err(InstallError::Mismatch(Mismatch::Sha256 {
                expected: spec.sha256.to_owned(),
                actual,
            }));
        }
        let file = self
            .writer
            .take()
            .expect("writer present until commit")
            .into_inner()
            .map_err(|e| e.into_error())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&self.path, dest)?;
        self.committed = true;
        Ok(())
    }
}

impl Drop for PartFile {
    fn drop(&mut self) {
        if self.committed {
            return;
        }
        // Close before deleting (Windows cannot delete an open file).
        drop(self.writer.take());
        let _ = fs::remove_file(&self.path);
    }
}

/// Receives the download into a [`PartFile`].
struct Receiver<'p> {
    part: PartFile,
    expected: u64,
    on_progress: &'p mut dyn FnMut(Progress) -> ControlFlow<()>,
    error: Option<InstallError>,
}

impl DownloadSink for Receiver<'_> {
    fn on_response(&mut self, content_length: Option<u64>) -> ControlFlow<()> {
        match content_length {
            Some(n) if n != self.expected => {
                self.error = Some(InstallError::UnexpectedLength {
                    expected: self.expected,
                    announced: n,
                });
                ControlFlow::Break(())
            }
            _ => ControlFlow::Continue(()),
        }
    }

    fn on_data(&mut self, chunk: &[u8]) -> ControlFlow<()> {
        if let Err(e) = self.part.write(chunk) {
            self.error = Some(e);
            return ControlFlow::Break(());
        }
        let progress = Progress {
            received: self.part.written,
            total: self.expected,
        };
        if (self.on_progress)(progress).is_break() {
            self.error = Some(InstallError::Cancelled);
            return ControlFlow::Break(());
        }
        ControlFlow::Continue(())
    }
}

/// Reads `path` and compares it with the pinned size and SHA-256.
fn verify_file(spec: &ModelSpec, path: &Path) -> io::Result<Result<(), Mismatch>> {
    let len = fs::metadata(path)?.len();
    if len != spec.size {
        return Ok(Err(Mismatch::Size {
            expected: spec.size,
            actual: len,
        }));
    }
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; CHUNK];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let actual = hasher.finalize_hex();
    if actual != spec.sha256 {
        return Ok(Err(Mismatch::Sha256 {
            expected: spec.sha256.to_owned(),
            actual,
        }));
    }
    Ok(Ok(()))
}

fn model_file_exists(path: &Path) -> io::Result<bool> {
    match fs::metadata(path) {
        Ok(meta) if meta.is_file() => Ok(true),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the destination is not a regular file",
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn same_folder(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

impl ModelStore {
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self {
            folder: folder.into(),
        }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Where the active model file lives.
    pub fn model_path(&self, spec: &ModelSpec) -> PathBuf {
        self.folder.join(spec.local_file_name)
    }

    /// Where the attribution file lives.
    pub fn attribution_path(&self, spec: &ModelSpec) -> PathBuf {
        self.folder.join(spec.attribution_file_name)
    }

    fn partial_path(&self, spec: &ModelSpec) -> PathBuf {
        self.folder.join(format!("{}.part", spec.local_file_name))
    }

    fn attribution_temp_path(&self, spec: &ModelSpec) -> PathBuf {
        self.folder
            .join(format!("{}.tmp", spec.attribution_file_name))
    }

    /// The consent dialog for downloading `spec` into this folder.
    pub fn consent_request<'a>(&self, spec: &'a ModelSpec) -> ConsentRequest<'a> {
        ConsentRequest::new(spec, &self.folder)
    }

    fn preflight_attribution(&self, spec: &ModelSpec) -> io::Result<()> {
        let path = self.attribution_path(spec);
        let exists = model_file_exists(&path)?;
        let Err(error) = model_file_exists(&self.attribution_temp_path(spec)) else {
            return Ok(());
        };
        if exists
            && fs::read_to_string(&path)
                .is_ok_and(|current| current == spec.attribution_file_text())
        {
            return Ok(());
        }
        Err(error)
    }

    fn write_attribution(&self, spec: &ModelSpec) -> io::Result<PathBuf> {
        let path = self.attribution_path(spec);
        let text = spec.attribution_file_text();
        if fs::read_to_string(&path).is_ok_and(|current| current == text) {
            return Ok(path);
        }
        let tmp = self.attribution_temp_path(spec);
        match fs::remove_file(&tmp) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        let mut file = File::create_new(&tmp)?;
        let written = file.write_all(text.as_bytes());
        drop(file);
        if let Err(e) = written.and_then(|()| fs::rename(&tmp, &path)) {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        Ok(path)
    }

    fn ready(&self, spec: &ModelSpec) -> io::Result<VerifiedModel> {
        Ok(VerifiedModel {
            path: self.model_path(spec),
            attribution_path: self.write_attribution(spec)?,
        })
    }

    /// Checks the local files for `spec` without using the network.
    ///
    /// Deletes a `.part` file left by an interrupted download. When only a
    /// file with the source's original name (`ggml-model-Q5_K_M.gguf`) is
    /// present, for example copied by hand, it is verified and renamed.
    /// A verified model always gets its attribution file. Reading the whole
    /// file for the SHA-256 takes a moment, so call this off the UI thread.
    pub fn check(&self, spec: &ModelSpec) -> io::Result<ModelState> {
        match fs::remove_file(self.partial_path(spec)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        let path = self.model_path(spec);
        if model_file_exists(&path)? {
            return Ok(match verify_file(spec, &path)? {
                Ok(()) => ModelState::Ready(self.ready(spec)?),
                Err(mismatch) => ModelState::Invalid { path, mismatch },
            });
        }
        let placed = self.folder.join(spec.upstream_file_name);
        if model_file_exists(&placed)? {
            return Ok(match verify_file(spec, &placed)? {
                Ok(()) => {
                    self.preflight_attribution(spec)?;
                    fs::rename(&placed, &path)?;
                    ModelState::Ready(self.ready(spec)?)
                }
                Err(mismatch) => ModelState::Invalid {
                    path: placed,
                    mismatch,
                },
            });
        }
        Ok(ModelState::Missing)
    }

    /// Downloads the model named by `consent`, verifies it, and activates
    /// it. `on_progress` is called after each chunk; return `Break` to
    /// cancel. Stop the conversion server first when replacing a model it
    /// has open.
    pub fn download(
        &self,
        consent: Consent<'_>,
        downloader: &dyn Downloader,
        on_progress: &mut dyn FnMut(Progress) -> ControlFlow<()>,
    ) -> Result<VerifiedModel, InstallError> {
        if consent.folder() != self.folder() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "download consent covers a different model folder",
            )
            .into());
        }
        let spec = consent.spec();
        fs::create_dir_all(&self.folder)?;
        let dest = self.model_path(spec);
        model_file_exists(&dest)?;
        self.preflight_attribution(spec)?;
        let mut receiver = Receiver {
            part: PartFile::create(self.partial_path(spec), spec.size)?,
            expected: spec.size,
            on_progress,
            error: None,
        };
        let request = DownloadRequest {
            url: spec.download_url,
            timeout: DOWNLOAD_STEP_TIMEOUT,
        };
        let result = downloader.download(&request, &mut receiver);
        if let Some(e) = receiver.error.take() {
            return Err(e);
        }
        result.map_err(InstallError::Download)?;
        receiver.part.commit(spec, &dest)?;
        Ok(self.ready(spec)?)
    }

    /// Adds a model file you obtained yourself (no network use). The file
    /// must match the pinned size and SHA-256. A file elsewhere is copied;
    /// a file already in the model folder is renamed.
    pub fn install_from_file(
        &self,
        spec: &ModelSpec,
        source: &Path,
    ) -> Result<VerifiedModel, InstallError> {
        let dest = self.model_path(spec);
        self.preflight_attribution(spec)?;
        fs::create_dir_all(&self.folder)?;
        model_file_exists(&dest)?;
        let in_folder = source.parent().is_some_and(|parent| {
            let parent = if parent.as_os_str().is_empty() {
                Path::new(".")
            } else {
                parent
            };
            same_folder(parent, &self.folder)
        });
        if in_folder {
            verify_file(spec, source)?.map_err(InstallError::Mismatch)?;
            if !same_folder(source, &dest) {
                fs::rename(source, &dest)?;
            }
            return Ok(self.ready(spec)?);
        }
        let mut part = PartFile::create(self.partial_path(spec), spec.size)?;
        let mut file = File::open(source)?;
        let mut buf = vec![0u8; CHUNK];
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            part.write(&buf[..n])?;
        }
        part.commit(spec, &dest)?;
        Ok(self.ready(spec)?)
    }

    /// Deletes the model, its attribution file, and their temporary files.
    /// Stop the conversion server first.
    pub fn remove(&self, spec: &ModelSpec) -> io::Result<()> {
        fn remove_if_present(path: PathBuf) -> io::Result<()> {
            match fs::remove_file(path) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                result => result,
            }
        }

        remove_if_present(self.model_path(spec))?;
        remove_if_present(self.attribution_path(spec))
            .and(remove_if_present(self.attribution_temp_path(spec)))
            .and(remove_if_present(self.partial_path(spec)))
    }
}
