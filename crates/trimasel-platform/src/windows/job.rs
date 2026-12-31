//! Child supervision with a Windows Job Object.
//!
//! The job has `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` and never
//! `JOB_OBJECT_LIMIT_BREAKAWAY_OK`. TRIMASEL holds the only job handle, so
//! when TRIMASEL exits or crashes, Windows closes the handle and ends every
//! process in the job. Children are created suspended and resumed only after
//! they are in the job, so nothing they start can escape it. Mozc's
//! `WinSandbox` nests its own job inside this one and adds
//! `CREATE_BREAKAWAY_FROM_JOB` only when the parent job allows breakaway,
//! which this job does not (V3 report, section 3).

use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};

use windows_sys::Win32::Foundation::{HANDLE, WAIT_TIMEOUT};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob,
    JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_BASIC_PROCESS_ID_LIST, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectBasicProcessIdList, JobObjectExtendedLimitInformation, QueryInformationJobObject,
    SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::Threading::{
    BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW, CREATE_SUSPENDED, OpenProcess, OpenThread,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, ResumeThread, THREAD_SUSPEND_RESUME,
    WaitForSingleObject,
};

use super::handle::OwnedHandle;
use super::last_error;
use crate::process::{LaunchMode, LaunchSpec, Launched, ProcessSupervisor, SupervisorError};

/// Exit code given to processes ended by [`JobObjectSupervisor::shutdown`].
pub const SHUTDOWN_EXIT_CODE: u32 = 0x7472_6d73; // "trms"

fn os(context: &'static str) -> SupervisorError {
    SupervisorError::Os {
        code: last_error(),
        context,
    }
}

#[derive(Debug)]
struct Group {
    job: OwnedHandle,
    main: Option<OwnedHandle>,
    main_pid: u32,
}

/// [`ProcessSupervisor`] backed by a kill-on-close Job Object.
#[derive(Debug, Default)]
pub struct JobObjectSupervisor {
    group: Option<Group>,
}

impl JobObjectSupervisor {
    pub fn new() -> Self {
        Self::default()
    }

    fn create_job() -> Result<OwnedHandle, SupervisorError> {
        // SAFETY: null attributes and name create an unnamed, non-inheritable job.
        let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        let job = OwnedHandle::new(job).ok_or_else(|| os("CreateJobObjectW"))?;
        // SAFETY: the struct is plain data; zero is a valid initial value.
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        // Deliberately no JOB_OBJECT_LIMIT_BREAKAWAY_OK or
        // JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK.
        limits.BasicLimitInformation.LimitFlags =
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
        // SAFETY: `limits` matches the information class and outlives the call.
        let ok = unsafe {
            SetInformationJobObject(
                job.raw(),
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if ok == 0 {
            return Err(os("SetInformationJobObject"));
        }
        Ok(job)
    }

    /// Resumes the only thread of a process created with `CREATE_SUSPENDED`.
    fn resume_main_thread(pid: u32) -> Result<(), SupervisorError> {
        // SAFETY: plain snapshot call; the handle is owned below.
        let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
        let snap = OwnedHandle::new(snap).ok_or_else(|| os("CreateToolhelp32Snapshot"))?;
        // SAFETY: THREADENTRY32 is plain data; dwSize is set before use.
        let mut entry: THREADENTRY32 = unsafe { std::mem::zeroed() };
        entry.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
        let mut resumed = 0;
        // SAFETY: `snap` is a valid snapshot and `entry.dwSize` is set.
        let mut more = unsafe { Thread32First(snap.raw(), &mut entry) };
        while more != 0 {
            if entry.th32OwnerProcessID == pid {
                // SAFETY: plain OpenThread call; the handle is owned below.
                let t = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID) };
                let t = OwnedHandle::new(t).ok_or_else(|| os("OpenThread"))?;
                // SAFETY: `t` has THREAD_SUSPEND_RESUME access.
                if unsafe { ResumeThread(t.raw()) } == u32::MAX {
                    return Err(os("ResumeThread"));
                }
                resumed += 1;
            }
            // SAFETY: same snapshot and entry as above.
            more = unsafe { Thread32Next(snap.raw(), &mut entry) };
        }
        if resumed == 0 {
            return Err(SupervisorError::Launcher(
                "suspended child has no thread to resume".into(),
            ));
        }
        Ok(())
    }

    fn open_member(job: &OwnedHandle, pid: u32) -> Result<OwnedHandle, SupervisorError> {
        // SAFETY: plain OpenProcess call; the handle is owned below.
        let h = unsafe {
            OpenProcess(
                PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
                0,
                pid,
            )
        };
        let h = OwnedHandle::new(h).ok_or_else(|| os("OpenProcess"))?;
        let mut in_job = 0;
        // SAFETY: both handles are valid; `in_job` is writable.
        if unsafe { IsProcessInJob(h.raw(), job.raw(), &mut in_job) } == 0 {
            return Err(os("IsProcessInJob"));
        }
        if in_job == 0 {
            return Err(SupervisorError::Launcher(format!(
                "process {pid} is not in TRIMASEL's job"
            )));
        }
        Ok(h)
    }

