//! Finding `openvr_api` on your PC.
//!
//! TRIMASEL does not ship OpenVR binaries. It loads the client library
//! from, in order:
//! 1. the path in `TRIMASEL_OPENVR_API` (for development and testing),
//! 2. the folder that holds `trimasel.exe`,
//! 3. each SteamVR runtime folder listed in OpenVR's `openvrpaths.vrpath`
//!    (`%LOCALAPPDATA%\openvr\` on Windows, `~/.config/openvr/` on Linux),
//!    under `bin\win64\` (Windows) or `bin/linux64/` (Linux).
//!
//! Only absolute paths are tried, so the system library search order never
//! decides which file is loaded.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Library file name for this platform.
pub const LIBRARY_NAME: &str = if cfg!(windows) {
    "openvr_api.dll"
} else if cfg!(target_os = "macos") {
    "libopenvr_api.dylib"
} else {
    "libopenvr_api.so"
};

/// Runtime subfolder that holds the library.
fn runtime_subdir() -> &'static [&'static str] {
    if cfg!(windows) {
        &["bin", "win64"]
    } else {
        &["bin", "linux64"]
    }
}

/// Environment variable with an explicit library path.
pub const ENV_OVERRIDE: &str = "TRIMASEL_OPENVR_API";

/// Runtime folders listed in an `openvrpaths.vrpath` file.
pub fn runtime_dirs_from_vrpath(json: &str) -> Vec<PathBuf> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    value
        .get("runtime")
        .and_then(|r| r.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str())
                .map(PathBuf::from)
                .collect()
        })
        .unwrap_or_default()
}

/// Location of `openvrpaths.vrpath` for the current user.
pub fn vrpath_file(env: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    if cfg!(windows) {
        env("LOCALAPPDATA").map(|l| PathBuf::from(l).join("openvr").join("openvrpaths.vrpath"))
    } else {
        let config = env("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| env("HOME").map(|h| PathBuf::from(h).join(".config")))?;
        Some(config.join("openvr").join("openvrpaths.vrpath"))
    }
}

/// Candidate library paths in search order.
pub fn candidate_paths(
    env: &dyn Fn(&str) -> Option<OsString>,
    exe_dir: Option<&Path>,
    read: &dyn Fn(&Path) -> Option<String>,
) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(p) = env(ENV_OVERRIDE)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        out.push(p);
    }
    if let Some(dir) = exe_dir {
        out.push(dir.join(LIBRARY_NAME));
    }
    if let Some(text) = vrpath_file(env).and_then(|f| read(&f)) {
        for runtime in runtime_dirs_from_vrpath(&text) {
            let mut p = runtime;
            for part in runtime_subdir() {
                p.push(part);
            }
            p.push(LIBRARY_NAME);
            if p.is_absolute() {
                out.push(p);
            }
        }
    }
    out
}

/// Candidate paths for this process and user.
pub fn default_candidates() -> Vec<PathBuf> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    candidate_paths(&|k| std::env::var_os(k), exe_dir.as_deref(), &|p| {
        std::fs::read_to_string(p).ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_executable_directory_is_ignored() {
        let paths = candidate_paths(&|_| None, Some(Path::new("app")), &|_| None);
        assert!(paths.is_empty(), "{paths:?}");
    }

    #[test]
    fn relative_config_roots_are_ignored() {
        let env = |_: &str| Some(OsString::from("relative"));
        assert_eq!(vrpath_file(&env), None);
    }

    #[test]
    fn parses_runtime_list() {
        let json = r#"{ "config": ["C:\\c"], "runtime": ["C:\\Steam\\steamapps\\common\\SteamVR", "D:\\VR"], "version": 1 }"#;
        assert_eq!(
            runtime_dirs_from_vrpath(json),
            vec![
                PathBuf::from(r"C:\Steam\steamapps\common\SteamVR"),
                PathBuf::from(r"D:\VR")
            ]
        );
        assert!(runtime_dirs_from_vrpath("not json").is_empty());
        assert!(runtime_dirs_from_vrpath("{}").is_empty());
    }

    #[test]
    fn search_order_is_override_exe_dir_then_runtimes() {
        let root = if cfg!(windows) { r"C:\" } else { "/" };
        let override_path = PathBuf::from(root).join("dev").join(LIBRARY_NAME);
        let runtime = PathBuf::from(root).join("SteamVR");
        let runtime_json =
            serde_json::json!({ "runtime": [runtime.to_str().unwrap()] }).to_string();
        let home = PathBuf::from(root).join("home");
        let env = |k: &str| -> Option<OsString> {
            match k {
                ENV_OVERRIDE => Some(override_path.clone().into()),
                "LOCALAPPDATA" | "HOME" => Some(home.clone().into()),
                _ => None,
            }
        };
        let exe = PathBuf::from(root).join("app");
        let paths = candidate_paths(&env, Some(&exe), &|_| Some(runtime_json.clone()));
        let mut expected_runtime = runtime.clone();
        for part in runtime_subdir() {
            expected_runtime.push(part);
        }
        expected_runtime.push(LIBRARY_NAME);
        assert_eq!(
            paths,
            vec![
                override_path.clone(),
                exe.join(LIBRARY_NAME),
                expected_runtime
            ]
        );
    }

    #[test]
    fn relative_override_is_ignored() {
        let env = |k: &str| (k == ENV_OVERRIDE).then(|| OsString::from("openvr_api.dll"));
        assert!(candidate_paths(&env, None, &|_| None).is_empty());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn relative_xdg_config_falls_back_to_home_and_skips_invalid_runtimes() {
        let env = |key: &str| match key {
            "XDG_CONFIG_HOME" => Some("relative".into()),
            "HOME" => Some("/home/test".into()),
            _ => None,
        };
        let paths = candidate_paths(&env, None, &|file| {
            assert_eq!(
                file,
                Path::new("/home/test/.config/openvr/openvrpaths.vrpath")
            );
            Some(r#"{"runtime":[null,"./local","/first",42,"/second"]}"#.into())
        });
        assert_eq!(
            paths,
            ["/first", "/second"]
                .map(|root| Path::new(root).join("bin/linux64").join(LIBRARY_NAME))
        );
    }
}
