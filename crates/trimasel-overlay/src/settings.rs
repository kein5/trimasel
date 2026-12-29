//! Overlay settings in `config.json` (design Section 5.4), written
//! atomically so a crash never leaves a half-written file.

use std::fmt;
use std::fs::File;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use trimasel_conversion::{HistoryMode, ZenzSettings};
use trimasel_vr::Hand;

/// Where the keyboard stays (design Section 3.2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlacementMode {
    /// Fixed in the play space in front of you (default).
    #[default]
    Playspace,
    /// Follows your head's heading smoothly.
    Head,
    /// Attached above one controller.
    Controller,
}

impl PlacementMode {
    pub(crate) fn clamp_width(self, width_m: f32) -> f32 {
        match self {
            Self::Controller => width_m.clamp(0.2, 0.8),
            Self::Playspace | Self::Head => width_m.clamp(0.3, 1.5),
        }
    }

    /// The next mode for the placement button.
    pub fn next(self) -> Self {
        match self {
            Self::Playspace => Self::Head,
            Self::Head => Self::Controller,
            Self::Controller => Self::Playspace,
        }
    }
}

/// A hand in the settings file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HandSetting {
    #[default]
    Left,
    Right,
}

impl From<HandSetting> for Hand {
    fn from(h: HandSetting) -> Self {
        match h {
            HandSetting::Left => Hand::Left,
            HandSetting::Right => Hand::Right,
        }
    }
}

/// On-screen language.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiLanguage {
    #[default]
    Japanese,
    English,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlacementSettings {
    pub mode: PlacementMode,
    /// Distance from your eyes in meters (0.65 to 0.85 recommended).
    pub distance_m: f32,
    /// Angle below eye level in degrees (15 to 25 recommended).
    pub below_eye_deg: f32,
    /// Keyboard width in meters.
    pub width_m: f32,
    /// Horizontal curvature (fraction of a full cylinder, 0 is flat).
    pub curvature: f32,
    /// Time constant of head-follow smoothing in seconds.
    pub follow_time_s: f32,
    /// Controller the keyboard attaches to in controller mode, and where
    /// the reopen button sits while the keyboard is closed.
    pub anchor_hand: HandSetting,
    /// Keyboard width in controller mode.
    pub anchored_width_m: f32,
}

