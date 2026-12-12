//! Font sourcing behind the `FontProvider` boundary (D8, design Section
//! 4.7).
//!
//! Windows v1 loads the system's Japanese UI fonts at runtime; nothing is
//! bundled. The provider only names files and family preferences, so a
//! Linux provider (for example one backed by Fontconfig) can replace it
//! without touching the layout or renderer.

use std::path::{Path, PathBuf};

/// A font file to load.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontFile {
    pub path: PathBuf,
}

/// Supplies font files and family preferences to the renderer.
pub trait FontProvider {
    /// Font files to load, in no particular order.
    fn files(&self) -> Vec<FontFile>;

    /// Family names in order of preference. The renderer uses the first one
    /// that is loaded and falls back through the rest for missing glyphs.
    fn families(&self) -> Vec<String>;
}

/// No fonts at all: the renderer draws shapes only. Used by deterministic
/// raster tests.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoFonts;

impl FontProvider for NoFonts {
    fn files(&self) -> Vec<FontFile> {
        Vec::new()
    }

    fn families(&self) -> Vec<String> {
        Vec::new()
    }
}

/// Explicit files and families (tests, portable setups, and the Linux
/// fallback below).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileFonts {
    pub files: Vec<PathBuf>,
    pub families: Vec<String>,
}

impl FontProvider for FileFonts {
    fn files(&self) -> Vec<FontFile> {
        self.files
            .iter()
            .filter(|p| p.is_file())
            .map(|p| FontFile { path: p.clone() })
            .collect()
    }

    fn families(&self) -> Vec<String> {
        self.families.clone()
    }
}

/// Font files known to carry the preferred Windows families, in order.
/// Bold-leaning faces come first because thin strokes shimmer in VR.
const WINDOWS_FILES: &[&str] = &[
    // Yu Gothic UI (Windows 8.1 and later).
    "YuGothB.ttc",
    "YuGothM.ttc",
    "YuGothR.ttc",
    // Meiryo / Meiryo UI.
    "meiryob.ttc",
    "meiryo.ttc",
    // Segoe UI for Latin text.
    "segoeuib.ttf",
    "seguisb.ttf",
    "segoeui.ttf",
    // Symbols such as arrows and triangles.
    "seguisym.ttf",
    // Last resort for kana and kanji.
    "msgothic.ttc",
];

const WINDOWS_FAMILIES: &[&str] = &[
    "Yu Gothic UI",
    "Meiryo UI",
    "Meiryo",
    "Segoe UI",
    "Segoe UI Symbol",
    "MS Gothic",
];

/// Font file extensions loaded from a per-user font folder.
fn is_font_file(p: &Path) -> bool {
    matches!(
        p.extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("ttf" | "ttc" | "otf" | "otc")
    )
}

/// Windows system fonts (D8): `%WINDIR%\Fonts` plus the per-user font
/// folder `%LOCALAPPDATA%\Microsoft\Windows\Fonts`, where fonts installed
/// "for this user only" live.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowsSystemFonts {
    pub system_dir: Option<PathBuf>,
    pub user_dir: Option<PathBuf>,
    /// Family to prefer over the defaults, from your settings.
    pub preferred_family: Option<String>,
}

impl WindowsSystemFonts {
    /// Folders from `%WINDIR%` and `%LOCALAPPDATA%`.
    pub fn from_env(preferred_family: Option<String>) -> Self {
        let windir = std::env::var_os("WINDIR").or_else(|| std::env::var_os("SystemRoot"));
        Self {
            system_dir: windir.map(|w| PathBuf::from(w).join("Fonts")),
            user_dir: std::env::var_os("LOCALAPPDATA").map(|l| {
                PathBuf::from(l)
                    .join("Microsoft")
                    .join("Windows")
                    .join("Fonts")
            }),
            preferred_family,
        }
    }
}

impl FontProvider for WindowsSystemFonts {
    fn files(&self) -> Vec<FontFile> {
        let mut out = Vec::new();
        if let Some(dir) = &self.system_dir {
            out.extend(
                WINDOWS_FILES
                    .iter()
                    .map(|f| dir.join(f))
                    .filter(|p| p.is_file())
                    .map(|path| FontFile { path }),
            );
        }
        if let Some(dir) = &self.user_dir
            && let Ok(entries) = std::fs::read_dir(dir)
        {
            let mut user: Vec<PathBuf> = entries
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.is_file() && is_font_file(p))
                .collect();
            user.sort();
            out.extend(user.into_iter().map(|path| FontFile { path }));
        }
        out
    }

    fn families(&self) -> Vec<String> {
        self.preferred_family
            .iter()
            .cloned()
            .chain(WINDOWS_FAMILIES.iter().map(|s| (*s).to_owned()))
            .collect()
    }
}

