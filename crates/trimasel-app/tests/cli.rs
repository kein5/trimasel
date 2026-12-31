//! Exercise only commands that exit before starting SteamVR, plus PE version
//! resource generation and metadata verification.

#[path = "../pe_version.rs"]
mod pe_version;

use std::collections::BTreeMap;
use std::process::Command;

#[test]
fn both_help_flags_describe_the_preview_and_version_commands() {
    for flag in ["--help", "-h"] {
        let out = Command::new(env!("CARGO_BIN_EXE_trimasel"))
            .arg(flag)
            .output()
            .unwrap();
        assert!(out.status.success());
        assert!(out.stderr.is_empty());
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(stdout.contains("--render-preview <dir>"));
        assert!(stdout.contains("--version"));
    }
}

#[test]
fn version_flags_print_the_package_version_and_reject_extra_arguments() {
    let expected = format!("TRIMASEL {}\n", env!("CARGO_PKG_VERSION"));
    for flag in ["--version", "-V"] {
        let out = Command::new(env!("CARGO_BIN_EXE_trimasel"))
            .arg(flag)
            .output()
            .unwrap();
        assert!(out.status.success());
        assert!(out.stderr.is_empty());
        assert_eq!(String::from_utf8(out.stdout).unwrap(), expected);

        let extra = Command::new(env!("CARGO_BIN_EXE_trimasel"))
            .args([flag, "extra"])
            .output()
            .unwrap();
        assert!(!extra.status.success());
        assert!(extra.stdout.is_empty());
        assert!(
            String::from_utf8(extra.stderr)
                .unwrap()
                .contains("--version takes no arguments")
        );
    }
}

fn read_u16(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap())
}

fn read_u32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn read_utf16_nul(bytes: &[u8], start: usize) -> (String, usize) {
    let mut units = Vec::new();
    let mut pos = start;
    loop {
        let unit = read_u16(bytes, pos);
        pos += 2;
        if unit == 0 {
            break;
        }
        units.push(unit);
    }
    (String::from_utf16(&units).unwrap(), pos)
}

fn align4(offset: usize) -> usize {
    (offset + 3) & !3
}

