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
