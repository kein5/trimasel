//! Pure-Rust generator for a Windows COFF `.rsrc` object containing a
//! `VS_VERSIONINFO` (`RT_VERSION`) resource.
//!
//! Used by `build.rs` so `trimasel.exe` embeds `FileVersionInfo` derived
//! directly from Cargo's package version without adding external build
//! dependencies or requiring `rc.exe` on `PATH`.

const RT_VERSION: u32 = 16;
const VS_VERSION_INFO_ID: u32 = 1;
const LANG_EN_US: u16 = 0x0409;
const CP_UNICODE: u16 = 0x04B0;

const VS_FFI_SIGNATURE: u32 = 0xFEEF_04BD;
const VS_FFI_STRUCVERSION: u32 = 0x0001_0000;
const VS_FFI_FILEFLAGSMASK: u32 = 0x0000_003F;
const VS_FF_PRERELEASE: u32 = 0x0000_0002;
const VOS_NT_WINDOWS32: u32 = 0x0004_0004;
const VFT_APP: u32 = 0x0000_0001;
const VFT2_UNKNOWN: u32 = 0x0000_0000;

const IMAGE_FILE_MACHINE_I386: u16 = 0x014C;
const IMAGE_FILE_MACHINE_AMD64: u16 = 0x8664;
const IMAGE_FILE_MACHINE_ARM64: u16 = 0xAA64;

const IMAGE_REL_I386_DIR32NB: u16 = 0x0007;
const IMAGE_REL_AMD64_ADDR32NB: u16 = 0x0003;
const IMAGE_REL_ARM64_ADDR32NB: u16 = 0x0002;

const IMAGE_SCN_CNT_INITIALIZED_DATA: u32 = 0x0000_0040;
const IMAGE_SCN_MEM_READ: u32 = 0x4000_0000;
const IMAGE_SCN_ALIGN_4BYTES: u32 = 0x0030_0000;
const IMAGE_SCN_ALIGN_8BYTES: u32 = 0x0040_0000;
const IMAGE_SYM_CLASS_STATIC: u8 = 3;

/// Target architecture for the COFF object header and resource relocation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoffArch {
    X86,
    X86_64,
    Aarch64,
}

impl CoffArch {
    pub fn from_cargo_arch(arch: &str) -> Result<Self, String> {
        match arch {
            "x86" => Ok(Self::X86),
            "x86_64" => Ok(Self::X86_64),
            "aarch64" => Ok(Self::Aarch64),
            other => Err(format!(
                "unsupported Windows target arch for PE version info: {other}"
            )),
        }
    }

    fn machine(self) -> u16 {
        match self {
            Self::X86 => IMAGE_FILE_MACHINE_I386,
            Self::X86_64 => IMAGE_FILE_MACHINE_AMD64,
            Self::Aarch64 => IMAGE_FILE_MACHINE_ARM64,
        }
    }

    fn addr32nb_reloc(self) -> u16 {
        match self {
            Self::X86 => IMAGE_REL_I386_DIR32NB,
            Self::X86_64 => IMAGE_REL_AMD64_ADDR32NB,
            Self::Aarch64 => IMAGE_REL_ARM64_ADDR32NB,
        }
    }
}

/// Metadata embedded in `trimasel.exe`'s `VS_VERSIONINFO` resource.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionMetadata<'a> {
    pub version: &'a str,
    pub major: u16,
    pub minor: u16,
    pub patch: u16,
    pub build: u16,
    pub prerelease: bool,
    pub product_name: &'a str,
    pub file_description: &'a str,
    pub original_filename: &'a str,
    pub internal_name: &'a str,
    pub legal_copyright: &'a str,
}

/// Extracts the legal copyright line from the repository `LICENSE` text.
pub fn legal_copyright_from_license(license: &str) -> Result<&str, String> {
    license
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with("Copyright "))
        .ok_or_else(|| "LICENSE does not contain a Copyright line".to_owned())
}

fn push_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn align4(out: &mut Vec<u8>) {
    let rem = out.len() % 4;
    if rem != 0 {
        out.resize(out.len() + (4 - rem), 0);
    }
}