impl Default for PlacementSettings {
    fn default() -> Self {
        Self {
            mode: PlacementMode::Playspace,
            distance_m: 0.75,
            below_eye_deg: 20.0,
            width_m: 0.62,
            curvature: 0.10,
            follow_time_s: 0.25,
            anchor_hand: HandSetting::Left,
            anchored_width_m: 0.36,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LaserSettings {
    /// Trigger pull that presses a key (0 to 1).
    pub press_threshold: f32,
    /// Trigger pull below which a press is released.
    pub release_threshold: f32,
    /// A held key is cancelled when the laser moves farther than this
    /// fraction of the key size outside the key (design Section 3.3).
    pub cancel_margin: f32,
    /// Extra pixels around the hovered element before hover moves on.
    pub hover_margin_px: f32,
    /// One Euro Filter smoothing of the laser point.
    pub smoothing: bool,
    pub smoothing_min_cutoff_hz: f32,
    pub smoothing_beta: f32,
    /// Tilts the laser up (positive) or down relative to the controller.
    pub ray_pitch_deg: f32,
    /// Pulling the trigger while pointing away from the keyboard closes it.
    /// Off by default so fast aiming never closes the keyboard by mistake.
    pub dismiss_on_outside_click: bool,
}

impl Default for LaserSettings {
    fn default() -> Self {
        Self {
            press_threshold: 0.70,
            release_threshold: 0.40,
            cancel_margin: 0.40,
            hover_margin_px: 12.0,
            smoothing: true,
            smoothing_min_cutoff_hz: 2.0,
            smoothing_beta: 0.01,
            ray_pitch_deg: 0.0,
            dismiss_on_outside_click: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RepeatSettings {
    pub delay_ms: u32,
    pub interval_ms: u32,
}

impl Default for RepeatSettings {
    fn default() -> Self {
        Self {
            delay_ms: 400,
            interval_ms: 70,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HapticSettings {
    pub enabled: bool,
    pub hover_us: u32,
    pub hover_amplitude: f32,
    pub press_us: u32,
    pub press_amplitude: f32,
}

impl Default for HapticSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            hover_us: 300,
            hover_amplitude: 0.15,
            press_us: 1500,
            press_amplitude: 0.5,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "HistoryMode", rename_all = "snake_case")]
enum SavedHistory {
    Learn,
    ReadOnly,
    Off,
}

/// User choices, independent of whether a model was verified at startup.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConversionPreferences {
    /// Unset preserves automatic activation on first model installation.
    pub zenz: Option<bool>,
    pub live_conversion: bool,
    pub feedback_learning: bool,
    /// Unset leaves the server's delay untouched.
    pub delay_ms: Option<u32>,
    #[serde(with = "SavedHistory")]
    pub history: HistoryMode,
}

impl ConversionPreferences {
    pub fn effective(self, verified_model: bool) -> ZenzSettings {
        ZenzSettings {
            enabled: verified_model && self.zenz.unwrap_or(true),
            live_conversion: self.live_conversion,
            feedback_learning: self.feedback_learning,
            debounce: self
                .delay_ms
                .map(|ms| std::time::Duration::from_millis(ms.min(5000).into())),
            history: self.history,
        }
    }
}

/// Only the history choice of `config.json`. Unlike a [`Value`], it does not
/// read when the choice is there twice.
#[derive(Default, Deserialize)]
#[serde(default)]
struct HistoryChoice {
    conversion: HistorySection,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct HistorySection {
    #[serde(with = "SavedHistory")]
    history: HistoryMode,
}

/// Everything stored in `config.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// File format version.
    pub version: u32,
    pub placement: PlacementSettings,
    pub laser: LaserSettings,
    pub key_repeat: RepeatSettings,
    pub haptics: HapticSettings,
    pub language: UiLanguage,
    pub conversion: ConversionPreferences,
    /// Font family to prefer over the defaults (for example a font you
    /// installed for your user only).
    pub font_family: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: Self::VERSION,
            placement: PlacementSettings::default(),
            laser: LaserSettings::default(),
            key_repeat: RepeatSettings::default(),
            haptics: HapticSettings::default(),
            language: UiLanguage::default(),
            conversion: ConversionPreferences::default(),
            font_family: None,
        }
    }
}

/// Errors while reading the settings file.
#[derive(Debug)]
pub enum SettingsError {
    Io(io::Error),
    /// The file is not valid JSON, one of its values cannot be used, or
    /// saving would drop something this version does not know.
    Parse {
        /// The first mistake in the file.
        error: Option<serde_json::Error>,
        /// What this version does not know: misspelled names, or settings of
        /// a newer version.
        unknown: Vec<String>,
        /// Every value that can be used, and defaults for the rest (a history
        /// choice that cannot be used counts as "off").
        usable: Box<Settings>,
    },
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "cannot read settings: {e}"),
            Self::Parse { error, unknown, .. } => {
                if let Some(error) = error {
                    write!(f, "settings file is not valid: {error}")?;
                }
                if !unknown.is_empty() {
                    let separator = if error.is_some() { "; " } else { "" };
                    let unknown = unknown.join(", ");
                    write!(
                        f,
                        "{separator}settings file has parts this version does not know: {unknown}"
                    )?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for SettingsError {}

impl SettingsError {
    /// The settings to run with: what could be read, and defaults for the
    /// rest. A history choice that could not be read counts as "off".
    pub fn into_usable(self) -> Settings {
        match self {
            Self::Io(_) => {
                let mut settings = Settings::default();
                settings.conversion.history = HistoryMode::Off;
                settings
            }
            Self::Parse { usable, .. } => *usable,
        }
    }
}

fn finite_or(v: f32, default: f32) -> f32 {
    if v.is_finite() { v } else { default }
}

impl Settings {
    pub const VERSION: u32 = 1;

    /// Clamps every value into a range that keeps the keyboard usable, so
    /// a hand-edited file cannot place it out of reach.
    pub fn sanitized(mut self) -> Self {
        let d = Self::default();
        self.conversion.delay_ms = self.conversion.delay_ms.map(|ms| ms.min(5000));
        let p = &mut self.placement;
        p.distance_m = finite_or(p.distance_m, d.placement.distance_m).clamp(0.3, 2.0);
        p.below_eye_deg = finite_or(p.below_eye_deg, d.placement.below_eye_deg).clamp(-10.0, 60.0);
        p.width_m = PlacementMode::Playspace.clamp_width(finite_or(p.width_m, d.placement.width_m));
        p.curvature = finite_or(p.curvature, d.placement.curvature).clamp(0.0, 0.5);
        p.follow_time_s = finite_or(p.follow_time_s, d.placement.follow_time_s).clamp(0.0, 3.0);
        p.anchored_width_m = PlacementMode::Controller
            .clamp_width(finite_or(p.anchored_width_m, d.placement.anchored_width_m));
        let l = &mut self.laser;
        l.press_threshold = finite_or(l.press_threshold, d.laser.press_threshold).clamp(0.2, 1.0);
        l.release_threshold = finite_or(l.release_threshold, d.laser.release_threshold)
            .clamp(0.05, l.press_threshold - 0.05);
        l.cancel_margin = finite_or(l.cancel_margin, d.laser.cancel_margin).clamp(0.0, 2.0);
        l.hover_margin_px = finite_or(l.hover_margin_px, d.laser.hover_margin_px).clamp(0.0, 60.0);
        l.smoothing_min_cutoff_hz =
            finite_or(l.smoothing_min_cutoff_hz, d.laser.smoothing_min_cutoff_hz).clamp(0.05, 30.0);
        l.smoothing_beta = finite_or(l.smoothing_beta, d.laser.smoothing_beta).clamp(0.0, 1.0);
        l.ray_pitch_deg = finite_or(l.ray_pitch_deg, 0.0).clamp(-90.0, 90.0);
        let r = &mut self.key_repeat;
        r.delay_ms = r.delay_ms.clamp(100, 2000);
        r.interval_ms = r.interval_ms.clamp(20, 1000);
        let h = &mut self.haptics;
        h.hover_us = h.hover_us.min(3999);
        h.press_us = h.press_us.min(3999);
        h.hover_amplitude = finite_or(h.hover_amplitude, 0.0).clamp(0.0, 1.0);
        h.press_amplitude = finite_or(h.press_amplitude, 0.0).clamp(0.0, 1.0);
        self.version = Self::VERSION;
        self
    }

    /// Parses settings JSON. Unknown fields are ignored and missing fields
    /// take their defaults, so older and newer files both load.
    pub fn from_json(text: &str) -> Result<Self, SettingsError> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        serde_json::from_str::<Self>(text)
            .map(Self::sanitized)
            .map_err(|error| SettingsError::Parse {
                error: Some(error),
                unknown: Vec::new(),
                usable: Box::new(Self::usable_values(text)),
            })
    }

    /// Reads `text` without the values that do not fit their fields, such as
    /// a misspelled mode. Text that is not JSON gives the defaults. The
    /// history is off unless `text` clearly leaves it on.
    fn usable_values(text: &str) -> Self {
        let mut settings = match serde_json::from_str(text) {
            Ok(Value::Object(mut file)) => {
                file.retain(|name, value| {
                    let fits = |value: &Value| Self::deserialize(json!({ name: value })).is_ok();
                    if !fits(value)
                        && let Value::Object(section) = value
                    {
                        section.retain(|field, value| fits(&json!({ field: value })));
                    }
                    fits(value)
                });
                Self::deserialize(Value::Object(file)).unwrap_or_default()
            }
            _ => Self::default(),
        };
        settings.conversion.history = serde_json::from_str::<HistoryChoice>(text)
            .map_or(HistoryMode::Off, |file| file.conversion.history);
        settings.sanitized()
    }

    /// What saving would drop from `text`: quoted names (`"name"` or
    /// `"section.name"`) and a newer file version.
    fn unknown_parts(text: &str) -> serde_json::Result<Vec<String>> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let Value::Object(file) = serde_json::from_str(text)? else {
            return Ok(Vec::new());
        };
        let known = json!(Self::default());
        let mut unknown = Vec::new();
        for (name, value) in &file {
            match (known.get(name), value) {
                (None, _) => unknown.push(format!("{name:?}")),
                (Some(Value::Object(known)), Value::Object(section)) => unknown.extend(
                    section
                        .keys()
                        .filter(|field| !known.contains_key(*field))
                        .map(|field| format!("{:?}", format!("{name}.{field}"))),
                ),
                _ => {}
            }
        }
        if let Some(version) = file.get("version").and_then(Value::as_u64)
            && version > u64::from(Self::VERSION)
        {
            unknown.push(format!("file version {version}"));
        }
        Ok(unknown)
    }

    /// Reads the settings file; a missing file gives the defaults. A file
    /// that this version understands only in part is an error, which still
    /// carries the settings to use.
    pub fn load(path: &Path) -> Result<Self, SettingsError> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(SettingsError::Io(e)),
        };
        let (error, usable) = match Self::from_json(&text) {
            Ok(settings) => (None, Box::new(settings)),
            Err(SettingsError::Parse { error, usable, .. }) => (error, usable),
            Err(e) => return Err(e),
        };
        let (error, unknown) = match Self::unknown_parts(&text) {
            Ok(unknown) => (error, unknown),
            // `from_json` skips the values of unknown fields without
            // checking them, so the mistake may show up only here.
            Err(e) => (error.or(Some(e)), Vec::new()),
        };
        if error.is_none() && unknown.is_empty() {
            return Ok(*usable);
        }
        Err(SettingsError::Parse {
            error,
            unknown,
            usable,
        })
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(&self.clone().sanitized()).expect("settings serialize to JSON")
    }

    /// Writes the file atomically: a temporary file in the same folder is
    /// written and flushed to disk, then renamed over `config.json`. Readers
    /// see either the old or the new file, never a partial one.
    pub fn save_atomic(&self, path: &Path) -> io::Result<()> {
        write_atomic(path, (self.to_json() + "\n").as_bytes(), || true).map(|_| ())
    }
}

/// Recheck a user-edited source after flushing the temporary file, immediately
/// before replacement. A rejected change removes only the temporary file.
pub(super) fn write_atomic(
    path: &Path,
    contents: &[u8],
    still_current: impl FnOnce() -> bool,
) -> io::Result<bool> {
    let dir = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("config.json");
    let prefix = format!(".{name}.{}", std::process::id());
    let (tmp, mut f) = create_unique(|n| dir.join(format!("{prefix}{n}.tmp")))?;
    let result = (|| {
        f.write_all(contents)?;
        f.sync_all()?;
        drop(f);
        if !still_current() {
            return Ok(false);
        }
        std::fs::rename(&tmp, path)?;
        Ok(true)
    })();
    if !matches!(result, Ok(true)) {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Creates the first of the files `name("")`, `name(".1")`, `name(".2")`,
/// and so on that does not exist yet.
fn create_unique(name: impl Fn(&str) -> PathBuf) -> io::Result<(PathBuf, File)> {
    let mut path = name("");
    let mut suffix = 0;
    loop {
        match File::create_new(&path) {
            Ok(file) => return Ok((path, file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && suffix < 32 => {
                suffix += 1;
                path = name(&format!(".{suffix}"));
            }
            Err(e) => return Err(e),
        }
    }
}

/// Copies the file at `path` to a new `config.backup.json` next to it. A
/// missing file needs no copy.
fn keep_copy(path: &Path) -> io::Result<()> {
    let contents = match std::fs::read(path) {
        Ok(contents) => contents,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let (copy, mut f) = create_unique(|n| path.with_extension(format!("backup{n}.json")))?;
    let result = f.write_all(&contents).and_then(|()| f.sync_all());
    drop(f);
    if result.is_err() {
        let _ = std::fs::remove_file(&copy);
    }
    result
}

/// The settings file of one run. It remembers whether the run has read the
/// file, so a save never destroys contents that nobody has seen.
#[derive(Clone, Debug)]
pub struct SettingsFile {
    path: PathBuf,
    /// The file was read in full, was missing, or has been copied.
    replaceable: bool,
}

impl SettingsFile {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            replaceable: false,
        }
    }

    /// Reads the file; a missing file gives the defaults.
    pub fn load(&mut self) -> Result<Settings, SettingsError> {
        let loaded = Settings::load(&self.path);
        self.replaceable = loaded.is_ok();
        loaded
    }

    /// Writes the file atomically. A file that this run could not read in
    /// full is first copied to `config.backup.json`; if that fails, nothing
    /// is saved.
    pub fn save(&mut self, settings: &Settings) -> io::Result<()> {
        if !self.replaceable {
            keep_copy(&self.path)?;
            self.replaceable = true;
        }
        settings.save_atomic(&self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let d =
            std::env::temp_dir().join(format!("trimasel-settings-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn missing_file_gives_defaults() {
        let d = temp_dir("missing");
        assert_eq!(
            Settings::load(&d.join("config.json")).unwrap(),
            Settings::default()
        );
    }

    #[test]
    fn a_late_edit_cancels_the_replacement_and_removes_the_temporary_file() {
        let dir = temp_dir("late-edit");
        let path = dir.join("phrases.txt");
        let replaced = write_atomic(&path, b"proposal", || {
            std::fs::write(&path, b"edited elsewhere").unwrap();
            false
        })
        .unwrap();
        assert!(!replaced);
        assert_eq!(std::fs::read(&path).unwrap(), b"edited elsewhere");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn save_then_load_round_trips_and_leaves_no_temp_file() {
        let d = temp_dir("roundtrip");
        let path = d.join("config.json");
        let mut s = Settings::default();
        s.placement.mode = PlacementMode::Head;
        s.laser.dismiss_on_outside_click = true;
        s.font_family = Some("BIZ UDPGothic".into());
        s.save_atomic(&path).unwrap();
        s.placement.mode = PlacementMode::Controller;
        s.save_atomic(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), s);
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(!saved.starts_with('\u{feff}'));
        std::fs::write(&path, format!("\u{feff}{saved}")).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), s);
        let names: Vec<_> = std::fs::read_dir(&d)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, vec!["config.json".to_owned()]);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn saving_preserves_an_existing_temporary_file() {
        let d = temp_dir("occupied");
        std::fs::create_dir_all(&d).unwrap();
        let path = d.join("config.json");
        let occupied = d.join(format!(".config.json.{}.tmp", std::process::id()));
        std::fs::write(&occupied, b"other writer").unwrap();

        let settings = Settings::default();
        std::fs::create_dir(&path).unwrap();
        assert!(settings.save_atomic(&path).is_err());
        assert_eq!(std::fs::read(&occupied).unwrap(), b"other writer");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 2);
        std::fs::remove_dir(&path).unwrap();

        settings.save_atomic(&path).unwrap();

        assert_eq!(Settings::load(&path).unwrap(), settings);
        assert_eq!(std::fs::read(&occupied).unwrap(), b"other writer");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 2);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn saving_copies_an_unreadable_file_without_touching_earlier_copies() {
        let d = temp_dir("unread");
        std::fs::create_dir_all(&d).unwrap();
        let path = d.join("config.json");
        // The font name is Shift-JIS, as an editor set to ANSI saves it.
        let edited = b"{ \"font_family\": \"\x83\x81\x83C\x83\x8a\x83I\" }";
        std::fs::write(&path, edited).unwrap();
        std::fs::write(d.join("config.backup.json"), b"earlier copy").unwrap();

        let mut file = SettingsFile::new(&path);
        let error = file.load().unwrap_err();
        assert!(matches!(error, SettingsError::Io(_)));
        let settings = error.into_usable();
        let mut expected = Settings::default();
        expected.conversion.history = HistoryMode::Off;
        assert_eq!(settings, expected);
        file.save(&settings).unwrap();
        file.save(&settings).unwrap();

        assert_eq!(Settings::load(&path).unwrap(), settings);
        let read = |name: &str| std::fs::read(d.join(name)).unwrap();
        assert_eq!(read("config.backup.json"), b"earlier copy");
        assert_eq!(read("config.backup.1.json"), edited);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 3);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_value_that_cannot_be_used_leaves_the_others_in_effect() {
        let d = temp_dir("typo");
        std::fs::create_dir_all(&d).unwrap();
        let path = d.join("config.json");
        let edited = r#"{
            "language": "en",
            "placement": { "mode": "controler", "distance_m": 0.9 },
            "laser": 3,
            "haptics": { "hover_us": -1, "enabled": false },
            "conversion": { "delay_ms": 9000, "history": "off" },
            "future_field": 1
        }"#;
        std::fs::write(&path, edited).unwrap();

        let mut file = SettingsFile::new(&path);
        let settings = file.load().unwrap_err().into_usable();
        let mut expected = Settings::default();
        expected.placement.distance_m = 0.9;
        expected.haptics.enabled = false;
        expected.conversion.delay_ms = Some(5000);
        expected.conversion.history = HistoryMode::Off;
        assert_eq!(settings, expected);

        file.save(&settings).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), expected);
        let copy = std::fs::read_to_string(d.join("config.backup.json")).unwrap();
        assert_eq!(copy, edited);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_history_choice_that_cannot_be_read_counts_as_off() {
        let history = |text: &str| {
            Settings::from_json(text)
                .unwrap_or_else(SettingsError::into_usable)
                .conversion
                .history
        };
        for unreadable in [
            r#"{ "conversion": { "history": "of" } }"#,
            r#"{ "conversion": { "history": "Off", "delay_ms": 300 } }"#,
            r#"{ "conversion": { "history": false } }"#,
            r#"{ "conversion": { "history": null } }"#,
            r#"{ "conversion": "off" }"#,
            r#"{ "conversion": { "history": "off", "history": "learn" } }"#,
            r#"{ "conversion": { "history": "off" }, "conversion": {} }"#,
            r#"{ "conversion": { "history": "off" } "language": "english" }"#,
        ] {
            assert_eq!(history(unreadable), HistoryMode::Off, "{unreadable}");
        }
        // The mistake is somewhere else, or nothing was chosen.
        for (text, expected) in [
            (
                r#"{ "conversion": { "delay_ms": "slow" } }"#,
                HistoryMode::Learn,
            ),
            (
                r#"{ "placement": { "mode": "controler" } }"#,
                HistoryMode::Learn,
            ),
            (
                r#"{ "placement": 3, "placement": {}, "conversion": {} }"#,
                HistoryMode::Learn,
            ),
            // A number too large for any setting.
            (
                r#"{ "laser": { "cancel_margin": 1e999 }, "conversion": { "history": "learn" } }"#,
                HistoryMode::Learn,
            ),
            (
                r#"{ "conversion": { "delay_ms": "slow", "history": "read_only" } }"#,
                HistoryMode::ReadOnly,
            ),
            (
                r#"{ "conversion": { "delay_ms": "slow", "history": "learn" } }"#,
                HistoryMode::Learn,
            ),
            ("{}", HistoryMode::Learn),
        ] {
            assert_eq!(history(text), expected, "{text}");
        }

        let typo = r#"{ "conversion": { "history": "of", "delay_ms": 300 } }"#;
        let mut expected = Settings::default();
        expected.conversion.delay_ms = Some(300);
        expected.conversion.history = HistoryMode::Off;
        let settings = Settings::from_json(typo).unwrap_err().into_usable();
        assert_eq!(settings, expected);
    }

    #[test]
    fn saving_copies_a_file_with_parts_that_would_be_lost() {
        let cases: [(&str, &[&str]); 5] = [
            (
                r#""font_familly": "Meiryo", "theme": "dark""#,
                &[r#""font_familly", "theme""#],
            ),
            (r#""laser": { "smooth": false }"#, &[r#""laser.smooth""#]),
            (r#""version": 2"#, &["file version 2"]),
            // The language is wrong as well.
            (
                r#""font_familly": "Meiryo", "language": "en""#,
                &["`en`", r#""font_familly""#],
            ),
            // Half of an emoji: only reading the unknown value finds it.
            (r#""note": "\ud83d""#, &["not valid"]),
        ];
        for (i, (entries, reported)) in cases.into_iter().enumerate() {
            let d = temp_dir(&format!("lost-{i}"));
            std::fs::create_dir_all(&d).unwrap();
            let path = d.join("config.json");
            let edited = format!(
                "\u{feff}{{ \"placement\": {{ \"mode\": \"head\", \"distance_m\": 0.9 }}, {entries} }}"
            );
            std::fs::write(&path, &edited).unwrap();

            let mut file = SettingsFile::new(&path);
            let (message, settings) = match file.load() {
                Ok(settings) => (String::new(), settings),
                Err(error) => (error.to_string(), error.into_usable()),
            };
            let mut expected = Settings::default();
            expected.placement.mode = PlacementMode::Head;
            expected.placement.distance_m = 0.9;
            assert_eq!(settings, expected, "the rest of {entries} stays in effect");

            file.save(&settings).unwrap();
            file.save(&settings).unwrap();
            assert_eq!(Settings::load(&path).unwrap(), expected);
            let copy = std::fs::read_to_string(d.join("config.backup.json")).unwrap_or_default();
            assert_eq!(copy, edited);
            assert_eq!(std::fs::read_dir(&d).unwrap().count(), 2);
            for part in reported {
                assert!(message.contains(part), "{entries}: {message}");
            }
            std::fs::remove_dir_all(&d).unwrap();
        }
    }

    #[test]
    fn saving_makes_no_copy_of_a_missing_or_readable_file() {
        let d = temp_dir("readable");
        let path = d.join("config.json");
        // No file, the file saved in the first round, and an older one with
        // fewer fields.
        for older in [None, None, Some(r#"{ "version": 0, "laser": {} }"#)] {
            if let Some(text) = older {
                std::fs::write(&path, text).unwrap();
            }
            let mut file = SettingsFile::new(&path);
            let settings = file.load().unwrap();
            file.save(&settings).unwrap();
            assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
        }
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_file_that_cannot_be_copied_is_not_replaced() {
        let d = temp_dir("uncopied");
        std::fs::create_dir_all(&d).unwrap();
        let path = d.join("config.json");
        std::fs::write(&path, b"{ not json").unwrap();
        // Every name for the copy is taken.
        std::fs::write(d.join("config.backup.json"), b"").unwrap();
        for n in 1..100 {
            std::fs::write(d.join(format!("config.backup.{n}.json")), b"").unwrap();
        }

        let mut file = SettingsFile::new(&path);
        assert!(file.load().is_err());
        for _ in 0..2 {
            assert!(file.save(&Settings::default()).is_err());
            assert_eq!(std::fs::read(&path).unwrap(), b"{ not json");
        }
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn saving_nonfinite_placement_keeps_other_settings_readable() {
        let d = temp_dir("nonfinite");
        let path = d.join("config.json");
        let mut s = Settings::default();
        s.placement.distance_m = f32::NAN;
        s.placement.width_m = f32::INFINITY;
        s.placement.mode = PlacementMode::Controller;
        s.save_atomic(&path).unwrap();

        let mut expected = Settings::default();
        expected.placement.mode = PlacementMode::Controller;
        assert_eq!(Settings::load(&path).unwrap(), expected);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn verified_models_respect_explicit_choices_and_old_files_keep_defaults() {
        let old = Settings::from_json("{}").unwrap().conversion;
        assert_eq!(old.effective(false), ZenzSettings::default());
        assert!(old.effective(true).enabled);
        let settings =
            Settings::from_json(r#"{"conversion":{"zenz":true,"delay_ms":6000,"history":"off"}}"#)
                .unwrap();
        let p = settings.conversion;
        assert!(!p.effective(false).enabled);
        assert!(p.effective(true).enabled);
        assert_eq!(p.delay_ms, Some(5000));
        assert_eq!(p.history, HistoryMode::Off);
        assert_eq!(
            Settings::from_json(&settings.to_json()).unwrap().conversion,
            p
        );
    }

    #[test]
    fn partial_and_unknown_fields_load() {
        let s =
            Settings::from_json(r#"{ "placement": { "mode": "controller" }, "future_field": 1 }"#)
                .unwrap();
        assert_eq!(s.placement.mode, PlacementMode::Controller);
        assert_eq!(s.placement.distance_m, 0.75);
        assert!(!s.laser.dismiss_on_outside_click, "off by default");
    }

    #[test]
    fn out_of_range_values_are_clamped() {
        let s = Settings::from_json(
            r#"{ "placement": { "distance_m": 50, "curvature": -1 },
                 "laser": { "press_threshold": 0.3, "release_threshold": 0.9 } }"#,
        )
        .unwrap();
        assert_eq!(s.placement.distance_m, 2.0);
        assert_eq!(s.placement.curvature, 0.0);
        assert!(s.laser.release_threshold < s.laser.press_threshold);
    }

    #[test]
    fn invalid_json_is_an_error() {
        assert!(Settings::from_json("\u{feff}\u{feff}{}").is_err());
        assert!(Settings::from_json("\u{feff}{ not json").is_err());
        let error = Settings::from_json("{ not json").unwrap_err();
        assert!(matches!(error, SettingsError::Parse { .. }));
        let mut expected = Settings::default();
        expected.conversion.history = HistoryMode::Off;
        assert_eq!(error.into_usable(), expected);
    }
}
