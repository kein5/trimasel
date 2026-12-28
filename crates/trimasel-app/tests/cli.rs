//! Exercise only commands that exit before starting SteamVR.

use std::process::Command;

#[test]
fn both_help_flags_describe_the_preview_command() {
    for flag in ["--help", "-h"] {
        let out = Command::new(env!("CARGO_BIN_EXE_trimasel"))
            .arg(flag)
            .output()
            .unwrap();
        assert!(out.status.success());
        assert!(out.stderr.is_empty());
        assert!(String::from_utf8_lossy(&out.stdout).contains("--render-preview <dir>"));
    }
}

#[test]
fn invalid_arguments_report_the_problem_on_stderr() {
    for (arg, reason) in [
        ("--render-preview", "--render-preview needs a folder"),
        ("--unknown", "unknown option --unknown"),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_trimasel"))
            .arg(arg)
            .output()
            .unwrap();
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
        assert!(String::from_utf8_lossy(&out.stderr).contains(reason));
    }
}

#[test]
fn preview_rejects_extra_arguments_before_creating_the_folder() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("preview-{}", std::process::id()));
    let out = Command::new(env!("CARGO_BIN_EXE_trimasel"))
        .arg("--render-preview")
        .arg(&dir)
        .arg("screens")
        .output()
        .unwrap();
    assert!(!dir.exists());
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("unexpected argument screens"));
}

#[test]
fn empty_preview_folder_does_not_write_to_the_working_directory() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("empty-preview-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_trimasel"))
        .current_dir(&dir)
        .args(["--render-preview", ""])
        .output()
        .unwrap();
    std::fs::remove_dir(&dir).expect("the working directory should stay empty");
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("--render-preview needs a folder"));
}

#[test]
fn review_rejects_extra_arguments_without_echoing_them() {
    for extra in ["確認用の文", "--render-preview", ""] {
        let out = Command::new(env!("CARGO_BIN_EXE_trimasel"))
            .args(["--astarot-review", extra])
            .output()
            .unwrap();
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
        let error = String::from_utf8(out.stderr).unwrap();
        assert!(error.contains("--astarot-review takes no arguments"));
        assert!(!error.contains("確認用の文"));
    }
}
