use super::*;
use std::process::Command;

fn schema(owner: &str, nested: &str) -> String {
    format!(
        r#"
[[types]]
name = "u32"
kind = "primitive"
[[types]]
name = "Format"
kind = "struct"
generate_ffi = true
rust_owner = "{owner}"
fields = [{{ name = "frames", type = "u32" }}]
[[types]]
name = "Create"
kind = "callback"
generate_ffi = true
rust_owner = "{owner}"
returns = "u32"
fields = [{{ name = "format", type = "*const {nested}" }}]
[[types]]
name = "EngineTable"
kind = "struct"
generate_ffi = true
fields = [{{ name = "create", type = "Create" }}, {{ name = "format", type = "Format" }}]
"#
    )
}

#[test]
fn sdk_owns_the_same_callback_and_value_types_reexported_by_the_engine() {
    let model = ApiModel::load_str(&schema("audio_sdk", "Format")).unwrap();
    let directory = tempfile::tempdir().unwrap();
    let sdk = directory.path().join("sdk.rs");
    let generated = emit_rust_ffi_modules(&model)
        .remove("ffi_audio_sdk.rs")
        .unwrap();
    std::fs::write(&sdk, format!("#![no_std]\n{generated}")).unwrap();
    let library = directory.path().join("libaudio_sdk.rlib");
    let output = Command::new("rustc")
        .args([
            "--edition=2021",
            "--crate-type=rlib",
            "--crate-name=audio_sdk",
            "-Dwarnings",
        ])
        .arg(&sdk)
        .arg("-o")
        .arg(&library)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let engine = directory.path().join("engine.rs");
    std::fs::write(
        &engine,
        format!(
            "{}\n{}",
            emit_rust_ffi_types(&model),
            r#"
unsafe extern "C" fn create(format: *const audio_sdk::FfiFormat) -> u32 {
    (*format).frames
}
fn main() {
    let table = FfiEngineTable {
        create: Some(create), format: audio_sdk::FfiFormat { frames: 32 },
    };
    let callback: audio_sdk::FfiCreate = table.create;
    unsafe { assert_eq!(callback.unwrap()(&table.format), 32); }
}
"#
        ),
    )
    .unwrap();
    let binary = directory.path().join(if cfg!(windows) {
        "engine.exe"
    } else {
        "engine"
    });
    let output = Command::new("rustc")
        .args(["--edition=2021", "-Dwarnings", "--extern"])
        .arg(format!("audio_sdk={}", library.display()))
        .arg(&engine)
        .arg("-o")
        .arg(&binary)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let output = Command::new(binary).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn owned_types_cannot_reference_engine_types_or_escape_the_output_directory() {
    assert!(ApiModel::load_str(&schema("audio_sdk", "EngineTable")).is_err());
    assert!(ApiModel::load_str(&schema("../audio_sdk", "Format")).is_err());
}
