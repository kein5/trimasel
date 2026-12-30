//! Exercise persisted v1 data independently of the installed application.
use std::{fs, io, path::Path};
use trimasel_conversion::{AsciiFallbackEngine, SharedEngine};
use trimasel_modeless::{Language, ModelessEngine, OverrideStore};
use trimasel_models::{ModelState, ModelStore, ZENZ_V3_2_SMALL};
use trimasel_overlay::{Settings, SettingsError, SettingsFile};
use trimasel_platform::StoragePaths;

fn test_folder(name: &str) -> std::path::PathBuf {
    let base = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("upgrade-{name}-{}", std::process::id()));
    fs::create_dir(&base).unwrap();
    base
}

fn sandbox(name: &str) -> (std::path::PathBuf, StoragePaths) {
    let base = test_folder(name);
    let paths = StoragePaths::under(base.join("trimasel"));
    fs::create_dir_all(base.join("trimasel/profile")).unwrap();
    (base, paths)
}

fn clear_learning(store: &OverrideStore) {
    // The direct engine has no Mozc history. Check the shared word choices
    // and the files that must survive clearing them.
    let engine = SharedEngine::new(Box::new(AsciiFallbackEngine::new()));
    let mut keyboard = ModelessEngine::new(engine.clone(), store.clone());
    let protocol = ModelessEngine::new(engine, store.clone());
    assert!(!protocol.store().is_empty());
    let report = keyboard.clear_learning_history();
    report.overrides.unwrap();
    report.engine.unwrap();
    assert!(protocol.store().is_empty());
}

