use super::make_executable;

#[test]
fn staged_executables_keep_their_contents_and_receive_host_permissions() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("runtime");
    std::fs::write(&path, b"runtime bytes").unwrap();
    make_executable(&path).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"runtime bytes");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(path).unwrap().permissions().mode() & 0o777, 0o755);
    }
}

#[test]
fn executable_staging_rejects_missing_files_and_directories_on_every_host() {
    let directory = tempfile::tempdir().unwrap();
    assert!(make_executable(&directory.path().join("missing")).is_err());
    assert!(make_executable(directory.path()).is_err());
}

#[test]
fn wasm_runtime_artifact_lookup_prefers_direct_then_shallowest_match() {
    let directory = tempfile::tempdir().unwrap();
    let missing = super::find_runtime_wasm_artifact(directory.path()).unwrap_err();
    assert!(
        matches!(
            missing,
            crate::error::BuildError::Host(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::HostBuildError::MissingWasmRuntimeArtifact { dir }
                        if dir == directory.path()
                )
        ),
        "unexpected error: {missing:?}"
    );

    let deep = directory.path().join("a/b/acacia_runtime.wasm");
    let shallow = directory.path().join("c/acacia_runtime.wasm");
    std::fs::create_dir_all(deep.parent().unwrap()).unwrap();
    std::fs::create_dir_all(shallow.parent().unwrap()).unwrap();
    std::fs::write(&deep, b"deep").unwrap();
    std::fs::write(&shallow, b"shallow").unwrap();
    assert_eq!(super::find_runtime_wasm_artifact(directory.path()).unwrap(), shallow);

    let direct = directory.path().join("acacia_runtime.wasm");
    std::fs::write(&direct, b"direct").unwrap();
    assert_eq!(super::find_runtime_wasm_artifact(directory.path()).unwrap(), direct);
}
