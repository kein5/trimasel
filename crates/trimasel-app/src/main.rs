//! `trimasel.exe`: the SteamVR keyboard overlay.
//!
//! Usage:
//! - `trimasel` connects to SteamVR and shows the keyboard.
//! - `trimasel --render-preview <folder>` writes PNG images of sample
//!   keyboard states without VR (desktop preview for development).
//!
//! M2 shows committed text on the keyboard only. Delivery to the focused
//! window (Generic mode, M4) and to ASTAROT (M5) plug into
//! [`trimasel_overlay::OutputSink`].

use std::path::Path;
use std::process::ExitCode;

use trimasel_conversion::{AsciiFallbackEngine, ConversionEngine, KeyStroke};
use trimasel_overlay::{
    EngineHost, KeyboardController, OutputSink, OverlayApp, Settings, UiLanguage,
};
use trimasel_platform::StoragePaths;
use trimasel_ui::{Layout, Renderer, Strings, Theme, build_scene, png, samples, system_fonts};

/// Committed text stays on the keyboard until text delivery exists (M4,
/// M5). Nothing is logged, so typed text never leaves the overlay.
struct NoDelivery;

impl OutputSink for NoDelivery {
    fn commit_text(&mut self, _text: &str) {}
    fn forward_key(&mut self, _key: KeyStroke) {}
}

#[cfg(windows)]
fn exe_dir() -> Option<std::path::PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
}

/// The conversion engine: the bundled Mozc server when it is present next
/// to `trimasel.exe` (folder `mozc`) or in `TRIMASEL_MOZC_DIR`, otherwise
/// direct ASCII input.
#[cfg(windows)]
fn make_engine(paths: &StoragePaths) -> Box<dyn ConversionEngine> {
    use std::path::PathBuf;
    use trimasel_conversion::{EngineFlavor, ResilientEngine, RestartPolicy};
    use trimasel_mozc::{LAUNCHER_EXE, MozcBackendConfig, WindowsMozcBackend};

    let dir = std::env::var_os("TRIMASEL_MOZC_DIR")
        .map(PathBuf::from)
        .or_else(|| exe_dir().map(|d| d.join("mozc")));
    let Some(dir) = dir.filter(|d| d.join(LAUNCHER_EXE).is_file()) else {
        eprintln!("trimasel: Japanese conversion is not installed; typing goes in directly");
        return Box::new(AsciiFallbackEngine::new());
    };
    let flavor = if dir.join("mozc_zenz_scorer.exe").is_file() {
        EngineFlavor::Mozkey
    } else {
        EngineFlavor::UpstreamMozc
    };
    let config = MozcBackendConfig::new(flavor, dir, paths.mozc_profile.clone());
    Box::new(ResilientEngine::new(
        Box::new(WindowsMozcBackend::windows(config)),
        RestartPolicy::default(),
    ))
}

#[cfg(not(windows))]
fn make_engine(_paths: &StoragePaths) -> Box<dyn ConversionEngine> {
    // The Mozc process supervisor exists only for Windows so far.
    eprintln!("trimasel: Japanese conversion is not available on this OS yet");
    Box::new(AsciiFallbackEngine::new())
}

fn run_vr() -> Result<(), String> {
    let paths = StoragePaths::for_current_user()
        .map_err(|e| format!("cannot find your data folder: {e}"))?;

    #[cfg(windows)]
    let _instance = match trimasel_platform::windows::SingleInstanceLock::acquire(
        trimasel_platform::windows::SingleInstanceLock::DEFAULT_NAME,
    ) {
        Ok(Some(lock)) => lock,
        Ok(None) => return Err("TRIMASEL is already running".into()),
        Err(e) => return Err(format!("cannot check for another TRIMASEL: {e}")),
    };

    let settings = match Settings::load(&paths.config_file) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("trimasel: {e}; using default settings");
            Settings::default()
        }
    };

    let fonts = system_fonts(settings.font_family.clone());
    let renderer = Renderer::new(fonts.as_ref());
    match renderer.family() {
        Some(f) => eprintln!("trimasel: font {f} ({} faces)", renderer.face_count()),
        None if renderer.face_count() > 0 => {
            eprintln!(
                "trimasel: preferred fonts not found; using {} other faces",
                renderer.face_count()
            )
        }
        None => eprintln!("trimasel: no Japanese font found; key labels will be missing"),
    }

    let engine_paths = paths.clone();
    let host = EngineHost::start_in_background(move || make_engine(&engine_paths));
    let controller = KeyboardController::new(host, Box::new(NoDelivery));

    let backend = trimasel_openvr::OpenVrBackend::connect().map_err(|e| e.to_string())?;
    eprintln!(
        "trimasel: connected to SteamVR ({})",
        backend.library_path().display()
    );
    let mut app = OverlayApp::new(
        backend,
        controller,
        renderer,
        settings,
        Some(paths.config_file.clone()),
    )
    .map_err(|e| e.to_string())?;
    app.run().map_err(|e| e.to_string())?;
    if let Some(e) = &app.settings_error {
        eprintln!("trimasel: settings were not saved: {e}");
    }
    Ok(())
}

fn render_preview(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let settings = StoragePaths::for_current_user()
        .ok()
        .and_then(|p| Settings::load(&p.config_file).ok())
        .unwrap_or_default();
    let strings = match settings.language {
        UiLanguage::Japanese => Strings::japanese(),
        UiLanguage::English => Strings::english(),
    };
    let fonts = system_fonts(settings.font_family.clone());
    let mut renderer = Renderer::new(fonts.as_ref());
    let layout = Layout::standard();
    let theme = Theme::default();
    for (name, view) in samples::sample_views(&layout) {
        let img = renderer.render(&build_scene(&layout, &view, &theme, &strings));
        let path = dir.join(format!("{name}.png"));
        std::fs::write(&path, png::encode_rgba(img.width, img.height, &img.data))
            .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        println!("{}", path.display());
    }
    Ok(())
}

const HELP: &str = "\
TRIMASEL - Japanese keyboard overlay for SteamVR

Usage:
  trimasel                          Connect to SteamVR and show the keyboard
  trimasel --render-preview <dir>   Write PNG previews of the keyboard to <dir>
  trimasel --help                   Show this help
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        None => run_vr(),
        Some("--render-preview") => match args.get(1) {
            Some(dir) => render_preview(Path::new(dir)),
            None => Err("--render-preview needs a folder".into()),
        },
        Some("--help" | "-h") => {
            print!("{HELP}");
            Ok(())
        }
        Some(other) => Err(format!("unknown option {other}\n\n{HELP}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("trimasel: {e}");
            ExitCode::FAILURE
        }
    }
}
