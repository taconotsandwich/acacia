use std::{
    io::Write,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Command, Stdio},
};

/// Writes `contents` to the executable `path` from a child process. Had this
/// process opened the file for writing, a child another test forks meanwhile
/// would keep that descriptor until it execs, and running the file in that
/// window fails with "Text file busy" (ETXTBSY).
pub(crate) fn write_executable(path: &Path, contents: &str) {
    let mut writer = Command::new("tee")
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    // The handle drops at the end of the statement, closing tee's input.
    writer
        .stdin
        .take()
        .unwrap()
        .write_all(contents.as_bytes())
        .unwrap();
    assert!(writer.wait().unwrap().success(), "tee {}", path.display());
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}
