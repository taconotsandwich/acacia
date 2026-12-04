use std::{
    io::Write,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Command, Stdio},
};

/// Write in a child so concurrent test forks cannot inherit a writable
/// descriptor and make executing the script fail with ETXTBSY.
pub(crate) fn write_executable(path: &Path, contents: &str) {
    let mut writer = Command::new("tee")
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    // Dropping the handle closes tee's input; reap it even if writing fails.
    let written = writer.stdin.take().unwrap().write_all(contents.as_bytes());
    let status = writer.wait().unwrap();
    written.unwrap();
    assert!(status.success(), "tee {}", path.display());
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}