    fn build_command(spec: &LaunchSpec) -> Command {
        let mut cmd = Command::new(&spec.program);
        cmd.args(&spec.args);
        let prefixes: Vec<String> = spec
            .env_remove_prefixes
            .iter()
            .map(|p| p.to_ascii_uppercase())
            .collect();
        for (key, _) in std::env::vars_os() {
            let upper = key.to_string_lossy().to_ascii_uppercase();
            if prefixes.iter().any(|p| upper.starts_with(p.as_str())) {
                cmd.env_remove(&key);
            }
        }
        for (k, v) in &spec.env_set {
            cmd.env(k, v);
        }
        cmd.stdin(Stdio::null()).stderr(Stdio::null());
        cmd.stdout(match spec.mode {
            LaunchMode::Launcher => Stdio::piped(),
            LaunchMode::Direct => Stdio::null(),
        });
        cmd
    }

    fn spawn_in_job(
        job: &OwnedHandle,
        mut command: Command,
        below_normal_priority: bool,
    ) -> Result<Child, SupervisorError> {
        let mut flags = CREATE_SUSPENDED | CREATE_NO_WINDOW;
        if below_normal_priority {
            flags |= BELOW_NORMAL_PRIORITY_CLASS;
        }
        let mut child = command
            .creation_flags(flags)
            .spawn()
            .map_err(|e| SupervisorError::Os {
                code: e.raw_os_error().unwrap_or(-1),
                context: "CreateProcessW",
            })?;
        let child_handle = child.as_raw_handle() as HANDLE;
        // SAFETY: both handles are valid; the child is still suspended.
        let started = if unsafe { AssignProcessToJobObject(job.raw(), child_handle) } == 0 {
            Err(os("AssignProcessToJobObject"))
        } else {
            Self::resume_main_thread(child.id())
        };
        if let Err(err) = started {
            // A helper shares the running server's job. End just this child.
            if child.kill().is_ok() {
                let _ = child.wait();
            }
            return Err(err);
        }
        Ok(child)
    }
}

impl ProcessSupervisor for JobObjectSupervisor {
    fn launch(&mut self, spec: &LaunchSpec) -> Result<Launched, SupervisorError> {
        self.shutdown();
        let job = Self::create_job()?;
        let child =
            Self::spawn_in_job(&job, Self::build_command(spec), spec.below_normal_priority)?;

        let main_pid = match spec.mode {
            LaunchMode::Direct => child.id(),
            LaunchMode::Launcher => {
                let output = crate::process::wait_for_launcher(child, spec.launch_timeout)?;
                let status = output.status;
                let text = String::from_utf8(output.stdout)
                    .map_err(|e| SupervisorError::Launcher(e.to_string()))?;
                if !status.success() {
                    return Err(SupervisorError::Launcher(format!(
                        "exit status {status}: {}",
                        text.trim()
                    )));
                }
                crate::process::parse_launcher_output(&text)?
            }
        };
        let main = Self::open_member(&job, main_pid)?;
        self.group = Some(Group {
            job,
            main: Some(main),
            main_pid,
        });
        Ok(Launched { main_pid })
    }

    fn spawn_helper(&self, command: Command) -> std::io::Result<Child> {
        let group = self
            .group
            .as_ref()
            .filter(|_| self.is_main_alive())
            .ok_or(std::io::ErrorKind::NotConnected)?;
        Self::spawn_in_job(&group.job, command, false).map_err(std::io::Error::other)
    }

    fn main_pid(&self) -> Option<u32> {
        self.group.as_ref().map(|g| g.main_pid)
    }

    fn is_main_alive(&self) -> bool {
        let Some(main) = self.group.as_ref().and_then(|g| g.main.as_ref()) else {
            return false;
        };
        // SAFETY: `main` has SYNCHRONIZE access.
        unsafe { WaitForSingleObject(main.raw(), 0) == WAIT_TIMEOUT }
    }

    fn member_pids(&self) -> Vec<u32> {
        let Some(group) = &self.group else {
            return Vec::new();
        };
        const MAX: usize = 256;
        #[repr(C)]
        struct List {
            header: JOBOBJECT_BASIC_PROCESS_ID_LIST,
            more: [usize; MAX],
        }
        // SAFETY: plain data; zero is valid.
        let mut list: List = unsafe { std::mem::zeroed() };
        // SAFETY: `list` is large enough for MAX + 1 entries and writable.
        let ok = unsafe {
            QueryInformationJobObject(
                group.job.raw(),
                JobObjectBasicProcessIdList,
                (&mut list as *mut List).cast(),
                std::mem::size_of::<List>() as u32,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Vec::new();
        }
        let n = list.header.NumberOfProcessIdsInList as usize;
        let first = list.header.ProcessIdList[0];
        std::iter::once(first)
            .chain(list.more.iter().copied())
            .take(n.min(MAX + 1))
            .map(|pid| pid as u32)
            .collect()
    }

    fn shutdown(&mut self) {
        if let Some(group) = self.group.take() {
            // SAFETY: `group.job` is a valid job handle.
            unsafe {
                TerminateJobObject(group.job.raw(), SHUTDOWN_EXIT_CODE);
            }
            if let Some(main) = &group.main {
                // Wait briefly so a restart does not race the old server's
                // pipe and profile lock.
                // SAFETY: `main` has SYNCHRONIZE access.
                unsafe {
                    WaitForSingleObject(main.raw(), 5_000);
                }
            }
            // Dropping `group` closes the job handle.
        }
    }
}

impl Drop for JobObjectSupervisor {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn cmd_exe() -> std::path::PathBuf {
        std::path::PathBuf::from(std::env::var_os("ComSpec").unwrap_or("cmd.exe".into()))
    }

