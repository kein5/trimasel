//! Test desktop IME observations with synthetic data only.
#[path = "common/snapshot.rs"]
mod snapshot;

use snapshot::snapshot;
use std::{fs, path::Path};

#[test]
fn distinguish_absent_empty_changed_and_unreadable_profiles() {
    let base =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("snapshot-{}", std::process::id()));
    fs::create_dir(&base).unwrap();
    let root = base.join("profile");
    assert!(snapshot(&root).unwrap().is_none());
    fs::create_dir(&root).unwrap();
    assert!(snapshot(&root).unwrap().unwrap().is_empty());
    let sub = root.join("nested");
    fs::create_dir(&sub).unwrap();
    let file = sub.join("marker");
    fs::write(&file, b"before").unwrap();
    let before = snapshot(&root).unwrap();
    assert_eq!(snapshot(&root).unwrap(), before);
    fs::write(&file, b"new size").unwrap();
    assert_ne!(snapshot(&root).unwrap(), before);
    // A regular file cannot be enumerated, even by a privileged test runner.
    assert!(snapshot(&file).is_err());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let permissions = fs::metadata(&sub).unwrap().permissions();
        fs::set_permissions(&sub, fs::Permissions::from_mode(0o000)).unwrap();
        let denied = fs::read_dir(&sub).is_err();
        let result = snapshot(&root);
        fs::set_permissions(&sub, permissions).unwrap();
        if denied {
            assert_eq!(
                result.unwrap_err().kind(),
                std::io::ErrorKind::PermissionDenied
            );
        }
    }
    fs::remove_dir_all(base).unwrap();
}
