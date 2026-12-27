//! Run each environment in a fresh test process so parallel tests keep their own paths.
use std::{env, io::ErrorKind, process::Command};
use trimasel_platform::StoragePaths;

#[test]
fn user_storage_is_independent_of_the_launch_folder() {
    const CASE: &str = "TRIMASEL_TEST_STORAGE_CASE";
    let exe = env::current_exe().unwrap();
    let user = exe.parent().unwrap().join("日本語 user");
    if let Ok(case) = env::var(CASE) {
        let result = StoragePaths::for_current_user();
        match case.as_str() {
            "missing" => assert_eq!(result.unwrap_err().kind(), ErrorKind::NotFound),
            #[cfg(windows)]
            "relative" => assert_eq!(result.unwrap_err().kind(), ErrorKind::InvalidInput),
            #[cfg(windows)]
            "absolute" => assert_eq!(result.unwrap(), StoragePaths::under(user.join("trimasel"))),
            #[cfg(not(windows))]
            "relative" | "absolute" => {
                let (data, config) = if case == "relative" {
                    (user.join(".local/share"), user.join(".config"))
                } else {
                    (user.join("data"), user.join("settings"))
                };
                let mut expected = StoragePaths::under(data.join("trimasel"));
                expected.config_file = config.join("trimasel/config.json");
                assert_eq!(result.unwrap(), expected);
            }
            _ => panic!("unknown case {case}"),
        }
        return;
    }

    for case in ["missing", "relative", "absolute"] {
        let mut child = Command::new(&exe);
        child.env(CASE, case);
        #[cfg(windows)]
        {
            child.env_remove("LOCALAPPDATA");
            if case == "absolute" {
                child.env("LOCALAPPDATA", &user);
            } else if case == "relative" {
                child.env("LOCALAPPDATA", "local");
            }
        }
        #[cfg(not(windows))]
        {
            child
                .env_remove("HOME")
                .env_remove("XDG_DATA_HOME")
                .env_remove("XDG_CONFIG_HOME");
            if case == "absolute" {
                child
                    .env("XDG_DATA_HOME", user.join("data"))
                    .env("XDG_CONFIG_HOME", user.join("settings"));
            } else if case == "relative" {
                child
                    .env("HOME", &user)
                    .env("XDG_DATA_HOME", "data")
                    .env("XDG_CONFIG_HOME", "settings");
            }
        }
        for folder in [
            env!("CARGO_MANIFEST_DIR"),
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests"),
        ] {
            let output = child.current_dir(folder).output().unwrap();
            assert!(output.status.success(), "{case} in {folder}: {output:?}");
        }
    }
}