fn push_utf16_nul(out: &mut Vec<u8>, text: &str) -> u16 {
    let mut units: usize = 0;
    for unit in text.encode_utf16() {
        push_u16(out, unit);
        units += 1;
    }
    push_u16(out, 0);
    units += 1;
    u16::try_from(units).expect("version string fits in u16 UTF-16 code units")
}

fn finish_block_length(out: &mut [u8], start: usize) {
    let len = u16::try_from(out.len() - start).expect("version block fits in u16 bytes");
    out[start..start + 2].copy_from_slice(&len.to_le_bytes());
}

fn encode_string_entry(key: &str, value: &str) -> Vec<u8> {
    let mut out = Vec::new();
    push_u16(&mut out, 0); // wLength (patched at end)
    let value_len_pos = out.len();
    push_u16(&mut out, 0); // wValueLength in UTF-16 code units (including NUL)
    push_u16(&mut out, 1); // wType = text
    let _ = push_utf16_nul(&mut out, key);
    align4(&mut out);
    let value_units = push_utf16_nul(&mut out, value);
    out[value_len_pos..value_len_pos + 2].copy_from_slice(&value_units.to_le_bytes());
    finish_block_length(&mut out, 0);
    out
}

fn encode_string_table(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut out = Vec::new();
    push_u16(&mut out, 0); // wLength
    push_u16(&mut out, 0); // wValueLength
    push_u16(&mut out, 1); // wType = text
    let _ = push_utf16_nul(&mut out, &format!("{LANG_EN_US:04x}{CP_UNICODE:04x}"));
    for (key, value) in entries {
        align4(&mut out);
        out.extend_from_slice(&encode_string_entry(key, value));
    }
    finish_block_length(&mut out, 0);
    out
}

fn encode_string_file_info(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut out = Vec::new();
    push_u16(&mut out, 0); // wLength
    push_u16(&mut out, 0); // wValueLength
    push_u16(&mut out, 1); // wType = text
    let _ = push_utf16_nul(&mut out, "StringFileInfo");
    align4(&mut out);
    out.extend_from_slice(&encode_string_table(entries));
    finish_block_length(&mut out, 0);
    out
}

fn encode_var_file_info() -> Vec<u8> {
    let mut var = Vec::new();
    push_u16(&mut var, 0); // wLength
    push_u16(&mut var, 4); // wValueLength = 4 bytes (lang + codepage)
    push_u16(&mut var, 0); // wType = binary
    let _ = push_utf16_nul(&mut var, "Translation");
    align4(&mut var);
    push_u16(&mut var, LANG_EN_US);
    push_u16(&mut var, CP_UNICODE);
    finish_block_length(&mut var, 0);

    let mut out = Vec::new();
    push_u16(&mut out, 0); // wLength
    push_u16(&mut out, 0); // wValueLength
    push_u16(&mut out, 1); // wType = text
    let _ = push_utf16_nul(&mut out, "VarFileInfo");
    align4(&mut out);
    out.extend_from_slice(&var);
    finish_block_length(&mut out, 0);
    out
}

