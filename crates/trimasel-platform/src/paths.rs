//! TRIMASEL's logical storage roots (design Section 5.4).

#[cfg(windows)]
use std::ffi::OsStr;
use std::io;
use std::path::{Component, Path, PathBuf};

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

    #[cfg(windows)]
    fn from_local_app_data(base: &Path) -> io::Result<Self> {
        if !base.is_absolute() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "LOCALAPPDATA must be an absolute path",
            ));
        }
        Ok(Self::under(base.join("trimasel")))
    }

    /// Default layout for the current user: `%LOCALAPPDATA%\trimasel` on
    /// Windows, `$XDG_DATA_HOME/trimasel` (or `~/.local/share/trimasel`)
    /// elsewhere, with the config file under `$XDG_CONFIG_HOME/trimasel`.
    /// On Windows, `LOCALAPPDATA` must be an absolute path.
    pub fn for_current_user() -> io::Result<Self> {
        #[cfg(windows)]
        {
            let base = std::env::var_os("LOCALAPPDATA").ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotFound, "LOCALAPPDATA is not set")
            })?;
            Self::from_local_app_data(Path::new(&base))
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

fn has_parent_dir(path: &Path) -> bool {
    path.components().any(|c| {
        matches!(c, Component::ParentDir) || matches!(c, Component::Normal(s) if s == "..")
    })
}

/// Anchor shape `(has_prefix, has_root)`: distinguishes absolute (`C:\x`),
/// drive-relative (`C:x`), drive-root-relative (`\x`), and plain relative (`x`)
/// paths on Windows, and matches `is_absolute()` on Unix.
fn path_kind(path: &Path) -> (bool, bool) {
    let mut has_prefix = false;
    let mut has_root = false;
    for c in path.components() {
        match c {
            Component::Prefix(_) => has_prefix = true,
            Component::RootDir => has_root = true,
            _ => break,
        }
    }
    (has_prefix, has_root)
}

#[cfg(windows)]
fn has_opaque_prefix(path: &Path) -> bool {
    use std::path::Prefix;
    path.components().any(|c| {
        matches!(
            c,
            Component::Prefix(p) if matches!(p.kind(), Prefix::DeviceNS(_) | Prefix::Verbatim(_))
        )
    })
}

fn normalized_components(path: &Path) -> Vec<Component<'_>> {
    path.components()
        .filter(|c| !matches!(c, Component::CurDir))
        .collect()
}

#[cfg(windows)]
fn os_eq_ignore_case(a: &OsStr, b: &OsStr) -> bool {
    match (a.to_str(), b.to_str()) {
        (Some(x), Some(y)) => x.to_lowercase() == y.to_lowercase(),
        _ => a.eq_ignore_ascii_case(b),
    }
}

#[cfg(windows)]
fn component_eq(a: &Component<'_>, b: &Component<'_>) -> bool {
    use std::path::Prefix;
    match (a, b) {
        (Component::Normal(x), Component::Normal(y)) => os_eq_ignore_case(x, y),
        (Component::Prefix(x), Component::Prefix(y)) => match (x.kind(), y.kind()) {
            (
                Prefix::Disk(da) | Prefix::VerbatimDisk(da),
                Prefix::Disk(db) | Prefix::VerbatimDisk(db),
            ) => da.eq_ignore_ascii_case(&db),
            (
                Prefix::UNC(sa, sha) | Prefix::VerbatimUNC(sa, sha),
                Prefix::UNC(sb, shb) | Prefix::VerbatimUNC(sb, shb),
            ) => os_eq_ignore_case(sa, sb) && os_eq_ignore_case(sha, shb),
            _ => x == y,
        },
        _ => a == b,
    }
}

#[cfg(not(windows))]
fn component_eq(a: &Component<'_>, b: &Component<'_>) -> bool {
    a == b
}

fn path_starts_with(path: &Path, base: &Path) -> bool {
    let p = normalized_components(path);
    let b = normalized_components(base);
    p.len() >= b.len() && p.iter().zip(&b).all(|(x, y)| component_eq(x, y))
}

fn path_eq(a: &Path, b: &Path) -> bool {
    let ca = normalized_components(a);
    let cb = normalized_components(b);
    ca.len() == cb.len() && ca.iter().zip(&cb).all(|(x, y)| component_eq(x, y))
}

