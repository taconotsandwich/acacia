//! The per-user runtime directory: where editors keep what only their own
//! user may reach -- the control socket, one per project, that an agent drives
//! an editor through and the shared-memory rings a play child presents frames
//! into.
//!
//! On Linux it is `$XDG_RUNTIME_DIR/acacia` when the session names an absolute
//! runtime directory. Everywhere else on Unix it is `<temp>/acacia-<uid>`. The
//! directory is created mode 0700 and refused when another user owns it or can
//! enter it, so one planted by another local user cannot capture the socket.

use std::io;
use std::path::{Path, PathBuf};

#[cfg(unix)]
use std::ffi::OsString;

use crate::{APPLICATION_DIRECTORY, project_path_key};

/// What every editor control socket's file name starts and ends with.
const EDITOR_SOCKET_PREFIX: &str = "editor-";
const EDITOR_SOCKET_SUFFIX: &str = ".sock";

/// Hex digits of the project key a socket name keeps: enough to tell projects
/// apart, few enough that the whole path fits the 104 bytes macOS allows a
/// socket path.
const EDITOR_SOCKET_KEY_DIGITS: usize = 16;

/// Where the runtime directory is, without creating or checking it.
pub fn runtime_dir() -> PathBuf {
    #[cfg(unix)]
    {
        #[cfg(target_os = "linux")]
        let session = std::env::var_os("XDG_RUNTIME_DIR");
        #[cfg(not(target_os = "linux"))]
        let session = None;
        location(session, std::env::temp_dir(), current_user())
    }
    #[cfg(not(unix))]
    {
        std::env::temp_dir().join(APPLICATION_DIRECTORY)
    }
}

/// The runtime directory, created when missing and checked to belong to the
/// current user alone.
pub fn ensure_runtime_dir() -> io::Result<PathBuf> {
    let dir = runtime_dir();
    #[cfg(unix)]
    ensure_private(&dir, current_user())?;
    #[cfg(not(unix))]
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// File name of the control socket an editor serves for `project_root`, named
/// after the project so editors on different projects never share one.
pub fn editor_control_socket_name(project_root: &Path) -> String {
    let key = project_path_key(project_root);
    format!(
        "{EDITOR_SOCKET_PREFIX}{}{EDITOR_SOCKET_SUFFIX}",
        &key[..EDITOR_SOCKET_KEY_DIGITS]
    )
}

/// File name of the control socket an editor opens when it was told of none,
/// named after its process. The editor record of its project says where it is.
pub fn process_control_socket_name() -> String {
    format!("acacia-editor-{}.sock", std::process::id())
}

/// Where the editor serving `project_root` opens its control socket unless
/// told otherwise, and where a driver looks for it.
pub fn editor_control_socket(project_root: &Path) -> PathBuf {
    runtime_dir().join(editor_control_socket_name(project_root))
}

/// The editor control sockets in `dir`, served or left behind by an editor
/// that exited, in name order. A missing directory holds none.
pub fn editor_control_sockets(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut sockets = Vec::new();
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(EDITOR_SOCKET_PREFIX) && name.ends_with(EDITOR_SOCKET_SUFFIX) {
            sockets.push(entry.path());
        }
    }
    sockets.sort();
    Ok(sockets)
}

/// The real user id of this process.
#[cfg(unix)]
pub fn current_user() -> u32 {
    // SAFETY: getuid has no preconditions and always succeeds.
    unsafe { libc::getuid() }
}

/// The runtime directory a session names, or the per-user one under `temp`.
/// The runtime directory spec has a relative path ignored.
#[cfg(unix)]
fn location(session: Option<OsString>, temp: PathBuf, user: u32) -> PathBuf {
    match session.map(PathBuf::from).filter(|dir| dir.is_absolute()) {
        Some(dir) => dir.join(APPLICATION_DIRECTORY),
        None => temp.join(format!("{APPLICATION_DIRECTORY}-{user}")),
    }
}

/// Create `dir` mode 0700 unless it exists, then refuse it unless it is a real
/// directory that `user` owns and nobody else can enter.
#[cfg(unix)]
fn ensure_private(dir: &Path, user: u32) -> io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};

    match std::fs::DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    let metadata = std::fs::symlink_metadata(dir)?;
    let refuse = |reason: &str| {
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("runtime directory {} {reason}", dir.display()),
        ))
    };
    if !metadata.is_dir() {
        return refuse("is not a directory");
    }
    if metadata.uid() != user {
        return refuse("is owned by another user");
    }
    if metadata.mode() & 0o077 != 0 {
        return refuse("is accessible to other users");
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/runtime/mod.rs"]
mod tests;