    #[test]
    fn direct_child_is_in_job_and_ends_on_shutdown() {
        let mut sup = JobObjectSupervisor::new();
        let mut spec = LaunchSpec::new(cmd_exe(), LaunchMode::Direct);
        // `ping -n 30` keeps cmd.exe and a grandchild alive for ~30 s.
        spec.args = vec!["/c".into(), "ping -n 30 127.0.0.1 >nul".into()];
        let launched = sup.launch(&spec).unwrap();
        assert_eq!(sup.main_pid(), Some(launched.main_pid));
        assert!(sup.is_main_alive());
        // Wait for the grandchild (ping.exe) to join the job.
        let t0 = Instant::now();
        while sup.member_pids().len() < 2 && t0.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let members = sup.member_pids();
        assert!(members.contains(&launched.main_pid));
        assert!(
            members.len() >= 2,
            "grandchild inherited the job: {members:?}"
        );
        sup.shutdown();
        assert!(!sup.is_main_alive());
        assert!(sup.member_pids().is_empty());
    }

    #[test]
    fn helper_shares_the_active_job_and_ends_on_shutdown() {
        const STAGE: &str = "TRIMASEL_TEST_JOB_CHILD";
        const FILTER: &str = "helper_shares_the_active_job_and_ends_on_shutdown";
        if std::env::var_os(STAGE).is_some() {
            std::thread::sleep(Duration::from_secs(15));
            return;
        }
        let exe = std::env::current_exe().unwrap();
        let helper = || {
            let mut command = Command::new(&exe);
            command.arg(FILTER).env(STAGE, "helper");
            command.stdout(Stdio::null());
            command
        };
        let mut sup = JobObjectSupervisor::new();
        assert_eq!(
            sup.spawn_helper(helper()).unwrap_err().kind(),
            std::io::ErrorKind::NotConnected
        );
        let mut spec = LaunchSpec::new(&exe, LaunchMode::Direct);
        spec.args.push(FILTER.into());
        spec.env_set.push((STAGE.into(), "main".into()));
        let main = sup.launch(&spec).unwrap();
        assert!(
            sup.spawn_helper(Command::new(exe.join("absent.exe")))
                .is_err()
        );
        assert!(sup.is_main_alive());
        let mut child = sup.spawn_helper(helper()).unwrap();
        let members = sup.member_pids();
        assert_eq!(sup.main_pid(), Some(main.main_pid));
        assert!(members.contains(&main.main_pid) && members.contains(&child.id()));
        assert!(child.try_wait().unwrap().is_none());
        sup.shutdown();
        assert_eq!(
            child.wait().unwrap().code(),
            Some(SHUTDOWN_EXIT_CODE as i32)
        );
    }

    #[test]
    fn env_prefix_removal_and_set() {
        // Set inherited values only in a separate test process. Never dump
        // the caller's environment to a file or change it for parallel tests.
        const STAGE: &str = "TRIMASEL_TEST_ENV_STAGE";
        let exe = std::env::current_exe().unwrap();
        let mut command = match std::env::var(STAGE).as_deref() {
            Ok("probe") => {
                assert!(std::env::var_os("LLAMA_TRIMASEL_TEST").is_none());
                assert_eq!(std::env::var("MOZC_ZENZ_THREADS").unwrap(), "2");
                assert_eq!(std::env::var("LLAMAKEEP").unwrap(), "keep");
                return;
            }
            Ok("seed") => {
                let mut spec = LaunchSpec::new(exe, LaunchMode::Direct);
                spec.env_remove_prefixes = vec!["llama_".into(), "mozc_zenz_".into()];
                spec.env_set = vec![("MOZC_ZENZ_THREADS".into(), "2".into())];
                let mut probe = JobObjectSupervisor::build_command(&spec);
                probe.creation_flags(CREATE_NO_WINDOW).env(STAGE, "probe");
                probe.stdout(Stdio::piped()).stderr(Stdio::piped());
                probe
            }
            _ => {
                let mut seed = Command::new(exe);
                seed.env(STAGE, "seed")
                    .env("Llama_Trimasel_Test", "inherited")
                    .env("MOZC_ZENZ_THREADS", "99")
                    .env("LLAMAKEEP", "keep");
                seed
            }
        };
        let output = command.arg("env_prefix_removal_and_set").output().unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
    }
}
