//! TRIMASEL's logical storage roots (design Section 5.4).

use std::io;
use std::path::{Path, PathBuf};

/// Where TRIMASEL keeps its data on your PC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoragePaths {
    /// Root of TRIMASEL's data.
    pub root: PathBuf,
    /// Isolated Mozc/Mozkey user profile (user history, user dictionary,
    /// Mozc config). Never `%LOCALAPPDATA%\Mozc` or `LocalLow\Mozc`.
    pub mozc_profile: PathBuf,
    /// TRIMASEL's per-token Japanese/English choices (no-mode-switch
    /// local learning, design Section 5.4).
    pub overrides_file: PathBuf,
    /// Verified Zenz model files.
    pub models: PathBuf,
    /// Overlay and keyboard settings file.
    pub config_file: PathBuf,
}

impl StoragePaths {
    /// Layout under an explicit root (used by tests and portable setups).
    pub fn under(root: impl AsRef<Path>) -> Self {
        let root = root.as_ref().to_path_buf();
        Self {
            mozc_profile: root.join("profile").join("mozc"),
            overrides_file: root.join("profile").join("overrides.json"),
            models: root.join("models"),
            config_file: root.join("config.json"),
            root,
        }
    }

    /// Default layout for the current user: `%LOCALAPPDATA%\trimasel` on
    /// Windows, `$XDG_DATA_HOME/trimasel` (or `~/.local/share/trimasel`)
    /// elsewhere, with the config file under `$XDG_CONFIG_HOME/trimasel`.
    pub fn for_current_user() -> io::Result<Self> {
        #[cfg(windows)]
        {
            let base = std::env::var_os("LOCALAPPDATA").ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotFound, "LOCALAPPDATA is not set")
            })?;
            Ok(Self::under(PathBuf::from(base).join("trimasel")))
        }
        #[cfg(not(windows))]
        {
            let home = std::env::var_os("HOME").map(PathBuf::from);
            let xdg = |var: &str, fallback: &[&str]| -> io::Result<PathBuf> {
                match std::env::var_os(var).map(PathBuf::from) {
                    Some(p) if p.is_absolute() => Ok(p),
                    _ => {
                        let mut p = home.clone().ok_or_else(|| {
                            io::Error::new(io::ErrorKind::NotFound, "HOME is not set")
                        })?;
                        p.extend(fallback);
                        Ok(p)
                    }
                }
            };
            let data = xdg("XDG_DATA_HOME", &[".local", "share"])?.join("trimasel");
            let config = xdg("XDG_CONFIG_HOME", &[".config"])?.join("trimasel");
            let mut paths = Self::under(data);
            paths.config_file = config.join("config.json");
            Ok(paths)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_under_root() {
        let p = StoragePaths::under("r");
        assert_eq!(p.mozc_profile, Path::new("r").join("profile").join("mozc"));
        assert_eq!(
            p.overrides_file,
            Path::new("r").join("profile").join("overrides.json")
        );
        assert_eq!(p.models, Path::new("r").join("models"));
        assert_eq!(p.config_file, Path::new("r").join("config.json"));
    }

    #[cfg(windows)]
    #[test]
    fn windows_default_is_under_local_app_data() {
        let p = StoragePaths::for_current_user().unwrap();
        let base = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap());
        assert_eq!(p.root, base.join("trimasel"));
        assert!(!p.mozc_profile.starts_with(base.join("Mozc")));
    }
}