/// Interim Linux provider until a Fontconfig provider exists: well-known
/// Japanese font files under the usual folders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinuxKnownFonts {
    pub dirs: Vec<PathBuf>,
    pub preferred_family: Option<String>,
}

const LINUX_FILES: &[&str] = &[
    "noto-cjk/NotoSansCJK-Bold.ttc",
    "noto-cjk/NotoSansCJK-Medium.ttc",
    "noto-cjk/NotoSansCJK-Regular.ttc",
    "opentype/noto-cjk/NotoSansCJK-Bold.ttc",
    "opentype/noto-cjk/NotoSansCJK-Regular.ttc",
    "BIZUDPGothic-Bold.ttf",
    "BIZUDPGothic-Regular.ttf",
    "truetype/fonts-japanese-gothic.ttf",
];

const LINUX_FAMILIES: &[&str] = &["Noto Sans CJK JP", "BIZ UDPGothic", "IPAexGothic"];

impl LinuxKnownFonts {
    pub fn from_env(preferred_family: Option<String>) -> Self {
        let mut dirs = vec![
            PathBuf::from("/usr/share/fonts"),
            PathBuf::from("/usr/local/share/fonts"),
        ];
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(home).join(".local/share/fonts"));
        }
        Self {
            dirs,
            preferred_family,
        }
    }
}

impl FontProvider for LinuxKnownFonts {
    fn files(&self) -> Vec<FontFile> {
        self.dirs
            .iter()
            .flat_map(|d| LINUX_FILES.iter().map(move |f| d.join(f)))
            .filter(|p| p.is_file())
            .map(|path| FontFile { path })
            .collect()
    }

    fn families(&self) -> Vec<String> {
        self.preferred_family
            .iter()
            .cloned()
            .chain(LINUX_FAMILIES.iter().map(|s| (*s).to_owned()))
            .collect()
    }
}

/// The provider for the platform you run on.
pub fn system_fonts(preferred_family: Option<String>) -> Box<dyn FontProvider> {
    if cfg!(windows) {
        Box::new(WindowsSystemFonts::from_env(preferred_family))
    } else {
        Box::new(LinuxKnownFonts::from_env(preferred_family))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_provider_reads_both_folders() {
        let base = std::env::temp_dir().join(format!("trimasel-fonts-{}", std::process::id()));
        let sys = base.join("Fonts");
        let user = base.join("user");
        std::fs::create_dir_all(&sys).unwrap();
        std::fs::create_dir_all(&user).unwrap();
        std::fs::write(sys.join("meiryo.ttc"), b"x").unwrap();
        std::fs::write(sys.join("unrelated.ttf"), b"x").unwrap();
        std::fs::write(user.join("BIZUDPGothic-Bold.ttf"), b"x").unwrap();
        std::fs::write(user.join("notes.txt"), b"x").unwrap();
        let p = WindowsSystemFonts {
            system_dir: Some(sys.clone()),
            user_dir: Some(user.clone()),
            preferred_family: Some("BIZ UDPGothic".into()),
        };
        let files: Vec<PathBuf> = p.files().into_iter().map(|f| f.path).collect();
        assert_eq!(
            files,
            vec![sys.join("meiryo.ttc"), user.join("BIZUDPGothic-Bold.ttf")]
        );
        assert_eq!(p.families()[0], "BIZ UDPGothic");
        assert_eq!(p.families()[1], "Yu Gothic UI");
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn linux_fonts_skip_missing_files_and_keep_family_fallbacks() {
        let base =
            std::env::temp_dir().join(format!("trimasel-linux-fonts-{}", std::process::id()));
        let font = base.join("opentype/noto-cjk/NotoSansCJK-Regular.ttc");
        std::fs::create_dir_all(font.parent().unwrap()).unwrap();
        std::fs::write(&font, b"x").unwrap();
        std::fs::write(base.join("unrelated.ttf"), b"x").unwrap();
        let provider = LinuxKnownFonts {
            dirs: vec![base.join("missing"), base.clone()],
            preferred_family: Some("Preferred".into()),
        };
        assert_eq!(provider.files(), [FontFile { path: font }]);
        assert_eq!(provider.families()[..2], ["Preferred", "Noto Sans CJK JP"]);
        std::fs::remove_dir_all(base).unwrap();
    }
}
