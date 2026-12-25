use super::*;

#[test]
fn locked_wasm_bindgen_requires_one_exact_version() {
    let lock = r#"
version = 4

[[package]]
name = "wasm-bindgen"
version = "0.2.126"
"#;
    assert_eq!(locked_wasm_bindgen_version(lock).unwrap(), "0.2.126");
    assert!(locked_wasm_bindgen_version("version = 4").is_err());
    assert!(
        locked_wasm_bindgen_version(
            r#"
version = 4
[[package]]
name = "wasm-bindgen"
version = "0.2.125"
[[package]]
name = "wasm-bindgen"
version = "0.2.126"
"#
        )
        .is_err()
    );
}

#[test]
fn artifact_commands_reject_positional_arguments() {
    assert!(require_no_args("wasm-bindgen", &[]).is_ok());
    assert!(require_no_args("wasm-bindgen", &["extra".to_owned()]).is_err());
}

#[cfg(unix)]
#[test]
fn validate_wasm_bindgen_distinguishes_non_zero_exit_from_version_mismatch() {
    let directory = tempfile::tempdir().unwrap();
    let script = directory.path().join("wasm-bindgen");

    acacia_process_supervisor::write_executable(&script, b"#!/bin/sh\necho 'wasm-bindgen 0.2.126'\n".as_slice())
        .unwrap();
    assert!(validate_wasm_bindgen(&script, "0.2.126").is_ok());

    let mismatch = validate_wasm_bindgen(&script, "0.2.127");
    let Err(WasmBindgenError::VersionMismatch {
        version,
        stdout,
        stderr,
    }) = mismatch
    else {
        panic!("expected VersionMismatch, got {mismatch:?}");
    };
    assert_eq!(version, "0.2.127");
    assert_eq!(stdout, "wasm-bindgen 0.2.126\n");
    assert!(stderr.is_empty());

    acacia_process_supervisor::write_executable(&script, b"#!/bin/sh\necho 'broken binary' >&2\nexit 7\n".as_slice())
        .unwrap();
    let failed = validate_wasm_bindgen(&script, "0.2.126");
    let Err(WasmBindgenError::VersionNonZeroExit { status, stderr }) = failed else {
        panic!("expected VersionNonZeroExit, got {failed:?}");
    };
    assert_eq!(status.code(), Some(7));
    assert_eq!(stderr, "broken binary\n");
}