impl StoragePaths {
    /// Deletes all data TRIMASEL keeps for you: conversion learning and the
    /// user dictionary (`profile`), downloaded models (`models`), and
    /// settings. Intended for the explicit "remove my data" choice when you
    /// uninstall; an upgrade never calls it.
    ///
    /// Only folders named `trimasel` are deleted, paths containing `..` are
    /// refused, and the profile, overrides, and model paths must lie inside the
    /// root, so a desktop IME's data (`%LOCALAPPDATA%\Mozc`, `LocalLow\Mozc`)
    /// is never touched. Stop the conversion server first: Windows cannot
    /// delete files that are open. Returns the folders that existed and were
    /// deleted.
    pub fn remove_user_data(&self) -> io::Result<Vec<PathBuf>> {
        let refuse = |what: &str, path: &Path| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("refusing to delete {what} {}", path.display()),
            )
        };
        for path in [
            &self.root,
            &self.mozc_profile,
            &self.overrides_file,
            &self.models,
            &self.config_file,
        ] {
            if has_parent_dir(path) {
                return Err(refuse("a path containing `..`:", path));
            }
            #[cfg(windows)]
            if has_opaque_prefix(path) {
                return Err(refuse("a path with an unsupported Windows prefix:", path));
            }
        }
        for inner in [&self.mozc_profile, &self.overrides_file, &self.models] {
            if !path_starts_with(inner, &self.root) || path_eq(inner, &self.root) {
                return Err(refuse("a path outside TRIMASEL's root:", inner));
            }
        }
        let Some(config_dir) = self
            .config_file
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
        else {
            return Err(refuse("a config path without a folder:", &self.config_file));
        };
        if path_kind(config_dir) != path_kind(&self.root) {
            return Err(refuse(
                "a config folder whose path kind differs from TRIMASEL's root:",
                config_dir,
            ));
        }
        if !path_eq(config_dir, &self.root) && path_starts_with(&self.root, config_dir) {
            return Err(refuse("a parent folder of TRIMASEL's root:", config_dir));
        }
        let mut folders = vec![self.root.as_path()];
        if !path_starts_with(config_dir, &self.root) {
            folders.push(config_dir);
        }
        for folder in &folders {
            let named_trimasel = folder
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case("trimasel"));
            if !named_trimasel {
                return Err(refuse("a folder not named trimasel:", folder));
            }
        }
        let mut removed = Vec::new();
        for folder in folders {
            match std::fs::remove_dir_all(folder) {
                Ok(()) => removed.push(folder.to_path_buf()),
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
        }
        Ok(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "trimasel-platform-test-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn remove_user_data_deletes_only_the_trimasel_folder() {
        let base = scratch("remove");
        let paths = StoragePaths::under(base.join("trimasel"));
        std::fs::create_dir_all(&paths.mozc_profile).unwrap();
        std::fs::create_dir_all(&paths.models).unwrap();
        std::fs::write(paths.mozc_profile.join("user_history.db"), b"x").unwrap();
        std::fs::write(paths.models.join("model.gguf"), b"x").unwrap();
        std::fs::write(&paths.config_file, b"{}").unwrap();
        // A desktop IME's profile next to TRIMASEL's folder.
        std::fs::create_dir_all(base.join("Mozc")).unwrap();
        std::fs::write(base.join("Mozc").join("config1.db"), b"x").unwrap();

        let removed = paths.remove_user_data().unwrap();
        assert_eq!(removed, vec![paths.root.clone()]);
        assert!(!paths.root.exists());
        assert!(base.join("Mozc").join("config1.db").is_file());
        // Nothing left to delete is not an error.
        assert_eq!(paths.remove_user_data().unwrap(), Vec::<PathBuf>::new());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn remove_user_data_refuses_unexpected_roots() {
        let base = scratch("refuse");
        std::fs::write(base.join("keep.txt"), b"x").unwrap();
        let err = StoragePaths::under(&base).remove_user_data().unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);

        let mut paths = StoragePaths::under(base.join("trimasel"));
        paths.models = base.join("elsewhere");
        let err = paths.remove_user_data().unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert!(base.join("keep.txt").is_file());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn remove_user_data_refuses_parent_traversal_and_unchecked_paths() {
        let base = scratch("traversal");
        let root = base.join("trimasel");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("keep.txt"), b"x").unwrap();
        let mozc = base.join("Mozc");
        std::fs::create_dir_all(&mozc).unwrap();
        std::fs::write(mozc.join("config1.db"), b"x").unwrap();

        // `..` in models, mozc_profile, overrides_file, config_file, or root.
        let mut cases: Vec<(&str, StoragePaths)> = Vec::new();
        let mut p = StoragePaths::under(&root);
        p.models = root.join("..").join("Mozc");
        cases.push(("models parent traversal", p));

        let mut p = StoragePaths::under(&root);
        p.mozc_profile = root.join("..").join("Mozc");
        cases.push(("mozc_profile parent traversal", p));

        let mut p = StoragePaths::under(&root);
        p.overrides_file = base.join("elsewhere").join("overrides.json");
        cases.push(("overrides_file outside root", p));

        let mut p = StoragePaths::under(&root);
        p.overrides_file = root.join("..").join("elsewhere").join("overrides.json");
        cases.push(("overrides_file parent traversal", p));

        let mut p = StoragePaths::under(&root);
        p.config_file = root.join("..").join("elsewhere").join("config.json");
        cases.push(("config_file parent traversal", p));

        let other = base.join("other");
        std::fs::create_dir_all(&other).unwrap();
        cases.push((
            "root parent traversal",
            StoragePaths::under(other.join("..").join("trimasel")),
        ));

        let mut p = StoragePaths::under(&root);
        p.overrides_file = root.clone();
        cases.push(("overrides_file equals root", p));

        let mut p = StoragePaths::under(&root);
        p.config_file = PathBuf::new();
        cases.push(("empty config_file", p));

        let mut p = StoragePaths::under(&root);
        p.config_file = PathBuf::from("config.json");
        cases.push(("bare config_file without folder", p));

        let mut p = StoragePaths::under(&root);
        p.config_file = PathBuf::from("trimasel").join("config.json");
        cases.push(("relative config_dir with absolute root", p));

        let mut p = StoragePaths::under(Path::new("trimasel").join("sub").join("trimasel"));
        p.config_file = Path::new(".").join("trimasel").join("config.json");
        cases.push(("leading CurDir ancestor config_dir", p));

        let mut p =
            StoragePaths::under(Path::new(".").join("trimasel").join("sub").join("trimasel"));
        p.config_file = Path::new("trimasel").join("config.json");
        cases.push(("leading CurDir on root with ancestor config_dir", p));

        let nested_root = base.join("trimasel").join("sub").join("trimasel");
        std::fs::create_dir_all(&nested_root).unwrap();
        let mut p = StoragePaths::under(&nested_root);
        p.config_file = base.join("trimasel").join("config.json");
        cases.push(("config_dir is ancestor of root", p));

        let double_root = base.join("trimasel").join("trimasel");
        std::fs::create_dir_all(&double_root).unwrap();
        let mut p = StoragePaths::under(&double_root);
        p.config_file = double_root.clone();
        cases.push(("config_file equals double trimasel root", p));

        for (label, paths) in cases {
            let Err(err) = paths.remove_user_data() else {
                panic!("expected refusal for {label}");
            };
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "{label}");
            assert!(root.join("keep.txt").is_file(), "{label}");
            assert!(mozc.join("config1.db").is_file(), "{label}");
        }
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn remove_user_data_includes_a_separate_config_folder() {
        let base = scratch("xdg");
        let mut paths = StoragePaths::under(base.join("data").join("trimasel"));
        paths.config_file = base.join("config").join("trimasel").join("config.json");
        std::fs::create_dir_all(&paths.models).unwrap();
        std::fs::create_dir_all(paths.config_file.parent().unwrap()).unwrap();
        std::fs::write(&paths.config_file, b"{}").unwrap();
        let removed = paths.remove_user_data().unwrap();
        assert_eq!(removed.len(), 2);
        assert!(!paths.config_file.exists());
        assert!(base.join("config").is_dir());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn remove_user_data_deduplicates_curdir_equivalent_config_dir() {
        let rel = PathBuf::from(format!(
            "trimasel-nonexistent-curdir-{}",
            std::process::id()
        ));
        let root_plain = rel.join("trimasel");
        let root_curdir = Path::new(".").join(&root_plain);
        assert!(!root_plain.exists());

        // Leading CurDir on root with config_file in a non-trimasel subfolder
        // under the same plain relative path: deduplication must recognize
        // config_dir as inside root instead of pushing `sub` to `folders`.
        let mut paths = StoragePaths::under(&root_curdir);
        paths.config_file = root_plain.join("sub").join("config.json");
        assert_eq!(paths.remove_user_data().unwrap(), Vec::<PathBuf>::new());

        // Plain relative root with leading CurDir on config_file in `sub`.
        let mut paths = StoragePaths::under(&root_plain);
        paths.config_file = root_curdir.join("sub").join("config.json");
        assert_eq!(paths.remove_user_data().unwrap(), Vec::<PathBuf>::new());

        // Direct path_kind check on relative vs absolute paths.
        assert_eq!(path_kind(&root_curdir), path_kind(&root_plain));
        assert_ne!(path_kind(&root_plain), path_kind(&std::env::temp_dir()));
    }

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
    fn windows_default_rejects_paths_relative_to_the_working_directory() {
        for base in ["", "data", r"C:data", r"\data"] {
            let err = StoragePaths::from_local_app_data(Path::new(base)).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "{base:?}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_remove_user_data_refuses_case_verbatim_and_root_relative_bypasses() {
        let root = PathBuf::from(r"C:\Users\tester\trimasel\sub\trimasel");
        let cases: [(&str, StoragePaths); 4] = [
            ("case-mismatched ancestor config_dir", {
                let mut p = StoragePaths::under(&root);
                p.config_file = PathBuf::from(r"C:\users\tester\TRIMASEL\config.json");
                p
            }),
            ("verbatim ancestor config_dir", {
                let mut p = StoragePaths::under(&root);
                p.config_file = PathBuf::from(r"\\?\C:\Users\tester\trimasel\config.json");
                p
            }),
            ("drive-root-relative config_dir", {
                let mut p = StoragePaths::under(&root);
                p.config_file = PathBuf::from(r"\Users\tester\trimasel\config.json");
                p
            }),
            ("verbatim parent traversal", {
                let mut p = StoragePaths::under(r"\\?\C:\Users\tester\trimasel");
                p.models = PathBuf::from(r"\\?\C:\Users\tester\trimasel\..\Mozc");
                p
            }),
        ];
        for (label, paths) in cases {
            let Err(err) = paths.remove_user_data() else {
                panic!("expected refusal for {label}");
            };
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "{label}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_remove_user_data_refuses_mixed_relative_kinds_and_opaque_prefixes() {
        let cases: [(&str, StoragePaths); 7] = [
            ("drive-relative root with plain-relative config_dir", {
                let mut p = StoragePaths::under(r"C:trimasel\sub\trimasel");
                p.config_file = PathBuf::from(r"trimasel\config.json");
                p
            }),
            ("drive-relative root with root-relative config_dir", {
                let mut p = StoragePaths::under(r"C:trimasel\sub\trimasel");
                p.config_file = PathBuf::from(r"\trimasel\config.json");
                p
            }),
            ("root-relative root with plain-relative config_dir", {
                let mut p = StoragePaths::under(r"\trimasel\sub\trimasel");
                p.config_file = PathBuf::from(r"trimasel\config.json");
                p
            }),
            ("DeviceNS config_dir", {
                let mut p = StoragePaths::under(r"C:\Users\tester\trimasel\sub\trimasel");
                p.config_file = PathBuf::from(r"\\.\C:\Users\tester\trimasel\config.json");
                p
            }),
            ("DeviceNS root", {
                StoragePaths::under(r"\\.\C:\Users\tester\trimasel")
            }),
            ("opaque Verbatim volume config_dir", {
                let mut p = StoragePaths::under(r"C:\Users\tester\trimasel\sub\trimasel");
                p.config_file = PathBuf::from(
                    r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdef}\Users\tester\trimasel\config.json",
                );
                p
            }),
            ("opaque Verbatim volume root", {
                StoragePaths::under(
                    r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdef}\Users\tester\trimasel",
                )
            }),
        ];
        for (label, paths) in cases {
            let Err(err) = paths.remove_user_data() else {
                panic!("expected refusal for {label}");
            };
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "{label}");
        }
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
