use super::*;

#[test]
fn workspace_lock_binds_the_reviewed_wasm_bindgen_version() {
    require_locked_workspace_version().unwrap();
}

#[cfg(unix)]
#[test]
fn prepared_wasm_bindgen_canonical_path_points_into_isolated_cache() {
    use std::{
        io::Write as _,
        os::unix::fs::PermissionsExt as _,
        process::{Command, Stdio},
    };

    use crate::executable_artifact::{ExecutableRole, RequiredExecutableArtifact};

    let dir = tempfile::tempdir().unwrap();
    let canonical_root = dir.path().canonicalize().unwrap();
    let workspace = canonical_root.join("workspace");
    let tools = canonical_root.join("tools");
    fs::create_dir(&workspace).unwrap();
    fs::create_dir(&tools).unwrap();

    let shim = tools.join(ExecutableRole::WasmBindgen.file_name());
    let mut writer = Command::new("tee")
        .arg(&shim)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let written = writer
        .stdin
        .take()
        .unwrap()
        .write_all(format!("#!/bin/sh\necho \"wasm-bindgen {LOCKED_WASM_BINDGEN_VERSION}\"\n").as_bytes());
    let status = writer.wait().unwrap();
    written.unwrap();
    assert!(status.success());
    fs::set_permissions(&shim, fs::Permissions::from_mode(0o755)).unwrap();

    let retained = RequiredExecutableArtifact::capture(ExecutableRole::WasmBindgen, shim).unwrap();
    let prepared = prepare_wasm_bindgen(&workspace, &retained).unwrap();

    prepared
        .identity()
        .validate_expected_content("wasm-bindgen", retained.byte_length(), retained.sha256())
        .unwrap();
    assert!(prepared.canonical_path().starts_with(&workspace));
    assert!(prepared.canonical_path().is_file());
    prepared.validate_unchanged(&retained).unwrap();
}
