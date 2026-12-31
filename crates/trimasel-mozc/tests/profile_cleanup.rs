//! Exercise the Windows bundle tests' profile handling without a server.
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

#[test]
fn only_the_selected_server_and_pipe_match_a_live_profile() {
    use prost::Message;
    use trimasel_mozc::{
        IPC_PROTOCOL_VERSION, ISOLATED_PIPE_PREFIX, proto::mozc::ipc::IpcPathInfo,
    };

    let profile = TestProfile::reserve(Path::new(env!("CARGO_TARGET_TMPDIR")), "session");
    fs::create_dir_all(&profile.0).unwrap();
    let path = profile.0.join("session.ipc");
    let pipe = format!("{ISOLATED_PIPE_PREFIX}example.session");
    let check = || profile.check_session(42, &pipe);
    assert!(check().is_err(), "an empty folder is not a server session");
    fs::write(&path, [0x80]).unwrap();
    assert!(check().is_err());

    let mut info = IpcPathInfo {
        protocol_version: Some(IPC_PROTOCOL_VERSION),
        process_id: Some(42),
        key: Some("example".into()),
        ..Default::default()
    };
    fs::write(&path, info.encode_to_vec()).unwrap();
    check().unwrap();
    assert!(profile.check_session(17, &pipe).is_err());
    let desktop = r"\\.\pipe\mozc.example.session";
    let other = format!("{ISOLATED_PIPE_PREFIX}other.session");
    assert!(profile.check_session(42, desktop).is_err());
    assert!(profile.check_session(42, &other).is_err());

    info.protocol_version = None;
    fs::write(&path, info.encode_to_vec()).unwrap();
    assert!(check().is_err());
    info.protocol_version = Some(IPC_PROTOCOL_VERSION);
    info.key = None;
    fs::write(&path, info.encode_to_vec()).unwrap();
    let empty = format!("{ISOLATED_PIPE_PREFIX}.session");
    assert!(profile.check_session(42, &empty).is_err());
}
