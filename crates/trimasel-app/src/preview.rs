//! `trimasel --render-preview <folder>`: PNG images of the keyboard without
//! VR, for checking the look and the wording on a desktop.
//!
//! Two sets are written: the sample states of `trimasel_ui::samples`, and
//! the menu's real screens (`screen-*.png`), produced by pressing the same
//! buttons the laser presses. The screens use the texts of the build, an
//! example data folder, and no network.

use std::path::Path;
use std::time::Instant;

use trimasel_conversion::{AsciiFallbackEngine, ConversionEngine, SharedEngine};
use trimasel_modeless::{ModelessControl, ModelessEngine, OverrideStore};
use trimasel_models::ZENZ_V3_2_SMALL;
use trimasel_overlay::{
    EngineHost, KeyboardController, RecordingSink, Settings, SettingsError, SinkMode, UiLanguage,
};
use trimasel_platform::{StoragePaths, UnsupportedDownloader};
use trimasel_ui::{
    KeyKind, KeyboardView, Layer, Layout, Renderer, Strings, Target, Theme, build_scene, png,
    samples, system_fonts,
};

use crate::services::AppServices;

/// The data folder shown in the screens: the default place on Windows for
/// a user named `you`. Nothing is read from or written to it.
const EXAMPLE_ROOT: &str = "C:/Users/you/AppData/Local/trimasel";

/// A keyboard with the menu connected, as far as a desktop allows:
/// direct input stands in for conversion, and committed text goes to a
/// sink that can refuse it.
struct Screens {
    controller: KeyboardController,
    layout: Layout,
    mode: std::sync::Arc<std::sync::Mutex<SinkMode>>,
    now: Instant,
    views: Vec<(String, KeyboardView)>,
}

impl Screens {
    fn new(language: UiLanguage, layout: &Layout) -> Self {
        let mut engine = AsciiFallbackEngine::new();
        let _ = engine.start();
        let control = ModelessControl::new();
        let layer = ModelessEngine::with_control(
            SharedEngine::new(Box::new(engine)),
            OverrideStore::in_memory(),
            control.clone(),
        );
        let sink = RecordingSink::new();
        let mode = sink.mode();
        let mut controller =
            KeyboardController::new(EngineHost::ready(Box::new(layer)), Box::new(sink));
        controller.set_modeless_control(control);
        let services = AppServices::new(
            &ZENZ_V3_2_SMALL,
            StoragePaths::under(EXAMPLE_ROOT),
            Box::new(UnsupportedDownloader),
            true,
            Box::new(|| Ok(())),
        );
        // The example folder does not exist: the model is missing.
        services.check_at_startup();
        controller.set_services(Box::new(services));
        controller.configure(language, layout);
        Self {
            controller,
            layout: layout.clone(),
            mode,
            now: Instant::now(),
            views: Vec::new(),
        }
    }

    fn press(&mut self, target: Target) {
        let _ = self.controller.activate(&self.layout, target, self.now);
        self.controller.poll(self.now, false);
    }

    fn key(&mut self, kind: KeyKind) {
        if let Some(i) = self.layout.find_key(Layer::Letters, kind) {
            self.press(Target::Key(i));
        }
    }

    fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            if let Some(i) = self.layout.find_char(Layer::Letters, c) {
                self.press(Target::Key(i));
            }
        }
    }

    fn shot(&mut self, name: &str) {
        self.views
            .push((format!("screen-{name}"), self.controller.view()));
    }
}

/// The menu's screens in `language`, in the order a user meets them.
fn menu_screens(language: UiLanguage, layout: &Layout) -> Vec<(String, KeyboardView)> {
    let mut s = Screens::new(language, layout);

    s.press(Target::Menu);
    s.shot("menu");
    s.press(Target::MenuItem(5));
    s.shot("conversion-settings");
    s.press(Target::PanelButton(1));

    // Private typing: the switch, then the keyboard while it is on.
    s.press(Target::MenuItem(0));
    s.shot("menu-private-on");
    s.press(Target::Menu);
    s.shot("private-typing");
    s.press(Target::Menu);
    s.press(Target::MenuItem(0));

    s.press(Target::MenuItem(1));
    s.shot("erase-learning-question");
    s.press(Target::PanelButton(0));
    s.shot("erase-learning-done");
    s.press(Target::PanelButton(0));

    // The download consent, page by page. The last page unlocks Download.
    s.press(Target::MenuItem(2));
    let mut page = 1;
    loop {
        s.shot(&format!("model-consent-{page}"));
        let more = s
            .controller
            .view()
            .panel
            .is_some_and(|p| p.buttons.get(4).is_some_and(|b| b.enabled));
        if !more || page >= 9 {
            break;
        }
        s.press(Target::PanelButton(4));
        page += 1;
    }
    s.press(Target::PanelButton(2));

    s.press(Target::MenuItem(3));
    s.shot("licenses-1");
    s.press(Target::PanelButton(3));
    s.shot("licenses-notices");
    s.press(Target::PanelButton(4));

    s.press(Target::MenuItem(4));
    s.shot("erase-data-question");
    s.press(Target::PanelButton(1));
    s.press(Target::PanelButton(0));

    // The focused window refuses the text.
    *s.mode.lock().unwrap_or_else(|e| e.into_inner()) = SinkMode::Block;
    s.type_text("hello");
    s.key(KeyKind::Space);
    s.shot("text-not-sent");
    s.press(Target::PanelButton(1));
    s.key(KeyKind::Enter);
    s.shot("key-not-sent");

    s.views
}

