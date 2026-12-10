use std::fs::{self, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
#[cfg(unix)]
use std::os::unix::fs::{FileTypeExt, MetadataExt};
#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
#[cfg(unix)]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(unix)]
use std::thread::{self, JoinHandle};
#[cfg(unix)]
use std::time::Duration;

use acacia_file_lock::{FileLock, TryLockError};

/// Exclusive lock file holding the identity of the active desktop launcher.
pub const LAUNCHER_LOCK_FILE: &str = "launcher.lock";

/// Unix domain control socket bound alongside [`LAUNCHER_LOCK_FILE`].
pub const LAUNCHER_SOCKET_FILE: &str = "launcher.sock";

/// Wire command asking the running launcher to bring its window forward.
pub const LAUNCHER_FOCUS_COMMAND: &str = "focus";

const LAUNCHER_OK_RESPONSE: &str = "ok";
#[cfg(unix)]
const SOCKET_IO_TIMEOUT: Duration = Duration::from_millis(500);

/// Held exclusive lock for the active desktop launcher.
pub struct LauncherLock {
    _lock: FileLock,
}

/// Try to take the exclusive lock at `path` without waiting. Returns `Ok(None)`
/// when another launcher already holds it.
pub fn try_acquire_lock(path: &Path) -> io::Result<Option<LauncherLock>> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    match FileLock::try_lock(file) {
        Ok(lock) => Ok(Some(LauncherLock { _lock: lock })),
        Err(TryLockError::WouldBlock(_)) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

/// Live Unix control socket for a running desktop launcher.
///
/// Dropping the guard stops the listener thread and removes the socket only
/// when the path still resolves to the inode this guard bound.
pub struct LauncherControlGuard {
    #[cfg(unix)]
    socket_path: PathBuf,
    #[cfg(unix)]
    inode: Option<(u64, u64)>,
    #[cfg(unix)]
    stop: Arc<AtomicBool>,
    #[cfg(unix)]
    thread: Option<JoinHandle<()>>,
}

impl LauncherControlGuard {
    /// Bind the control socket at `socket_path` and call `on_focus` on each
    /// `"focus"` command received. Any stale file at `socket_path` is removed
    /// first because the caller holds [`LAUNCHER_LOCK_FILE`].
    pub fn bind(socket_path: PathBuf, on_focus: Arc<dyn Fn() + Send + Sync>) -> io::Result<Self> {
        #[cfg(unix)]
        {
            if let Some(parent) = socket_path.parent() {
                fs::create_dir_all(parent)?;
            }
            if let Err(error) = fs::remove_file(&socket_path)
                && error.kind() != io::ErrorKind::NotFound
            {
                return Err(error);
            }
            let listener = UnixListener::bind(&socket_path)?;
            let inode = socket_inode(&socket_path);
            let stop = Arc::new(AtomicBool::new(false));
            let stop_thread = Arc::clone(&stop);
            let thread = thread::Builder::new()
                .name("acacia-launcher-control".into())
                .spawn(move || serve(listener, stop_thread, on_focus))?;
            Ok(Self {
                socket_path,
                inode,
                stop,
                thread: Some(thread),
            })
        }
        #[cfg(not(unix))]
        {
            let _ = (socket_path, on_focus);
            Ok(Self {})
        }
    }
}

#[cfg(unix)]
impl Drop for LauncherControlGuard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = UnixStream::connect(&self.socket_path);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        if let Some(expected) = self.inode
            && socket_inode(&self.socket_path) == Some(expected)
        {
            let _ = fs::remove_file(&self.socket_path);
        }
    }
}

/// Ask a running launcher listening at `socket_path` to focus its window.
///
/// Returns `Ok(true)` when a running launcher acknowledged the request, and
/// `Ok(false)` when no launcher is listening at `socket_path`.
pub fn send_focus(socket_path: &Path) -> io::Result<bool> {
    #[cfg(unix)]
    {
        match fs::symlink_metadata(socket_path) {
            Ok(metadata) if metadata.file_type().is_socket() => {}
            Ok(_) => return Ok(false),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error),
        }
        let mut stream = match UnixStream::connect(socket_path) {
            Ok(stream) => stream,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused | io::ErrorKind::ConnectionReset
                ) =>
            {
                return Ok(false);
            }
            Err(error) => return Err(error),
        };
        stream.set_read_timeout(Some(SOCKET_IO_TIMEOUT))?;
        stream.set_write_timeout(Some(SOCKET_IO_TIMEOUT))?;
        writeln!(stream, "{LAUNCHER_FOCUS_COMMAND}")?;
        stream.flush()?;
        let mut response = String::new();
        let mut reader = BufReader::new(stream);
        reader.read_line(&mut response)?;
        Ok(response.trim() == LAUNCHER_OK_RESPONSE)
    }
    #[cfg(not(unix))]
    {
        let _ = socket_path;
        Ok(false)
    }
}

#[cfg(unix)]
fn socket_inode(path: &Path) -> Option<(u64, u64)> {
    fs::symlink_metadata(path)
        .ok()
        .map(|metadata| (metadata.dev(), metadata.ino()))
}

#[cfg(unix)]
fn serve(listener: UnixListener, stop: Arc<AtomicBool>, on_focus: Arc<dyn Fn() + Send + Sync>) {
    while !stop.load(Ordering::Acquire) {
        let Ok((stream, _)) = listener.accept() else {
            break;
        };
        if stop.load(Ordering::Acquire) {
            break;
        }
        handle_connection(stream, &on_focus);
    }
}

#[cfg(unix)]
fn handle_connection(mut stream: UnixStream, on_focus: &Arc<dyn Fn() + Send + Sync>) {
    let _ = stream.set_read_timeout(Some(SOCKET_IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(SOCKET_IO_TIMEOUT));
    let mut line = String::new();
    let Ok(read) = BufReader::new(&stream).read_line(&mut line) else {
        return;
    };
    if read == 0 {
        return;
    }
    if line.trim() == LAUNCHER_FOCUS_COMMAND {
        on_focus();
        let _ = writeln!(stream, "{LAUNCHER_OK_RESPONSE}");
        let _ = stream.flush();
    }
}

#[cfg(test)]
#[path = "tests/launcher/mod.rs"]
mod tests;