/// Builds the raw `VS_VERSIONINFO` resource payload.
pub fn build_version_info_payload(meta: &VersionMetadata<'_>) -> Vec<u8> {
    let mut out = Vec::new();
    push_u16(&mut out, 0); // wLength
    push_u16(&mut out, 52); // wValueLength = sizeof(VS_FIXEDFILEINFO)
    push_u16(&mut out, 0); // wType = binary
    let _ = push_utf16_nul(&mut out, "VS_VERSION_INFO");
    align4(&mut out);

    let version_ms = (u32::from(meta.major) << 16) | u32::from(meta.minor);
    let version_ls = (u32::from(meta.patch) << 16) | u32::from(meta.build);
    let flags = if meta.prerelease { VS_FF_PRERELEASE } else { 0 };

    // VS_FIXEDFILEINFO (13 x u32 = 52 bytes)
    push_u32(&mut out, VS_FFI_SIGNATURE);
    push_u32(&mut out, VS_FFI_STRUCVERSION);
    push_u32(&mut out, version_ms);
    push_u32(&mut out, version_ls);
    push_u32(&mut out, version_ms);
    push_u32(&mut out, version_ls);
    push_u32(&mut out, VS_FFI_FILEFLAGSMASK);
    push_u32(&mut out, flags);
    push_u32(&mut out, VOS_NT_WINDOWS32);
    push_u32(&mut out, VFT_APP);
    push_u32(&mut out, VFT2_UNKNOWN);
    push_u32(&mut out, 0); // dwFileDateMS
    push_u32(&mut out, 0); // dwFileDateLS

    let entries = [
        ("FileDescription", meta.file_description),
        ("FileVersion", meta.version),
        ("InternalName", meta.internal_name),
        ("LegalCopyright", meta.legal_copyright),
        ("OriginalFilename", meta.original_filename),
        ("ProductName", meta.product_name),
        ("ProductVersion", meta.version),
    ];

    align4(&mut out);
    out.extend_from_slice(&encode_string_file_info(&entries));
    align4(&mut out);
    out.extend_from_slice(&encode_var_file_info());
    finish_block_length(&mut out, 0);
    out
}

