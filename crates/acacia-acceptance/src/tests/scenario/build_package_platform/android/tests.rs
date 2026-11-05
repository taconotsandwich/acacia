use super::*;
use goblin::elf::{
    dynamic::DF_1_PIE,
    header::{ELFCLASS64, ELFDATA2LSB, EM_AARCH64, ET_DYN},
    program_header::{PT_DYNAMIC, PT_INTERP, PT_LOAD},
    sym::{STB_GLOBAL, STT_FUNC, STV_DEFAULT},
};

const LOAD_HEADER_OFFSET: usize = 64;
const LOAD_FILE_SIZE_OFFSET: usize = LOAD_HEADER_OFFSET + 32;
const LOAD_MEMORY_SIZE_OFFSET: usize = LOAD_HEADER_OFFSET + 40;
const INTERPRETER_HEADER_OFFSET: usize = 176;
const DYNAMIC_OFFSET: usize = 256;
const STRING_TABLE_OFFSET: usize = 352;
const SYMBOL_TABLE_OFFSET: usize = 384;
const HASH_TABLE_OFFSET: usize = 432;
const EXPORTED_CODE_OFFSET: usize = 464;
fn write_u16(bytes: &mut [u8], offset: usize, value: u16) {
    bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn write_u32(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn write_u64(bytes: &mut [u8], offset: usize, value: u64) {
    bytes[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

fn write_program_header(
    bytes: &mut [u8],
    offset: usize,
    kind: u32,
    flags: u32,
    file_offset: u64,
    file_size: u64,
    memory_size: u64,
) {
    write_u32(bytes, offset, kind);
    write_u32(bytes, offset + 4, flags);
    write_u64(bytes, offset + 8, file_offset);
    write_u64(bytes, offset + 16, file_offset);
    write_u64(bytes, offset + 24, file_offset);
    write_u64(bytes, offset + 32, file_size);
    write_u64(bytes, offset + 40, memory_size);
    write_u64(bytes, offset + 48, 8);
}

fn write_dynamic_entry(bytes: &mut [u8], index: usize, tag: u64, value: u64) {
    let offset = DYNAMIC_OFFSET + index * 16;
    write_u64(bytes, offset, tag);
    write_u64(bytes, offset + 8, value);
}

fn crafted_shared_object(export_visibility: u8) -> Vec<u8> {
    let mut bytes = vec![0_u8; 480];
    bytes[..4].copy_from_slice(b"\x7fELF");
    bytes[4] = ELFCLASS64;
    bytes[5] = ELFDATA2LSB;
    bytes[6] = 1;
    write_u16(&mut bytes, 16, ET_DYN);
    write_u16(&mut bytes, 18, EM_AARCH64);
    write_u32(&mut bytes, 20, 1);
    write_u64(&mut bytes, 32, 64);
    write_u16(&mut bytes, 52, 64);
    write_u16(&mut bytes, 54, 56);
    write_u16(&mut bytes, 56, 2);

    let byte_length = u64::try_from(bytes.len()).unwrap();
    write_program_header(
        &mut bytes,
        LOAD_HEADER_OFFSET,
        PT_LOAD,
        5,
        0,
        byte_length,
        byte_length,
    );
    write_program_header(
        &mut bytes,
        120,
        PT_DYNAMIC,
        4,
        DYNAMIC_OFFSET as u64,
        96,
        96,
    );

    let string_table = format!("\0{NATIVE_ACTIVITY_ENTRY_EXPORT}\0");
    bytes[STRING_TABLE_OFFSET..STRING_TABLE_OFFSET + string_table.len()]
        .copy_from_slice(string_table.as_bytes());
    write_dynamic_entry(&mut bytes, 0, 5, STRING_TABLE_OFFSET as u64);
    write_dynamic_entry(&mut bytes, 1, 10, string_table.len() as u64);
    write_dynamic_entry(&mut bytes, 2, 6, SYMBOL_TABLE_OFFSET as u64);
    write_dynamic_entry(&mut bytes, 3, 11, 24);
    write_dynamic_entry(&mut bytes, 4, 4, HASH_TABLE_OFFSET as u64);
    write_dynamic_entry(&mut bytes, 5, 0, 0);

    let symbol = SYMBOL_TABLE_OFFSET + 24;
    write_u32(&mut bytes, symbol, 1);
    bytes[symbol + 4] = (STB_GLOBAL << 4) | STT_FUNC;
    bytes[symbol + 5] = export_visibility;
    write_u16(&mut bytes, symbol + 6, 1);
    write_u64(&mut bytes, symbol + 8, EXPORTED_CODE_OFFSET as u64);
    write_u64(&mut bytes, symbol + 16, 1);

    write_u32(&mut bytes, HASH_TABLE_OFFSET, 1);
    write_u32(&mut bytes, HASH_TABLE_OFFSET + 4, 2);
    write_u32(&mut bytes, HASH_TABLE_OFFSET + 8, 1);
    bytes[EXPORTED_CODE_OFFSET] = 0xc0;
    bytes
}

fn inspect_control(bytes: &[u8]) -> Result<(), String> {
    require_aarch64_runtime_shared_object(bytes, "control", NATIVE_ACTIVITY_ENTRY_EXPORT)
}

#[test]
fn local_properties_value_keeps_macos_paths_and_escapes_windows_paths() {
    assert_eq!(
        encode_java_properties_value("~/Library/Android/sdk"),
        "~/Library/Android/sdk"
    );
    let windows = r"C:\Users\someone\AppData\Local\Android\Sdk";
    let encoded = encode_java_properties_value(windows);
    assert_eq!(encoded, r"C\:\\Users\\someone\\AppData\\Local\\Android\\Sdk");
    assert_ne!(encoded, windows);
    assert_eq!(
        encode_java_properties_value(" leading:=#!"),
        r"\ leading\:\=\#\!"
    );
}

#[test]
fn android_oracle_accepts_a_crafted_loadable_arm64_shared_library_shape() {
    inspect_control(&crafted_shared_object(STV_DEFAULT)).unwrap();
}

#[test]
fn android_oracle_rejects_fake_and_wrong_architecture_libraries() {
    assert!(
        inspect_control(b"fake-runtime")
            .unwrap_err()
            .contains("not a parseable ELF object")
    );

    let mut x86_64 = crafted_shared_object(STV_DEFAULT);
    write_u16(&mut x86_64, 18, 62);
    assert!(
        inspect_control(&x86_64)
            .unwrap_err()
            .contains("not a little-endian ELF64 AArch64 dynamic object")
    );
}

#[test]
fn android_oracle_rejects_interpreter_bearing_pie() {
    let mut interpreted = crafted_shared_object(STV_DEFAULT);
    write_u16(&mut interpreted, 56, 3);
    write_program_header(
        &mut interpreted,
        INTERPRETER_HEADER_OFFSET,
        PT_INTERP,
        4,
        240,
        8,
        8,
    );
    interpreted[240..248].copy_from_slice(b"/ld.so\0\0");

    assert!(
        inspect_control(&interpreted)
            .unwrap_err()
            .contains("PIE/interpreter-bearing object")
    );

    let mut flagged_pie = crafted_shared_object(STV_DEFAULT);
    write_dynamic_entry(
        &mut flagged_pie,
        3,
        goblin::elf::dynamic::DT_FLAGS_1,
        DF_1_PIE,
    );
    assert!(
        inspect_control(&flagged_pie)
            .unwrap_err()
            .contains("PIE/interpreter-bearing object")
    );
}

#[test]
fn android_oracle_rejects_hidden_dynamic_export() {
    let hidden = crafted_shared_object(goblin::elf::sym::STV_HIDDEN);
    assert!(
        inspect_control(&hidden)
            .unwrap_err()
            .contains("no mapped exported function")
    );
}

#[test]
fn android_oracle_rejects_invalid_load_file_ranges() {
    let mut out_of_file = crafted_shared_object(STV_DEFAULT);
    let out_of_file_size = u64::try_from(out_of_file.len()).unwrap() + 1;
    write_u64(&mut out_of_file, LOAD_FILE_SIZE_OFFSET, out_of_file_size);
    write_u64(&mut out_of_file, LOAD_MEMORY_SIZE_OFFSET, out_of_file_size);
    assert!(
        inspect_control(&out_of_file)
            .unwrap_err()
            .contains("file range extends past the object bytes")
    );

    let mut file_larger_than_memory = crafted_shared_object(STV_DEFAULT);
    write_u64(&mut file_larger_than_memory, LOAD_FILE_SIZE_OFFSET, 480);
    write_u64(&mut file_larger_than_memory, LOAD_MEMORY_SIZE_OFFSET, 479);
    assert!(
        inspect_control(&file_larger_than_memory)
            .unwrap_err()
            .contains("file size exceeds its memory size")
    );
}

#[test]
fn android_projector_publishes_build_and_artifact_failures_as_mismatches() {
    let root = tempfile::tempdir().unwrap();
    let artifact = PlatformBuildArtifact {
        schema: super::super::artifact::RESULT_SCHEMA.to_owned(),
        version: super::super::artifact::RESULT_VERSION,
        case: PlatformBuildCase::AndroidRelease,
        toolchain_probe_id: "android-test".to_owned(),
        toolchain_executable_identity: "sha256:test".to_owned(),
        android_sdk_root: Some("/reviewed/android-sdk".to_owned()),
        rust_target: "aarch64-linux-android".to_owned(),
        profile: "release".to_owned(),
        build_error: Some("platform release build failed: linker error".to_owned()),
        build_root: BUILD_ROOT.to_owned(),
        linked_root: LINKED_ROOT.to_owned(),
        bundle_root: BUNDLE_ROOT.to_owned(),
        linked_files: Vec::new(),
        bundle_files: Vec::new(),
        observations: None,
    };

    let PlatformBuildObservations::Android {
        gradle_project,
        runtime_library_machine,
        runtime_library_provenance,
        staging_provenance,
    } = project_android_release(root.path(), &artifact)
    else {
        unreachable!()
    };

    assert_eq!(
        gradle_project,
        "platform release build failed: linker error"
    );
    assert!(
        runtime_library_machine.contains("missing"),
        "{runtime_library_machine}"
    );
    assert!(
        runtime_library_provenance.contains("missing"),
        "{runtime_library_provenance}"
    );
    assert_eq!(
        staging_provenance,
        "platform release build failed: linker error"
    );
}

#[test]
fn android_tool_pins_resolve_from_this_checkout() {
    let (compile_sdk, compile_sdk_minor, build_tools) = android_tool_pins().unwrap();
    assert!(compile_sdk.parse::<u32>().is_ok(), "{compile_sdk}");
    assert!(
        compile_sdk_minor.parse::<u32>().is_ok(),
        "{compile_sdk_minor}"
    );
    assert!(!build_tools.is_empty());
}