#[test]
fn coff_version_resource_encodes_valid_rsrc_and_version_info() {
    let license = include_str!("../../../LICENSE");
    let copyright = pe_version::legal_copyright_from_license(license).unwrap();
    let major: u16 = env!("CARGO_PKG_VERSION_MAJOR").parse().unwrap();
    let minor: u16 = env!("CARGO_PKG_VERSION_MINOR").parse().unwrap();
    let patch: u16 = env!("CARGO_PKG_VERSION_PATCH").parse().unwrap();
    let meta = pe_version::VersionMetadata {
        version: env!("CARGO_PKG_VERSION"),
        major,
        minor,
        patch,
        build: 0,
        prerelease: !env!("CARGO_PKG_VERSION_PRE").is_empty(),
        product_name: "TRIMASEL",
        file_description: "TRIMASEL - Japanese keyboard overlay for SteamVR",
        original_filename: "trimasel.exe",
        internal_name: "trimasel",
        legal_copyright: copyright,
    };

    let obj = pe_version::build_coff_version_resource(
        pe_version::CoffArch::from_cargo_arch("x86_64").unwrap(),
        &meta,
    );

    // Check machine & relocation type across all supported Windows targets.
    for (arch_name, expected_arch, expected_machine, expected_reloc) in [
        ("x86", pe_version::CoffArch::X86, 0x014C_u16, 0x0007_u16),
        (
            "x86_64",
            pe_version::CoffArch::X86_64,
            0x8664_u16,
            0x0003_u16,
        ),
        (
            "aarch64",
            pe_version::CoffArch::Aarch64,
            0xAA64_u16,
            0x0002_u16,
        ),
    ] {
        let parsed = pe_version::CoffArch::from_cargo_arch(arch_name).unwrap();
        assert_eq!(parsed, expected_arch);
        let arch_obj = pe_version::build_coff_version_resource(parsed, &meta);
        assert_eq!(read_u16(&arch_obj, 0), expected_machine);
        let arch_reloc_offset = read_u32(&arch_obj, 44) as usize;
        assert_eq!(read_u16(&arch_obj, arch_reloc_offset + 8), expected_reloc);
    }
    assert!(pe_version::CoffArch::from_cargo_arch("riscv64").is_err());

    // COFF header
    assert_eq!(read_u16(&obj, 0), 0x8664); // AMD64
    assert_eq!(read_u16(&obj, 2), 2); // 2 sections
    let symtab_offset = read_u32(&obj, 8) as usize;
    assert_eq!(read_u32(&obj, 12), 1); // 1 symbol

    // Section headers
    assert_eq!(&obj[20..28], b".rsrc$01");
    let rsrc01_size = read_u32(&obj, 36) as usize;
    let rsrc01_offset = read_u32(&obj, 40) as usize;
    let reloc_offset = read_u32(&obj, 44) as usize;
    assert_eq!(read_u16(&obj, 52), 1); // 1 relocation
    assert_eq!(&obj[60..68], b".rsrc$02");
    let rsrc02_size = read_u32(&obj, 76) as usize;
    let rsrc02_offset = read_u32(&obj, 80) as usize;

    // Resource directory tree inside .rsrc$01
    let rsrc01 = &obj[rsrc01_offset..rsrc01_offset + rsrc01_size];
    assert_eq!(read_u32(rsrc01, 16), 16); // RT_VERSION
    assert_eq!(read_u32(rsrc01, 40), 1); // VS_VERSION_INFO id
    assert_eq!(read_u32(rsrc01, 64), 0x0409); // en-US
    let payload_size = read_u32(rsrc01, 76) as usize;
    assert!(payload_size <= rsrc02_size);

    // Relocation patches IMAGE_RESOURCE_DATA_ENTRY.OffsetToData (offset 72)
    assert_eq!(read_u32(&obj, reloc_offset), 72);
    assert_eq!(read_u32(&obj, reloc_offset + 4), 0);
    assert_eq!(read_u16(&obj, reloc_offset + 8), 0x0003); // IMAGE_REL_AMD64_ADDR32NB

    // Symbol table entry $R000000 in section 2 (.rsrc$02)
    assert_eq!(&obj[symtab_offset..symtab_offset + 8], b"$R000000");
    assert_eq!(read_u32(&obj, symtab_offset + 8), 0);
    assert_eq!(
        i16::from_le_bytes(
            obj[symtab_offset + 12..symtab_offset + 14]
                .try_into()
                .unwrap()
        ),
        2
    );

    // Parse VS_VERSIONINFO payload inside .rsrc$02
    let payload = &obj[rsrc02_offset..rsrc02_offset + payload_size];
    assert_eq!(read_u16(payload, 0) as usize, payload_size);
    assert_eq!(read_u16(payload, 2), 52);
    assert_eq!(read_u16(payload, 4), 0);
    let (root_key, after_root_key) = read_utf16_nul(payload, 6);
    assert_eq!(root_key, "VS_VERSION_INFO");
    let ffi = align4(after_root_key);
    assert_eq!(read_u32(payload, ffi), 0xFEEF_04BD);
    let expected_ms = (u32::from(major) << 16) | u32::from(minor);
    let expected_ls = u32::from(patch) << 16;
    assert_eq!(read_u32(payload, ffi + 8), expected_ms);
    assert_eq!(read_u32(payload, ffi + 12), expected_ls);
    assert_eq!(read_u32(payload, ffi + 16), expected_ms);
    assert_eq!(read_u32(payload, ffi + 20), expected_ls);
    assert_eq!(
        read_u32(payload, ffi + 28),
        if meta.prerelease { 2 } else { 0 }
    );

    // Walk StringFileInfo -> 040904b0 -> String entries
    let sfi_start = align4(ffi + 52);
    let sfi_len = read_u16(payload, sfi_start) as usize;
    let (sfi_key, after_sfi_key) = read_utf16_nul(payload, sfi_start + 6);
    assert_eq!(sfi_key, "StringFileInfo");
    let st_start = align4(after_sfi_key);
    let st_len = read_u16(payload, st_start) as usize;
    let (st_key, after_st_key) = read_utf16_nul(payload, st_start + 6);
    assert_eq!(st_key, "040904b0");

    let mut entries = BTreeMap::new();
    let mut cursor = align4(after_st_key);
    let st_end = st_start + st_len;
    while cursor < st_end {
        let len = read_u16(payload, cursor) as usize;
        let val_units = read_u16(payload, cursor + 2) as usize;
        assert_eq!(read_u16(payload, cursor + 4), 1);
        let (key, after_key) = read_utf16_nul(payload, cursor + 6);
        let val_pos = align4(after_key);
        let (val, after_val) = read_utf16_nul(payload, val_pos);
        assert_eq!(after_val - val_pos, val_units * 2);
        assert_eq!(after_val - cursor, len);
        entries.insert(key, val);
        cursor = align4(cursor + len);
    }
    assert_eq!(entries["FileVersion"], env!("CARGO_PKG_VERSION"));
    assert_eq!(entries["ProductVersion"], env!("CARGO_PKG_VERSION"));
    assert_eq!(entries["ProductName"], "TRIMASEL");
    assert_eq!(
        entries["FileDescription"],
        "TRIMASEL - Japanese keyboard overlay for SteamVR"
    );
    assert_eq!(entries["OriginalFilename"], "trimasel.exe");
    assert_eq!(entries["InternalName"], "trimasel");
    assert_eq!(entries["LegalCopyright"], copyright);

    // Walk VarFileInfo -> Translation
    let vfi_start = align4(sfi_start + sfi_len);
    let (vfi_key, after_vfi_key) = read_utf16_nul(payload, vfi_start + 6);
    assert_eq!(vfi_key, "VarFileInfo");
    let var_start = align4(after_vfi_key);
    assert_eq!(read_u16(payload, var_start + 2), 4);
    assert_eq!(read_u16(payload, var_start + 4), 0);
    let (var_key, after_var_key) = read_utf16_nul(payload, var_start + 6);
    assert_eq!(var_key, "Translation");
    let trans_pos = align4(after_var_key);
    assert_eq!(read_u16(payload, trans_pos), 0x0409);
    assert_eq!(read_u16(payload, trans_pos + 2), 0x04B0);
}

