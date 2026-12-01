//! Optional downloadable models and the notices TRIMASEL shows (design
//! Sections 5.3 and 6.2, D2, D12).
//!
//! - [`catalog`]: models pinned by revision, size, and SHA-256, with their
//!   required attribution text.
//! - [`ConsentRequest`] / [`Consent`]: what the download dialog shows, and
//!   the token that only the dialog's accept button creates.
//! - [`ModelStore`]: checks, downloads, adds, and removes model files. Only
//!   [`ModelStore::download`] uses the network, and it needs a [`Consent`].
//! - [`license_screen`]: the About / License screen, built from the
//!   `LICENSE` and `NOTICE.md` files that ship in the package.
//!
//! No UI library is used; the overlay (M2) renders these contents.

pub mod catalog;
mod consent;
mod notices;
mod sha256;
mod store;

pub use catalog::{CATALOG, Lang, ModelSpec, ZENZ_V3_2_SMALL};
pub use consent::{Consent, ConsentDialog, ConsentField, ConsentRequest};
pub use notices::{
    LicenseScreen, LicenseSection, NOTICE_MD, PENDING_MARKER, TRIMASEL_LICENSE, license_screen,
    pending_notice_lines,
};
pub use sha256::{Sha256, sha256_hex, to_hex};
pub use store::{
    DOWNLOAD_STEP_TIMEOUT, InstallError, Mismatch, ModelState, ModelStore, Progress, VerifiedModel,
};