pub fn render_preview(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let settings = StoragePaths::for_current_user()
        .ok()
        .map(|p| Settings::load(&p.config_file).unwrap_or_else(SettingsError::into_usable))
        .unwrap_or_default();
    let strings = match settings.language {
        UiLanguage::Japanese => Strings::japanese(),
        UiLanguage::English => Strings::english(),
    };
    let fonts = system_fonts(settings.font_family.clone());
    let mut renderer = Renderer::new(fonts.as_ref());
    let layout = Layout::standard();
    let theme = Theme::default();
    let views = samples::sample_views(&layout)
        .into_iter()
        .map(|(name, view)| (name.to_owned(), view))
        .chain(menu_screens(settings.language, &layout));
    for (name, view) in views {
        let img = renderer.render(&build_scene(&layout, &view, &theme, &strings));
        let path = dir.join(format!("{name}.png"));
        std::fs::write(&path, png::encode_rgba(img.width, img.height, &img.data))
            .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        println!("{}", path.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_menu_screen_is_produced_in_both_languages() {
        let layout = Layout::standard();
        for language in [UiLanguage::Japanese, UiLanguage::English] {
            let views = menu_screens(language, &layout);
            let names: Vec<&str> = views.iter().map(|(n, _)| n.as_str()).collect();
            for needed in [
                "screen-menu",
                "screen-conversion-settings",
                "screen-private-typing",
                "screen-erase-learning-question",
                "screen-model-consent-1",
                "screen-licenses-1",
                "screen-erase-data-question",
                "screen-text-not-sent",
                "screen-key-not-sent",
            ] {
                assert!(names.contains(&needed), "{needed} in {names:?}");
            }
            for (name, view) in &views {
                if name != "screen-private-typing" {
                    let panel = view.panel.as_ref().unwrap_or_else(|| panic!("{name}"));
                    assert!(!panel.title.is_empty(), "{name}");
                    // Every line fits the panel; nothing is cut off.
                    assert!(
                        panel.lines.len() <= panel.text.lines(layout.panel_body.h),
                        "{name}: {} lines",
                        panel.lines.len()
                    );
                }
            }
            let menu_panel = views
                .iter()
                .find(|(n, _)| n == "screen-menu")
                .and_then(|(_, v)| v.panel.as_ref())
                .unwrap();
            assert_eq!(
                menu_panel.note,
                format!("TRIMASEL {}", env!("CARGO_PKG_VERSION"))
            );
            let license_panel = views
                .iter()
                .find(|(n, _)| n == "screen-licenses-1")
                .and_then(|(_, v)| v.panel.as_ref())
                .unwrap();
            assert!(
                license_panel.title.contains(env!("CARGO_PKG_VERSION")),
                "{}",
                license_panel.title
            );
            // The whole consent text can be reached, and only its last
            // page offers the download.
            let consent: Vec<_> = views
                .iter()
                .filter(|(n, _)| n.starts_with("screen-model-consent-"))
                .map(|(_, v)| v.panel.clone().unwrap())
                .collect();
            assert!(consent.len() >= 2);
            let last = consent.len() - 1;
            for (i, panel) in consent.iter().enumerate() {
                assert_eq!(panel.buttons[0].enabled, i == last, "page {}", i + 1);
            }
            let text: String = consent.iter().flat_map(|p| p.lines.clone()).collect();
            assert!(text.contains(ZENZ_V3_2_SMALL.sha256));
            assert!(text.contains("CC BY-SA 4.0"));
        }
    }
}