/// Builds a two-section (`.rsrc$01` + `.rsrc$02`) Windows COFF `.obj` file
/// containing a single `RT_VERSION` (`VS_VERSION_INFO`) resource.
pub fn build_coff_version_resource(arch: CoffArch, meta: &VersionMetadata<'_>) -> Vec<u8> {
    let payload = build_version_info_payload(meta);
    let payload_size = u32::try_from(payload.len()).expect("version payload fits in u32");

    // .rsrc$01: 3-level resource directory (Type=16 -> Name=1 -> Lang=0x0409)
    // followed by one IMAGE_RESOURCE_DATA_ENTRY (total 88 bytes).
    let mut rsrc01 = Vec::with_capacity(88);
    // Level 1: Type directory (offset 0)
    push_u32(&mut rsrc01, 0); // Characteristics
    push_u32(&mut rsrc01, 0); // TimeDateStamp
    push_u16(&mut rsrc01, 0); // MajorVersion
    push_u16(&mut rsrc01, 0); // MinorVersion
    push_u16(&mut rsrc01, 0); // NumberOfNamedEntries
    push_u16(&mut rsrc01, 1); // NumberOfIdEntries
    push_u32(&mut rsrc01, RT_VERSION);
    push_u32(&mut rsrc01, 0x8000_0000 | 24);
    // Level 2: Name/ID directory (offset 24)
    push_u32(&mut rsrc01, 0);
    push_u32(&mut rsrc01, 0);
    push_u16(&mut rsrc01, 0);
    push_u16(&mut rsrc01, 0);
    push_u16(&mut rsrc01, 0);
    push_u16(&mut rsrc01, 1);
    push_u32(&mut rsrc01, VS_VERSION_INFO_ID);
    push_u32(&mut rsrc01, 0x8000_0000 | 48);
    // Level 3: Language directory (offset 48)
    push_u32(&mut rsrc01, 0);
    push_u32(&mut rsrc01, 0);
    push_u16(&mut rsrc01, 0);
    push_u16(&mut rsrc01, 0);
    push_u16(&mut rsrc01, 0);
    push_u16(&mut rsrc01, 1);
    push_u32(&mut rsrc01, u32::from(LANG_EN_US));
    push_u32(&mut rsrc01, 72);
    // IMAGE_RESOURCE_DATA_ENTRY (offset 72)
    let data_rva_offset = u32::try_from(rsrc01.len()).expect("offset fits in u32");
    push_u32(&mut rsrc01, 0); // OffsetToData (patched via ADDR32NB relocation)
    push_u32(&mut rsrc01, payload_size);
    push_u32(&mut rsrc01, 0); // CodePage
    push_u32(&mut rsrc01, 0); // Reserved
    debug_assert_eq!(rsrc01.len(), 88);

    // .rsrc$02: raw payload padded to an 8-byte boundary.
    let mut rsrc02 = payload;
    let rem = rsrc02.len() % 8;
    if rem != 0 {
        rsrc02.resize(rsrc02.len() + (8 - rem), 0);
    }

    let coff_header_size: u32 = 20;
    let section_header_size: u32 = 40;
    let rsrc01_raw_offset = coff_header_size + 2 * section_header_size; // 100
    let rsrc01_raw_size = u32::try_from(rsrc01.len()).expect("rsrc01 fits in u32");
    let rsrc01_reloc_offset = rsrc01_raw_offset + rsrc01_raw_size; // 188
    let reloc_size: u32 = 10;
    let rsrc02_raw_offset = rsrc01_reloc_offset + reloc_size; // 198
    let rsrc02_raw_size = u32::try_from(rsrc02.len()).expect("rsrc02 fits in u32");
    let symtab_offset = rsrc02_raw_offset + rsrc02_raw_size;

    let mut obj = Vec::with_capacity(symtab_offset as usize + 18 + 4);

    // IMAGE_FILE_HEADER (20 bytes)
    push_u16(&mut obj, arch.machine());
    push_u16(&mut obj, 2); // NumberOfSections
    push_u32(&mut obj, 0); // TimeDateStamp
    push_u32(&mut obj, symtab_offset);
    push_u32(&mut obj, 1); // NumberOfSymbols
    push_u16(&mut obj, 0); // SizeOfOptionalHeader
    push_u16(&mut obj, 0); // Characteristics

    // Section 1: .rsrc$01 (40 bytes)
    obj.extend_from_slice(b".rsrc$01");
    push_u32(&mut obj, 0); // VirtualSize
    push_u32(&mut obj, 0); // VirtualAddress
    push_u32(&mut obj, rsrc01_raw_size);
    push_u32(&mut obj, rsrc01_raw_offset);
    push_u32(&mut obj, rsrc01_reloc_offset);
    push_u32(&mut obj, 0); // PointerToLinenumbers
    push_u16(&mut obj, 1); // NumberOfRelocations
    push_u16(&mut obj, 0); // NumberOfLinenumbers
    push_u32(
        &mut obj,
        IMAGE_SCN_CNT_INITIALIZED_DATA | IMAGE_SCN_MEM_READ | IMAGE_SCN_ALIGN_4BYTES,
    );

    // Section 2: .rsrc$02 (40 bytes)
    obj.extend_from_slice(b".rsrc$02");
    push_u32(&mut obj, 0); // VirtualSize
    push_u32(&mut obj, 0); // VirtualAddress
    push_u32(&mut obj, rsrc02_raw_size);
    push_u32(&mut obj, rsrc02_raw_offset);
    push_u32(&mut obj, 0); // PointerToRelocations
    push_u32(&mut obj, 0); // PointerToLinenumbers
    push_u16(&mut obj, 0); // NumberOfRelocations
    push_u16(&mut obj, 0); // NumberOfLinenumbers
    push_u32(
        &mut obj,
        IMAGE_SCN_CNT_INITIALIZED_DATA | IMAGE_SCN_MEM_READ | IMAGE_SCN_ALIGN_8BYTES,
    );

    // .rsrc$01 raw data + 1 relocation (10 bytes)
    obj.extend_from_slice(&rsrc01);
    push_u32(&mut obj, data_rva_offset);
    push_u32(&mut obj, 0); // SymbolTableIndex -> $R000000
    push_u16(&mut obj, arch.addr32nb_reloc());

    // .rsrc$02 raw data
    obj.extend_from_slice(&rsrc02);

    // Symbol table: $R000000 at section 2 (.rsrc$02), offset 0 (18 bytes)
    obj.extend_from_slice(b"$R000000");
    push_u32(&mut obj, 0); // Value
    obj.extend_from_slice(&2_i16.to_le_bytes()); // SectionNumber (1-based: .rsrc$02)
    push_u16(&mut obj, 0); // Type
    obj.push(IMAGE_SYM_CLASS_STATIC);
    obj.push(0); // NumberOfAuxSymbols

    // Empty string table (4 bytes)
    push_u32(&mut obj, 4);

    obj
}
