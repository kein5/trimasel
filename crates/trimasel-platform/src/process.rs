//! Child-process supervision boundary.

use std::ffi::OsString;
use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

/// How the main process is started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchMode {
    /// `program` is the long-running main process.
    Direct,
    /// `program` is a short-lived launcher that starts the main process,
    /// prints one line `server_pid=<pid>` on stdout, and exits with code 0.
    /// The Windows Mozc launcher works this way because `mozc_server.exe`
    /// must be started through Mozc's `WinSandbox`.
    Launcher,
}

/// What to start.
#[derive(Clone, Debug)]
pub struct LaunchSpec {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub mode: LaunchMode,
    /// Environment variables to set for the child (after removals).
    pub env_set: Vec<(OsString, OsString)>,
    /// Environment variables whose names start with one of these prefixes
    /// are removed (case-insensitively on Windows), for example `LLAMA_`.
    pub env_remove_prefixes: Vec<String>,
    /// Start `program` itself below normal priority.
    pub below_normal_priority: bool,
    /// Time limit for a launcher to report the main PID and exit.
    pub launch_timeout: Duration,
}

impl LaunchSpec {
    pub fn new(program: impl Into<PathBuf>, mode: LaunchMode) -> Self {
        Self {
            program: program.into(),
            args: Vec::new(),
            mode,
            env_set: Vec::new(),
            env_remove_prefixes: Vec::new(),
            below_normal_priority: false,
            launch_timeout: Duration::from_secs(10),
        }
    }
}

/// Result of a successful launch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Launched {
    /// PID of the main (long-running) process.
    pub main_pid: u32,
}

/// Errors from the supervisor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SupervisorError {
    /// The OS refused an operation (OS error code and context).
    Os { code: i32, context: &'static str },
    /// The launcher failed or printed something unexpected.
    Launcher(String),
    /// The launcher did not report in time.
    Timeout,
}

impl fmt::Display for SupervisorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Os { code, context } => write!(f, "OS error {code} in {context}"),
            Self::Launcher(m) => write!(f, "launcher failed: {m}"),
            Self::Timeout => f.write_str("launcher did not report in time"),
        }
    }
}

impl std::error::Error for SupervisorError {}

#[cfg(any(windows, test))]
pub(crate) fn parse_launcher_output(text: &str) -> Result<u32, SupervisorError> {
    let mut reports = text
        .lines()
        .filter_map(|line| line.trim().strip_prefix("server_pid="));
    let Some(value) = reports.next() else {
        return Err(SupervisorError::Launcher("missing server_pid".into()));
    };
    if reports.next().is_some() {
        return Err(SupervisorError::Launcher(
            "multiple server_pid lines".into(),
        ));
    }
    value
        .parse::<std::num::NonZeroU32>()
        .map(std::num::NonZeroU32::get)
        .map_err(|_| SupervisorError::Launcher("invalid server_pid".into()))
}

#[test]
fn launcher_must_report_one_nonzero_server_pid() {
    assert_eq!(
        parse_launcher_output("ready\r\nserver_pid=1234\r\n"),
        Ok(1234)
    );
    for output in [
        "server_pid=1234\nserver_pid=5678",
        "server_pid=1234\nserver_pid=1234",
        "server_pid=0",
        "server_pid=4294967296",
        "server_pid=bad",
        "error=x code=5",
    ] {
        assert!(
            matches!(
                parse_launcher_output(output),
                Err(SupervisorError::Launcher(_))
            ),
            "{output:?}"
        );
    }
}

/// Owns a group of child processes that never outlive TRIMASEL.
///
/// Every process started through [`ProcessSupervisor::launch`] or
/// [`ProcessSupervisor::spawn_helper`] belongs to the same group as
/// the main process. Their descendants inherit that group. Ending the
/// group (by [`ProcessSupervisor::shutdown`], by dropping the supervisor, or
/// by TRIMASEL exiting or crashing) ends every process in it. On Windows the
/// group is a Job Object with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`.
pub trait ProcessSupervisor: Send {
    /// Prepare the isolated profile before launching a conversion server.
    /// The Windows sandbox needs a Low label. Failure must abort startup.
    fn prepare_profile(&self, path: &std::path::Path) -> std::io::Result<()> {
        #[cfg(windows)]
        return crate::windows::ensure_low_integrity_dir(path);
        #[cfg(not(windows))]
        std::fs::create_dir_all(path)
    }

    /// Ends any previous group, creates a fresh one, and starts `spec` in it.
    fn launch(&mut self, spec: &LaunchSpec) -> Result<Launched, SupervisorError>;

    /// Start a helper in the active group without replacing the main process.
    /// Preserve the configured pipes. Refuse to run outside the group.
    fn spawn_helper(
        &self,
        _command: std::process::Command,
    ) -> std::io::Result<std::process::Child> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    /// PID of the main process of the current group.
    fn main_pid(&self) -> Option<u32>;

    /// `true` while the main process is running.
    fn is_main_alive(&self) -> bool;

    /// PIDs of all processes currently in the group.
    fn member_pids(&self) -> Vec<u32>;

    /// Ends every process in the group and releases it. Idempotent.
    fn shutdown(&mut self);
}

// EOF alone does not mean the launcher exited. Bound both waits together.
// On timeout the Windows caller drops the job, ending the outstanding child.
#[cfg(any(windows, all(test, unix)))]
pub(crate) fn wait_for_launcher(
    child: std::process::Child,
    timeout: Duration,
) -> Result<std::process::Output, SupervisorError> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(child.wait_with_output());
    });
    rx.recv_timeout(timeout)
        .map_err(|_| SupervisorError::Timeout)?
        .map_err(|e| SupervisorError::Launcher(e.to_string()))
}

#[cfg(all(test, unix))]
#[test]
fn launcher_must_exit_after_reporting_its_pid() {
    use std::process::{Command, Stdio};

    let launch = |script| {
        Command::new("sh")
            .args(["-c", script])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let output = wait_for_launcher(launch("echo server_pid=1234"), Duration::from_secs(5)).unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout, b"server_pid=1234\n");

    // Close stdout before exiting. The short sleep also bounds the test
    // child on Unix, where there is no Windows job to terminate it.
    let stalled = launch("echo server_pid=1234; exec 1>&-; exec sleep 1");
    assert!(matches!(
        wait_for_launcher(stalled, Duration::from_millis(100)),
        Err(SupervisorError::Timeout)
    ));
}
