//! Exercise the host crash harness without launching a conversion bundle.
#[path = "common/crash.rs"]
mod crash;

use std::io::ErrorKind;
use std::process::{Command, Stdio};
use std::time::Duration;

fn report_helper(mode: &str) {
    match mode {
        "valid" => println!("PIDS=123,456"),
        "invalid" => println!("PIDS=123,bad"),
        "silent" => (),
        _ => return,
    }
    std::thread::sleep(Duration::from_secs(30));
}

#[test]
fn crash_cleanup() {
    if let Ok(mode) = std::env::var("TRIMASEL_TEST_REPORT") {
        return report_helper(&mode);
    }
    for mode in ["valid", "invalid", "silent", "exit"] {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "crash_cleanup", "--nocapture"])
            .env("TRIMASEL_TEST_REPORT", mode)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let timeout = if mode == "silent" {
            Duration::from_millis(100)
        } else {
            Duration::from_secs(10)
        };
        let result = crash::crash_host(&mut child, timeout);
        assert!(child.try_wait().unwrap().is_some());
        match mode {
            "valid" => assert_eq!(result.unwrap(), [123, 456]),
            "invalid" => assert_eq!(result.unwrap_err().kind(), ErrorKind::InvalidData),
            "silent" => assert_eq!(result.unwrap_err().kind(), ErrorKind::TimedOut),
            _ => assert_eq!(result.unwrap_err().kind(), ErrorKind::UnexpectedEof),
        }
    }
}
