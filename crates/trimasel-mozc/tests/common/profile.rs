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
