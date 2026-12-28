//! Exercise the Windows bundle tests' profile ownership without a server.
#[path = "common/profile.rs"]
mod profile;

use profile::TestProfile;
use std::{fs, path::Path};

#[test]
fn overlapping_profiles_and_child_cleanup_leave_the_owner_intact() {
    let parent = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("profile-ownership-{}", std::process::id()));
    fs::create_dir(&parent).unwrap();
    let owner = TestProfile::reserve(&parent, "crash");
    fs::create_dir_all(&owner.0).unwrap();
    let marker = owner.0.join("marker");
    fs::write(&marker, "keep").unwrap();
    let other = TestProfile::reserve(&parent, "crash");
    assert_ne!(owner.0, other.0);
    drop(other);
    drop(TestProfile::borrowed(owner.0.clone()));
    assert_eq!(fs::read_to_string(&marker).unwrap(), "keep");
    drop(owner);
    fs::remove_dir(parent).expect("both owned roots should be gone");
}
