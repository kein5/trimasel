use std::path::{Path, PathBuf};

/// Only the process that reserved the folder may remove it.
pub struct TestProfile(pub PathBuf, Option<PathBuf>);

impl TestProfile {
    pub fn reserve(parent: &Path, name: &str) -> Self {
        std::fs::create_dir_all(parent).unwrap();
        for serial in 0..1000 {
            let root = parent.join(format!("{name}-{}-{serial}", std::process::id()));
            match std::fs::create_dir(&root) {
                Ok(()) => return Self(root.join("profile/mozc"), Some(root)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("cannot reserve {}: {e}", root.display()),
            }
        }
        panic!("no free profile for {name}");
    }

    /// Check while the server is running. Startup creates the directory
    /// before the server has written its endpoint.
    pub fn check_session(&self, pid: u32, endpoint: &str) -> Result<(), &'static str> {
        use prost::Message;
        use trimasel_mozc::{
            IPC_PROTOCOL_VERSION, ISOLATED_PIPE_PREFIX, proto::mozc::ipc::IpcPathInfo,
        };

        let bytes =
            std::fs::read(self.0.join("session.ipc")).map_err(|_| "cannot read session.ipc")?;
        let info = IpcPathInfo::decode(bytes.as_slice()).map_err(|_| "invalid session.ipc")?;
        if info.process_id != Some(pid) {
            return Err("session.ipc belongs to a different process");
        }
        if info.protocol_version != Some(IPC_PROTOCOL_VERSION) {
            return Err("unexpected session protocol version");
        }
        if info.key().is_empty()
            || format!("{ISOLATED_PIPE_PREFIX}{}.session", info.key()) != endpoint
        {
            return Err("session.ipc does not identify the active pipe");
        }
        Ok(())
    }

    pub fn borrowed(path: PathBuf) -> Self {
        Self(path, None)
    }
}

impl Drop for TestProfile {
    fn drop(&mut self) {
        if let Some(root) = &self.1 {
            let _ = std::fs::remove_dir_all(root);
        }
    }
}
