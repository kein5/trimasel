//! `trimasel.exe`: the SteamVR keyboard overlay.
//!
//! Usage:
//! - `trimasel` connects to SteamVR and shows the keyboard.
//! - `trimasel --render-preview <folder>` writes PNG images of sample
//!   keyboard states and of the menu's screens without VR (desktop preview
//!   for development).
//!
//! What is connected here:
//!
//! - One conversion engine ([`SharedEngine`]) serves the keyboard and the
//!   local protocol server. Both reach it through the no-mode-switch layer
//!   ([`ModelessEngine`]) with one override store and one set of switches,
//!   so the `英 / あ` choices and the private switch apply to both.
//! - Generic mode: committed text is typed into the focused window through
//!   `SendInput` (`trimasel_overlay::EmitterSink`).
//! - ASTAROT mode: the local protocol server ([`ServerRuntime`]) listens
//!   on the current user's endpoint; while an application has a field
//!   open, the keyboard types into that field.
//! - The optional Zenz model is checked on disk before the conversion
//!   server starts; the menu's screens come from [`services::AppServices`].

mod preview;
mod services;

use std::path::Path;
use std::process::ExitCode;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use trimasel_conversion::{AsciiFallbackEngine, ConversionEngine, HistoryMode, SharedEngine};
use trimasel_modeless::{ModelessControl, ModelessEngine, OverrideStore};
use trimasel_models::ZENZ_V3_2_SMALL;
use trimasel_overlay::{
    EngineHost, KeyboardController, OutputSink, OverlayApp, SettingsFile, UiLanguage,
};
use trimasel_platform::{Downloader, StoragePaths};
use trimasel_protocol::{ProtocolServer, ServerConfig, ServerRuntime, local};
use trimasel_ui::{Renderer, system_fonts};

use services::AppServices;

/// The conversion bundle next to `trimasel.exe`.
#[derive(Clone, Debug)]
struct Bundle {
    #[cfg_attr(not(windows), allow(dead_code))]
    dir: std::path::PathBuf,
    #[cfg_attr(not(windows), allow(dead_code))]
    mozkey: bool,
    /// The packaged Mozkey scorer or an explicitly selected validation build.
    zenz_capable: bool,
}

/// The bundled Mozc server: folder `mozc` next to `trimasel.exe`, or
/// `TRIMASEL_MOZC_DIR`.
#[cfg(windows)]
fn find_bundle() -> Option<Bundle> {
    use std::path::PathBuf;
    use trimasel_mozc::LAUNCHER_EXE;

    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    let override_dir = std::env::var_os("TRIMASEL_MOZC_DIR");
    let explicit = override_dir.is_some();
    let dir = override_dir
        .map(PathBuf::from)
        .or_else(|| exe_dir.map(|d| d.join("mozc")))
        .filter(|d| d.join(LAUNCHER_EXE).is_file())?;
    Some(Bundle::detect(dir, explicit))
}

#[cfg(any(windows, test))]
impl Bundle {
    fn engine_profile(
        &self,
        paths: &StoragePaths,
    ) -> (trimasel_conversion::EngineFlavor, std::path::PathBuf) {
        use trimasel_conversion::EngineFlavor;
        if self.mozkey {
            (EngineFlavor::Mozkey, paths.mozc_profile.clone())
        } else {
            (EngineFlavor::UpstreamMozc, paths.upstream_profile())
        }
    }

    fn detect(dir: std::path::PathBuf, explicit: bool) -> Self {
        let mozkey = dir.join("mozc_zenz_scorer.exe").is_file();
        Self {
            mozkey,
            zenz_capable: mozkey
                || (explicit && dir.is_absolute() && dir.join("trimasel_zenz.exe").is_file()),
            dir,
        }
    }
}

