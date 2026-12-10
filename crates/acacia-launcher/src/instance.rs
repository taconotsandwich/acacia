use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::Waker;
use std::thread;
use std::time::Duration;

use acacia_editor_protocol::launcher::{
    LAUNCHER_LOCK_FILE, LAUNCHER_SOCKET_FILE, LauncherControlGuard, LauncherLock, send_focus, try_acquire_lock,
};
use acacia_paths::AcaciaPaths;

const SOCKET_BIND_WAIT_ATTEMPTS: usize = 20;
const SOCKET_BIND_WAIT_STEP: Duration = Duration::from_millis(10);

/// Lock and control socket locations for the single-instance launcher.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LauncherInstancePaths {
    pub lock: PathBuf,
    pub socket: PathBuf,
}

impl LauncherInstancePaths {
    /// Discover paths from the user's launcher state dir and runtime socket dir.
    pub fn discover(paths: &AcaciaPaths) -> io::Result<Self> {
        let runtime = acacia_paths::runtime::ensure_runtime_dir()?;
        Ok(Self::in_dirs(paths, &runtime))
    }

    /// Build paths under `paths.state_dir()` and `runtime_dir`.
    pub fn in_dirs(paths: &AcaciaPaths, runtime_dir: &Path) -> Self {
        Self {
            lock: paths.state_dir().join(LAUNCHER_LOCK_FILE),
            socket: runtime_dir.join(LAUNCHER_SOCKET_FILE),
        }
    }

    /// Default socket location used when checking whether a launcher already runs.
    pub fn default_socket() -> PathBuf {
        acacia_paths::runtime::runtime_dir().join(LAUNCHER_SOCKET_FILE)
    }
}

/// Exclusive ownership and focus control socket of the active launcher process.
pub struct LauncherInstance {
    // Drop the socket guard before releasing the file lock so another launcher
    // never removes our socket or binds before we stop serving it.
    _guard: LauncherControlGuard,
    _lock: LauncherLock,
    focus_requested: Arc<AtomicBool>,
}

/// Result of attempting to become the active desktop launcher.
pub enum StartLauncherOutcome {
    Primary(LauncherInstance),
    FocusedExisting,
}

impl LauncherInstance {
    /// Acquire the single-instance launcher lock and bind its control socket,
    /// or send `focus` to the running launcher and report [`StartLauncherOutcome::FocusedExisting`].
    pub fn start(paths: &LauncherInstancePaths, waker: Option<Waker>) -> io::Result<StartLauncherOutcome> {
        let Some(lock) = try_acquire_lock(&paths.lock)? else {
            focus_locked_launcher(&paths.socket)?;
            return Ok(StartLauncherOutcome::FocusedExisting);
        };

        let focus_requested = Arc::new(AtomicBool::new(false));
        let focus_flag = Arc::clone(&focus_requested);
        let guard = LauncherControlGuard::bind(
            paths.socket.clone(),
            Arc::new(move || {
                focus_flag.store(true, Ordering::Release);
                if let Some(waker) = &waker {
                    waker.wake_by_ref();
                }
            }),
        )?;

        Ok(StartLauncherOutcome::Primary(Self {
            _guard: guard,
            _lock: lock,
            focus_requested,
        }))
    }

    /// Returns true once for each focus request received since the previous call.
    pub fn take_focus_requested(&self) -> bool {
        self.focus_requested.swap(false, Ordering::AcqRel)
    }
}

/// Ask a running launcher at `socket` to focus its window.
pub fn focus_running(socket: &Path) -> io::Result<bool> {
    send_focus(socket)
}

fn focus_locked_launcher(socket: &Path) -> io::Result<()> {
    if send_focus(socket)? {
        return Ok(());
    }
    for _ in 0..SOCKET_BIND_WAIT_ATTEMPTS {
        thread::sleep(SOCKET_BIND_WAIT_STEP);
        if send_focus(socket)? {
            return Ok(());
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/instance/mod.rs"]
mod tests;
