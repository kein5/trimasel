//! Regenerates the prost code for the vendored Mozc protocol files.
//!
//! Needs `PROTOC` pointing at protoc 34.1 (the version pinned by Mozkey's
//! `MODULE.bazel`). Run from the repository root.

use std::path::Path;

fn main() -> std::io::Result<()> {
    let root = Path::new("crates/trimasel-mozc");
    let proto = root.join("proto");
    let out = root.join("src/proto");
    std::fs::create_dir_all(&out)?;
    let files = [
        "protocol/commands.proto",
        "protocol/config.proto",
        "protocol/candidate_window.proto",
        "protocol/engine_builder.proto",
        "protocol/user_dictionary_storage.proto",
        "ipc/ipc.proto",
    ]
    .map(|f| proto.join(f));
    prost_build::Config::new()
        .out_dir(&out)
        .compile_protos(&files, &[&proto])?;
    println!("generated into {}", out.display());
    Ok(())
}