#[test]
fn prerelease_flag_is_set_only_for_prerelease_versions() {
    let base = pe_version::VersionMetadata {
        version: "0.1.0",
        major: 0,
        minor: 1,
        patch: 0,
        build: 0,
        prerelease: false,
        product_name: "TRIMASEL",
        file_description: "TRIMASEL",
        original_filename: "trimasel.exe",
        internal_name: "trimasel",
        legal_copyright: "Copyright (c) 2026 Keisuke Namba",
    };
    let release = pe_version::build_version_info_payload(&base);
    let pre = pe_version::build_version_info_payload(&pe_version::VersionMetadata {
        version: "0.1.0-beta.1",
        prerelease: true,
        ..base
    });
    // VS_FIXEDFILEINFO starts at byte 40; dwFileFlags is at +28.
    assert_eq!(read_u32(&release, 40 + 28), 0);
    assert_eq!(read_u32(&pre, 40 + 28), 2);
}

#[cfg(windows)]
#[test]
fn windows_executable_embeds_file_version_info() {
    let out = Command::new("powershell.exe")
        .env("TRIMASEL_CHECK_EXE", env!("CARGO_BIN_EXE_trimasel"))
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; \
             $v = [System.Diagnostics.FileVersionInfo]::GetVersionInfo($env:TRIMASEL_CHECK_EXE); \
             \"FileVersion=$($v.FileVersion)\"; \
             \"ProductVersion=$($v.ProductVersion)\"; \
             \"ProductName=$($v.ProductName)\"; \
             \"FileDescription=$($v.FileDescription)\"; \
             \"OriginalFilename=$($v.OriginalFilename)\"; \
             \"InternalName=$($v.InternalName)\"; \
             \"LegalCopyright=$($v.LegalCopyright)\"; \
             \"FileMajorPart=$($v.FileMajorPart)\"; \
             \"FileMinorPart=$($v.FileMinorPart)\"; \
             \"FileBuildPart=$($v.FileBuildPart)\"; \
             \"FilePrivatePart=$($v.FilePrivatePart)\"",
        ])
        .output()
        .expect("run powershell.exe to inspect FileVersionInfo");
    assert!(
        out.status.success(),
        "powershell failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    let fields: BTreeMap<&str, &str> = stdout
        .lines()
        .filter_map(|line| line.trim_end_matches('\r').split_once('='))
        .collect();
    let copyright =
        pe_version::legal_copyright_from_license(include_str!("../../../LICENSE")).unwrap();
    assert_eq!(
        fields.get("FileVersion").copied(),
        Some(env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(
        fields.get("ProductVersion").copied(),
        Some(env!("CARGO_PKG_VERSION"))
    );
    assert_eq!(fields.get("ProductName").copied(), Some("TRIMASEL"));
    assert_eq!(
        fields.get("FileDescription").copied(),
        Some("TRIMASEL - Japanese keyboard overlay for SteamVR")
    );
    assert_eq!(
        fields.get("OriginalFilename").copied(),
        Some("trimasel.exe")
    );
    assert_eq!(fields.get("InternalName").copied(), Some("trimasel"));
    assert_eq!(fields.get("LegalCopyright").copied(), Some(copyright));
    assert_eq!(
        fields.get("FileMajorPart").copied(),
        Some(env!("CARGO_PKG_VERSION_MAJOR"))
    );
    assert_eq!(
        fields.get("FileMinorPart").copied(),
        Some(env!("CARGO_PKG_VERSION_MINOR"))
    );
    assert_eq!(
        fields.get("FileBuildPart").copied(),
        Some(env!("CARGO_PKG_VERSION_PATCH"))
    );
    assert_eq!(fields.get("FilePrivatePart").copied(), Some("0"));
}

#[test]
fn invalid_arguments_report_the_problem_on_stderr() {
    for (arg, reason) in [
        ("--render-preview", "--render-preview needs a folder"),
        ("--unknown", "unknown option --unknown"),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_trimasel"))
            .arg(arg)
            .output()
            .unwrap();
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
        assert!(String::from_utf8_lossy(&out.stderr).contains(reason));
    }
}

#[test]
fn preview_rejects_extra_arguments_before_creating_the_folder() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("preview-{}", std::process::id()));
    let out = Command::new(env!("CARGO_BIN_EXE_trimasel"))
        .arg("--render-preview")
        .arg(&dir)
        .arg("screens")
        .output()
        .unwrap();
    assert!(!dir.exists());
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("unexpected argument screens"));
}

#[test]
fn empty_preview_folder_does_not_write_to_the_working_directory() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("empty-preview-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_trimasel"))
        .current_dir(&dir)
        .args(["--render-preview", ""])
        .output()
        .unwrap();
    std::fs::remove_dir(&dir).expect("the working directory should stay empty");
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("--render-preview needs a folder"));
}

#[test]
fn review_rejects_extra_arguments_without_echoing_them() {
    for extra in ["確認用の文", "--render-preview", ""] {
        let out = Command::new(env!("CARGO_BIN_EXE_trimasel"))
            .args(["--astarot-review", extra])
            .output()
            .unwrap();
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
        let error = String::from_utf8(out.stderr).unwrap();
        assert!(error.contains("--astarot-review takes no arguments"));
        assert!(!error.contains("確認用の文"));
    }
}