#[test]
fn v1_settings_and_choices_survive_edits_until_explicit_removal() {
    let (base, p) = sandbox("v1");
    fs::create_dir(&p.mozc_profile).unwrap();
    fs::create_dir(&p.models).unwrap();
    let dictionary = p.mozc_profile.join("dictionary-marker");
    let model = p.models.join("model-marker");
    fs::write(&dictionary, b"dictionary").unwrap();
    fs::write(&model, b"model").unwrap();
    let adjacent = p.root.with_file_name("Mozc");
    fs::create_dir(&adjacent).unwrap();
    let marker = adjacent.join("test");
    fs::write(&marker, b"neighbor").unwrap();
    fs::write(
        base.join("trimasel/config.json"),
        r#"{"version":1,"font_family":"Example"}"#,
    )
    .unwrap();
    fs::write(
        base.join("trimasel/profile/overrides.json"),
        r#"{"format":"trimasel-overrides","version":1,"entries":[{"token":"make","prefer":"english"}]}"#,
    ).unwrap();
    let mut file = SettingsFile::new(&p.config_file);
    let mut settings = file.load().unwrap();
    assert_eq!(settings.font_family.as_deref(), Some("Example"));
    settings.haptics.enabled = !settings.haptics.enabled;
    file.save(&settings).unwrap();
    let mut store = OverrideStore::open(&p.overrides_file).unwrap();
    store.record("sushi", Language::Japanese).unwrap();
    drop(store);
    let restored = Settings::load(&p.config_file).unwrap();
    assert_eq!(restored.font_family.as_deref(), Some("Example"));
    assert_eq!(restored.haptics.enabled, settings.haptics.enabled);
    let reopened = OverrideStore::open(&p.overrides_file).unwrap();
    assert_eq!(reopened.get("make").unwrap().prefer, Language::English);
    assert_eq!(reopened.get("sushi").unwrap().prefer, Language::Japanese);
    let config = fs::read(&p.config_file).unwrap();
    let interrupted = p.overrides_file.with_extension("json.tmp");
    fs::copy(&p.overrides_file, &interrupted).unwrap();
    clear_learning(&reopened);
    assert!(!p.overrides_file.exists());
    assert!(!interrupted.exists());
    assert!(OverrideStore::open(&p.overrides_file).unwrap().is_empty());
    assert_eq!(fs::read(&p.config_file).unwrap(), config);
    assert_eq!(fs::read(dictionary).unwrap(), b"dictionary");
    assert_eq!(fs::read(model).unwrap(), b"model");

    p.remove_user_data().unwrap();
    assert!(!p.root.exists());
    assert_eq!(fs::read(marker).unwrap(), b"neighbor");
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn unsupported_files_survive_settings_save_and_in_memory_learning() {
    let (base, p) = sandbox("future");
    let config = r#"{"version":99,"extra":true}"#;
    let words = r#"{"format":"trimasel-overrides","version":99,"entries":[]}"#;
    fs::write(&p.config_file, config).unwrap();
    fs::write(&p.overrides_file, words).unwrap();
    let mut file = SettingsFile::new(&p.config_file);
    assert!(matches!(file.load(), Err(SettingsError::Parse { .. })));
    assert_eq!(fs::read_to_string(&p.config_file).unwrap(), config);
    file.save(&Settings::default()).unwrap();
    assert_eq!(
        fs::read_to_string(p.root.join("config.backup.json")).unwrap(),
        config
    );
    assert_eq!(
        OverrideStore::open(&p.overrides_file).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    let mut fallback = OverrideStore::in_memory_instead_of(&p.overrides_file);
    fallback.record("sushi", Language::Japanese).unwrap();
    assert_eq!(fallback.get("sushi").unwrap().prefer, Language::Japanese);
    assert_eq!(fs::read_to_string(&p.overrides_file).unwrap(), words);
    clear_learning(&fallback);
    assert!(!p.overrides_file.exists());
    assert_eq!(
        fs::read_to_string(p.root.join("config.backup.json")).unwrap(),
        config
    );
    assert!(p.config_file.is_file());
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn first_launch_rehearsal_restores_the_original_data_without_merging() {
    let (base, p) = sandbox("first-launch");
    fs::write(&p.config_file, r#"{"version":1,"font_family":"Original"}"#).unwrap();
    OverrideStore::open(&p.overrides_file)
        .unwrap()
        .record("make", Language::English)
        .unwrap();
    fs::create_dir(&p.models).unwrap();
    fs::write(p.models.join("marker"), b"original").unwrap();
    let original = base.join("original");
    fs::rename(&p.root, &original).unwrap();

    let mut file = SettingsFile::new(&p.config_file);
    let mut fresh = file.load().unwrap();
    assert_eq!(fresh.font_family, Settings::default().font_family);
    assert!(!p.models.exists());
    let mut store = OverrideStore::open(&p.overrides_file).unwrap();
    assert!(store.is_empty());
    store.record("sushi", Language::Japanese).unwrap();
    fresh.font_family = Some("Trial".into());
    file.save(&fresh).unwrap();
    drop(store);

    let trial = StoragePaths::under(base.join("trial"));
    fs::rename(&p.root, &trial.root).unwrap();
    fs::rename(original, &p.root).unwrap();
    assert_eq!(
        Settings::load(&p.config_file)
            .unwrap()
            .font_family
            .as_deref(),
        Some("Original")
    );
    let restored = OverrideStore::open(&p.overrides_file).unwrap();
    assert_eq!(restored.get("make").unwrap().prefer, Language::English);
    assert!(restored.get("sushi").is_none());
    assert_eq!(fs::read(p.models.join("marker")).unwrap(), b"original");
    assert_eq!(
        Settings::load(&trial.config_file).unwrap().font_family,
        fresh.font_family
    );
    assert!(
        OverrideStore::open(&trial.overrides_file)
            .unwrap()
            .get("sushi")
            .is_some()
    );
    fs::remove_dir_all(base).unwrap();
}

const PHASE: &str = "TRIMASEL_TEST_UPGRADE_PHASE";

#[test]
fn portable_folder_replacement_keeps_user_data_across_processes() {
    if let Ok(phase) = std::env::var(PHASE) {
        let cwd = std::env::current_dir().unwrap();
        let paths = StoragePaths::for_current_user().unwrap();
        // Do not touch storage unless it belongs to the isolated test user.
        let user = cwd.parent().unwrap().join("試験 user");
        assert_eq!(paths, StoragePaths::under(user.join("trimasel")));
        let mut file = SettingsFile::new(&paths.config_file);
        let mut settings = file.load().unwrap();
        let mut choices = OverrideStore::open(&paths.overrides_file).unwrap();
        match phase.as_str() {
            "install" => {
                assert!(choices.is_empty());
                settings.font_family = Some("Original".into());
                settings.conversion.zenz = Some(false);
                choices.record("make", Language::English).unwrap();
            }
            "update" | "update-with-model" => {
                assert_eq!(settings.font_family.as_deref(), Some("Original"));
                assert_eq!(settings.conversion.zenz, Some(false));
                if phase == "update-with-model" {
                    check_disabled_model(&paths, &settings);
                }
                assert_eq!(choices.get("make").unwrap().prefer, Language::English);
                settings.font_family = Some("Updated".into());
                choices.record("sushi", Language::Japanese).unwrap();
            }
            _ => panic!("unknown upgrade phase"),
        }
        file.save(&settings).unwrap();
        return;
    }

    replace_portable_folder(None);
}

#[test]
#[ignore = "set TRIMASEL_TEST_GGUF to the separately obtained pinned model"]
fn portable_update_keeps_a_disabled_model() {
    let source = std::env::var_os("TRIMASEL_TEST_GGUF").expect("set TRIMASEL_TEST_GGUF");
    replace_portable_folder(Some(Path::new(&source)));
}

fn check_disabled_model(paths: &StoragePaths, settings: &Settings) {
    let spec = &ZENZ_V3_2_SMALL;
    let store = ModelStore::new(&paths.models);
    // Check before startup can rename a placed model or recreate the notice.
    assert!(store.model_path(spec).is_file());
    assert_eq!(
        fs::read_to_string(store.attribution_path(spec)).unwrap(),
        spec.attribution_file_text()
    );
    let ModelState::Ready(verified) = store.check(spec).unwrap() else {
        panic!("the installed model did not survive the update");
    };
    assert_eq!(verified.path(), paths.models.join(spec.local_file_name));
    assert_eq!(settings.conversion.zenz, Some(false));
    assert!(!settings.conversion.effective(true).enabled);
}

// Run the same test binary from two locations, without launching SteamVR.
fn replace_portable_folder(source: Option<&Path>) {
    let update = if source.is_some() {
        "update-with-model"
    } else {
        "update"
    };
    let base = test_folder(update);
    let user = base.join("試験 user");
    fs::create_dir(&user).unwrap();
    let paths = StoragePaths::under(user.join("trimasel"));
    for phase in ["install", update] {
        let folder = base.join(format!("TRIMASEL {phase}"));
        fs::create_dir(&folder).unwrap();
        let exe = folder.join(format!("trimasel{}", std::env::consts::EXE_SUFFIX));
        fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
        let output = std::process::Command::new(&exe)
            .current_dir(&folder)
            .env(PHASE, phase)
            .env_remove("TRIMASEL_TEST_GGUF")
            .env("LOCALAPPDATA", &user)
            .env("XDG_DATA_HOME", &user)
            .env("XDG_CONFIG_HOME", &user)
            .args([
                "--exact",
                "portable_folder_replacement_keeps_user_data_across_processes",
            ])
            .output()
            .unwrap();
        assert!(output.status.success(), "{phase}: {output:?}");
        if phase == "install"
            && let Some(source) = source
        {
            ModelStore::new(&paths.models)
                .install_from_file(&ZENZ_V3_2_SMALL, source)
                .unwrap();
        }
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        fs::remove_dir_all(folder).unwrap();
    }

    let settings = Settings::load(&paths.config_file).unwrap();
    assert_eq!(settings.font_family.as_deref(), Some("Updated"));
    let choices = OverrideStore::open(&paths.overrides_file).unwrap();
    assert_eq!(choices.get("make").unwrap().prefer, Language::English);
    assert_eq!(choices.get("sushi").unwrap().prefer, Language::Japanese);
    if source.is_some() {
        clear_learning(&choices);
        assert!(
            OverrideStore::open(&paths.overrides_file)
                .unwrap()
                .is_empty()
        );
        let retained = Settings::load(&paths.config_file).unwrap();
        check_disabled_model(&paths, &retained);
    }
    paths.remove_user_data().unwrap();
    assert!(!paths.root.exists());
    fs::remove_dir_all(base).unwrap();
}

// Synthetic files written by Settings::save_atomic and OverrideStore::record
// at 0ba5b42. Keep these inputs independent of the current serializers.
#[test]
fn earlier_v1_files_keep_privacy_settings_and_choice_order_after_an_edit() {
    let (base, p) = sandbox("earlier-v1");
    fs::write(&p.config_file, include_bytes!("fixtures/v1/config.json")).unwrap();
    fs::write(
        &p.overrides_file,
        include_bytes!("fixtures/v1/overrides.json"),
    )
    .unwrap();

    let mut file = SettingsFile::new(&p.config_file);
    let mut settings = file.load().unwrap();
    assert_eq!(settings.language, trimasel_overlay::UiLanguage::English);
    assert_eq!(settings.font_family.as_deref(), Some("試験 Font"));
    assert_eq!(
        settings.conversion.history,
        trimasel_conversion::HistoryMode::Off
    );
    assert_eq!(settings.conversion.zenz, Some(false));
    settings.haptics.enabled = false;
    file.save(&settings).unwrap();
    assert_eq!(Settings::load(&p.config_file).unwrap(), settings);
    assert!(!p.root.join("config.backup.json").exists());

    let mut words = OverrideStore::open(&p.overrides_file).unwrap();
    let make = words.get("make").unwrap();
    assert_eq!(
        (make.prefer, make.count, make.seq),
        (Language::English, 2, 3)
    );
    let sushi = words.get("sushi").unwrap();
    assert_eq!(
        (sushi.prefer, sushi.count, sushi.seq),
        (Language::Japanese, 1, 2)
    );
    words.record("sushi", Language::Japanese).unwrap();
    drop(words);
    let reopened = OverrideStore::open(&p.overrides_file).unwrap();
    assert_eq!(reopened.get("make"), Some(make));
    let updated = reopened.get("sushi").unwrap();
    assert_eq!(
        (updated.prefer, updated.count, updated.seq),
        (Language::Japanese, 2, 4)
    );
    fs::remove_dir_all(base).unwrap();
}

#[cfg(any(unix, windows))]
#[test]
fn removing_data_leaves_linked_desktop_profile_intact() {
    let base = test_folder("linked-profile");
    let paths = StoragePaths::under(base.join("trimasel"));
    let neighbor = base.join("Mozc");
    fs::create_dir(&neighbor).unwrap();
    fs::write(neighbor.join("config1.db"), b"neighbor").unwrap();

    for nested in [true, false] {
        let link = if nested {
            fs::create_dir(&paths.root).unwrap();
            fs::write(&paths.config_file, b"{}").unwrap();
            &paths.models
        } else {
            &paths.root
        };
        #[cfg(unix)]
        std::os::unix::fs::symlink(&neighbor, link).unwrap();
        // Junctions do not require permission to create Windows symbolic links.
        #[cfg(windows)]
        {
            let relative = if nested {
                r"trimasel\models"
            } else {
                "trimasel"
            };
            let output = std::process::Command::new("cmd.exe")
                .current_dir(&base)
                .args(["/d", "/c", "mklink", "/J", relative, "Mozc"])
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
        }
        assert_eq!(fs::read(link.join("config1.db")).unwrap(), b"neighbor");
        paths.remove_user_data().unwrap();
        assert_eq!(
            fs::symlink_metadata(&paths.root).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        assert_eq!(fs::read(neighbor.join("config1.db")).unwrap(), b"neighbor");
    }
    fs::remove_dir_all(base).unwrap();
}
