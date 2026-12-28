//! Embeds Windows PE `VS_VERSIONINFO` (`FileVersionInfo`) into `trimasel.exe`
//! using the workspace version from Cargo metadata.

#[path = "pe_version.rs"]
mod pe_version;

use std::env;
use std::fs;
use std::path::PathBuf;

use pe_version::{
    CoffArch, VersionMetadata, build_coff_version_resource, legal_copyright_from_license,
};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=pe_version.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=../../Cargo.toml");
    println!("cargo:rerun-if-changed=../../LICENSE");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let arch = CoffArch::from_cargo_arch(
        &env::var("CARGO_CFG_TARGET_ARCH").expect("CARGO_CFG_TARGET_ARCH is set"),
    )
    .expect("supported Windows architecture");
    let version = env::var("CARGO_PKG_VERSION").expect("CARGO_PKG_VERSION is set");
    let major: u16 = env::var("CARGO_PKG_VERSION_MAJOR")
        .expect("CARGO_PKG_VERSION_MAJOR is set")
        .parse()
        .expect("CARGO_PKG_VERSION_MAJOR fits in u16");
    let minor: u16 = env::var("CARGO_PKG_VERSION_MINOR")
        .expect("CARGO_PKG_VERSION_MINOR is set")
        .parse()
        .expect("CARGO_PKG_VERSION_MINOR fits in u16");
    let patch: u16 = env::var("CARGO_PKG_VERSION_PATCH")
        .expect("CARGO_PKG_VERSION_PATCH is set")
        .parse()
        .expect("CARGO_PKG_VERSION_PATCH fits in u16");
    let prerelease = !env::var("CARGO_PKG_VERSION_PRE")
        .unwrap_or_default()
        .is_empty();

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let license_text =
        fs::read_to_string(manifest_dir.join("../../LICENSE")).expect("read repository LICENSE");
    let legal_copyright =
        legal_copyright_from_license(&license_text).expect("find copyright line in LICENSE");

    let meta = VersionMetadata {
        version: &version,
        major,
        minor,
        patch,
        build: 0,
        prerelease,
        product_name: "TRIMASEL",
        file_description: "TRIMASEL - Japanese keyboard overlay for SteamVR",
        original_filename: "trimasel.exe",
        internal_name: "trimasel",
        legal_copyright,
    };

    let obj = build_coff_version_resource(arch, &meta);
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR is set"));
    let obj_path = out_dir.join("trimasel_version.obj");
    fs::write(&obj_path, obj).expect("write trimasel_version.obj");
    println!("cargo:rustc-link-arg-bin=trimasel={}", obj_path.display());
}