#[test]
fn local_scorer_requires_an_explicit_bundle_and_never_changes_mozkey() {
    let dir = std::env::temp_dir().join(format!("trimasel-bundle-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let detect = |explicit| Bundle::detect(dir.clone(), explicit);
    let paths = StoragePaths::under(dir.join("user data/trimasel"));
    let upstream = (
        trimasel_conversion::EngineFlavor::UpstreamMozc,
        paths.root.join("profile/mozc-upstream"),
    );
    assert_eq!(detect(false).engine_profile(&paths), upstream);
    assert!(!detect(true).zenz_capable);
    std::fs::write(dir.join("trimasel_zenz.exe"), []).unwrap();
    assert!(!detect(false).zenz_capable);
    assert!(detect(true).zenz_capable);
    // Adding local ranking must not switch to Mozkey's learning history.
    for explicit in [false, true] {
        assert_eq!(detect(explicit).engine_profile(&paths), upstream);
    }
    std::fs::write(dir.join("mozc_zenz_scorer.exe"), []).unwrap();
    for explicit in [false, true] {
        let b = detect(explicit);
        assert!(b.zenz_capable);
        assert_eq!(
            b.engine_profile(&paths),
            (
                trimasel_conversion::EngineFlavor::Mozkey,
                paths.root.join("profile/mozc")
            )
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(not(windows))]
fn find_bundle() -> Option<Bundle> {
    // The Mozc process supervisor exists only for Windows so far.
    None
}

/// The conversion engine: the bundled Mozc server when it is present,
/// otherwise direct ASCII input. Runs on the engine start thread: the
/// model check reads the whole model file.
#[cfg(windows)]
fn make_engine(
    paths: &StoragePaths,
    bundle: Option<Bundle>,
    services: &AppServices,
    preferences: trimasel_overlay::ConversionPreferences,
) -> Box<dyn ConversionEngine> {
    use trimasel_conversion::{ResilientEngine, RestartPolicy};
    use trimasel_mozc::{MozcBackendConfig, WindowsMozcBackend};

    let Some(bundle) = bundle else {
        eprintln!("trimasel: Japanese conversion is not installed; typing goes in directly");
        return Box::new(AsciiFallbackEngine::new());
    };
    let (flavor, profile) = bundle.engine_profile(paths);
    let mut config = MozcBackendConfig::new(flavor, bundle.dir, profile);
    config.zenz.history = preferences.history;
    if bundle.zenz_capable {
        // Zenz is on only with a model whose size and SHA-256 match. No
        // network is used here; a download needs the consent screen.
        let model = services.check_at_startup();
        config.zenz = preferences.effective(model.is_some());
        config.zenz_model = model.map(|m| m.path().to_path_buf());
    }
    Box::new(ResilientEngine::new(
        Box::new(WindowsMozcBackend::windows(config)),
        RestartPolicy::default(),
    ))
}

#[cfg(not(windows))]
fn make_engine(
    _paths: &StoragePaths,
    _bundle: Option<Bundle>,
    _services: &AppServices,
    _preferences: trimasel_overlay::ConversionPreferences,
) -> Box<dyn ConversionEngine> {
    eprintln!("trimasel: Japanese conversion is not available on this OS yet");
    Box::new(AsciiFallbackEngine::new())
}

/// Generic mode: types committed text into the focused window.
#[cfg(windows)]
fn generic_sink() -> Box<dyn OutputSink> {
    use trimasel_overlay::EmitterSink;
    use trimasel_platform::windows::Win32SendInputEmitter;
    Box::new(EmitterSink::new(Win32SendInputEmitter::new()))
}

/// No adapter types into other windows on this OS yet: committed text is
/// shown on the keyboard only. Nothing is logged.
#[cfg(not(windows))]
fn generic_sink() -> Box<dyn OutputSink> {
    use trimasel_conversion::KeyStroke;
    use trimasel_overlay::DeliveryError;

    struct KeyboardOnly;
    impl OutputSink for KeyboardOnly {
        fn commit_text(&mut self, _text: &str) -> Result<(), DeliveryError> {
            Ok(())
        }
        fn forward_key(&mut self, _key: KeyStroke) -> Result<(), DeliveryError> {
            Ok(())
        }
    }
    eprintln!(
        "trimasel: typing into other windows is not available on this OS yet; \
         committed text stays on the keyboard"
    );
    Box::new(KeyboardOnly)
}

#[cfg(windows)]
fn downloader() -> Box<dyn Downloader + Send + Sync> {
    Box::new(trimasel_platform::windows::WinHttpDownloader::new())
}

#[cfg(not(windows))]
fn downloader() -> Box<dyn Downloader + Send + Sync> {
    Box::new(trimasel_platform::UnsupportedDownloader)
}

/// Stops conversion so "erase saved data" can delete its files: direct
/// input replaces the engine, whose server stops and cannot be started
/// again before TRIMASEL quits.
fn stop_conversion(shared: Option<&SharedEngine>) -> Result<(), String> {
    let Some(shared) = shared else {
        return Ok(());
    };
    if shared.is_starting() {
        // The start thread would install the engine after this.
        return Err("conversion is still starting".into());
    }
    let mut direct = AsciiFallbackEngine::new();
    let _ = direct.start();
    shared.install(Box::new(direct));
    Ok(())
}

/// ASTAROT mode: starts the local protocol server over `engine` and
/// connects it to the keyboard. Without it the keyboard still works in
/// Generic mode.
fn start_protocol_server<E>(engine: E, controller: &mut KeyboardController) -> Option<ServerRuntime>
where
    E: ConversionEngine + 'static,
{
    let listener = local::default_endpoint()
        .map_err(|e| e.to_string())
        .and_then(|endpoint| local::bind(&endpoint).map_err(|e| e.to_string()));
    match listener {
        Ok(listener) => {
            let server = ProtocolServer::new(engine, ServerConfig::default(), Instant::now());
            let (runtime, events) = ServerRuntime::start(listener, server);
            controller.attach_host(runtime.host(), events);
            Some(runtime)
        }
        Err(e) => {
            eprintln!("trimasel: other applications cannot open the keyboard in this run: {e}");
            None
        }
    }
}

fn require_fonts(renderer: &Renderer, language: UiLanguage) -> Result<(), &'static str> {
    if renderer.face_count() > 0 {
        return Ok(());
    }
    Err(match language {
        UiLanguage::Japanese => {
            "フォントを読み込めないため、キーボードを開けません。Windows で游ゴシックやメイリオなどの日本語フォントをインストールまたは修復し、TRIMASEL を再起動してください。"
        }
        UiLanguage::English => {
            "The keyboard cannot open because no fonts could be loaded. Install or repair a Japanese font such as Yu Gothic or Meiryo in Windows, then restart TRIMASEL."
        }
    })
}

#[test]
fn missing_fonts_block_startup_in_both_languages() {
    let renderer = Renderer::new(&trimasel_ui::NoFonts);
    assert!(
        require_fonts(&renderer, UiLanguage::Japanese)
            .unwrap_err()
            .contains("再起動")
    );
    assert!(
        require_fonts(&renderer, UiLanguage::English)
            .unwrap_err()
            .contains("restart")
    );
}

fn run_vr(review: bool) -> Result<(), String> {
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

    let mut settings_file = SettingsFile::new(&paths.config_file);
    let settings = settings_file.load().unwrap_or_else(|e| {
        let error = e.to_string();
        let usable = e.into_usable();
        let history = match usable.conversion.history {
            HistoryMode::Learn => "remembered and used",
            HistoryMode::ReadOnly => "used but not added to",
            HistoryMode::Off => "off",
        };
        eprintln!(
            "trimasel: {error}; using defaults for what could not be read. Conversion \
             history is {history}. If a change on the keyboard replaces the file, a \
             copy is kept next to it"
        );
        usable
    });

    let fonts = system_fonts(settings.font_family.clone());
    let renderer = Renderer::new(fonts.as_ref());
    if let Err(message) = require_fonts(&renderer, settings.language) {
        #[cfg(windows)]
        trimasel_platform::windows::show_startup_error(message);
        return Err(message.into());
    }
    match renderer.family() {
        Some(f) => eprintln!("trimasel: font {f} ({} faces)", renderer.face_count()),
        None => {
            eprintln!(
                "trimasel: preferred fonts not found; using {} other faces",
                renderer.face_count()
            )
        }
    }

    // Conversion starts in the background; keys typed meanwhile go in
    // directly (design Section 3.7).
    let bundle = find_bundle();
    let engine_cell: Arc<OnceLock<SharedEngine>> = Arc::default();
    let stop_cell = engine_cell.clone();
    let services = AppServices::new(
        &ZENZ_V3_2_SMALL,
        paths.clone(),
        downloader(),
        bundle.as_ref().is_some_and(|b| b.zenz_capable),
        Box::new(move || stop_conversion(stop_cell.get())),
    );
    let (start_paths, start_services) = (paths.clone(), services.clone());
    let preferences = settings.conversion;
    let mut shared = SharedEngine::start_in_background(move || {
        make_engine(&start_paths, bundle, &start_services, preferences)
    });
    let _ = engine_cell.set(shared.clone());

    let backend = trimasel_openvr::OpenVrBackend::connect().map_err(|e| e.to_string())?;
    eprintln!(
        "trimasel: connected to SteamVR ({})",
        backend.library_path().display()
    );

    // The `英 / あ` choices. A file that cannot be read is left as it is and
    // this run keeps its choices in memory only; `変換の学習を消す` deletes
    // that file too.
    let store = OverrideStore::open(&paths.overrides_file).unwrap_or_else(|e| {
        eprintln!("trimasel: your word choices could not be read ({e}); starting without them");
        OverrideStore::in_memory_instead_of(&paths.overrides_file)
    });
    let control = ModelessControl::new();
    let layer = || ModelessEngine::with_control(shared.clone(), store.clone(), control.clone());

    let mut controller =
        KeyboardController::new(EngineHost::ready(Box::new(layer())), generic_sink());
    #[cfg(windows)]
    controller.set_astarot_input(trimasel_protocol::astarot_input::send);
    controller.set_modeless_control(control.clone());
    controller.set_phrase_file(paths.phrase_file());
    controller.set_services(Box::new(services.with_engine(shared.clone())));
    #[cfg(any(windows, target_os = "linux"))]
    let _review = if review {
        let (server, queue) = trimasel_protocol::review::ReviewServer::start()
            .map_err(|e| format!("cannot start ASTAROT review: {e}"))?;
        controller.set_review_queue(queue, cfg!(windows));
        Some(server)
    } else {
        None
    };
    #[cfg(not(any(windows, target_os = "linux")))]
    if review {
        return Err("ASTAROT review requires Windows or Linux".into());
    }
    let runtime = start_protocol_server(layer(), &mut controller);

    let result = OverlayApp::new(backend, controller, renderer, settings, Some(settings_file))
        .and_then(|mut app| {
            let result = app.run();
            if let Some(e) = &app.settings_error {
                eprintln!("trimasel: settings were not saved: {e}");
            }
            result
        })
        .map_err(|e| e.to_string());

    // The open field, if any, is closed for its application; then the
    // conversion server stops.
    if let Some(runtime) = runtime {
        runtime.stop();
    }
    shared.stop();
    result
}

const HELP: &str = "\
TRIMASEL - Japanese keyboard overlay for SteamVR

Usage:
  trimasel                          Connect to SteamVR and show the keyboard
  trimasel --astarot-review         Accept local text from ASTAROT for review
  trimasel --render-preview <dir>   Write PNG previews of the keyboard to <dir>
  trimasel --version                Show the version
  trimasel --help                   Show this help
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        None => run_vr(false),
        Some("--astarot-review") if args.len() == 1 => run_vr(true),
        Some("--astarot-review") => Err(
            "--astarot-review takes no arguments. Start TRIMASEL with this option alone, then send text from ASTAROT.".into(),
        ),
        Some("--render-preview") => match &args[1..] {
            [dir] if !dir.is_empty() => preview::render_preview(Path::new(dir)),
            [] | [_] => Err("--render-preview needs a folder".into()),
            [_, extra, ..] => Err(format!(
                "unexpected argument {extra}. Quote folder paths that contain spaces."
            )),
        },
        Some("--version" | "-V") if args.len() == 1 => {
            println!("TRIMASEL {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("--version" | "-V") => Err("--version takes no arguments.".into()),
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
