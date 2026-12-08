//! Test helpers for workspace crates.

/// Writes `contents` to the executable `path` from a child process and marks it
/// executable (`0o755`).
///
/// Had this process opened the file for writing, a child another test forks
/// meanwhile would inherit that writable descriptor until it execs, and running
/// the file in that window fails with "Text file busy" (`ETXTBSY`).
///
/// # Panics
///
/// Panics if spawning or writing to `tee`, or setting permissions on `path`,
/// fails.
#[cfg(unix)]
pub fn write_executable(path: &std::path::Path, contents: &str) {
    use std::{
        io::Write,
        os::unix::fs::PermissionsExt,
        process::{Command, Stdio},
    };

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
