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
        assert_eq!(
            std::fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o755
        );
    }
}

#[test]
fn executable_staging_rejects_missing_files_and_directories_on_every_host() {
    let directory = tempfile::tempdir().unwrap();
    assert!(make_executable(&directory.path().join("missing")).is_err());
    assert!(make_executable(directory.path()).is_err());
}
