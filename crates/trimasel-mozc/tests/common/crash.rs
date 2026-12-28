use std::io::{self, BufRead};
use std::process::Child;
use std::sync::mpsc;
use std::time::Duration;

fn read_members(stdout: impl io::Read) -> io::Result<Vec<u32>> {
    for line in io::BufReader::new(stdout).lines() {
        // libtest can prefix the report with the helper's test name.
        if let Some((_, list)) = line?.split_once("PIDS=") {
            return list
                .trim()
                .split(',')
                .map(|pid| {
                    pid.parse::<u32>().ok().filter(|&p| p != 0).ok_or_else(|| {
                        io::Error::new(io::ErrorKind::InvalidData, "invalid helper PID")
                    })
                })
                .collect();
        }
    }
    Err(io::Error::new(
        io::ErrorKind::UnexpectedEof,
        "helper did not report its job members",
    ))
}

/// Stop and reap the helper even when its report is missing or malformed.
pub fn crash_host(child: &mut Child, timeout: Duration) -> io::Result<Vec<u32>> {
    let report = (|| {
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("missing helper pipe"))?;
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new().spawn(move || {
            let _ = tx.send(read_members(stdout));
        })?;
        rx.recv_timeout(timeout).map_err(|error| match error {
            mpsc::RecvTimeoutError::Timeout => {
                io::Error::new(io::ErrorKind::TimedOut, "helper report timed out")
            }
            mpsc::RecvTimeoutError::Disconnected => io::Error::other("helper reader stopped"),
        })?
    })();
    // A normal exit cannot demonstrate cleanup after a host crash.
    let stopped = match child.try_wait()? {
        Some(status) => Err(io::Error::other(format!("helper exited early: {status}"))),
        None => child.kill(),
    };
    child.wait()?;
    let members = report?;
    stopped?;
    Ok(members)
}
