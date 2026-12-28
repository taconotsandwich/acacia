use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::task::Waker;
#[cfg(unix)]
use std::thread;
#[cfg(unix)]
use std::time::Duration;

#[cfg(unix)]
use acacia_editor_protocol::control::ControlGuard;
use acacia_editor_protocol::launcher::{
    LAUNCHER_LOCK_FILE, LAUNCHER_SOCKET_FILE, LauncherLock, focus_with_open_files, try_acquire_lock,
};
use acacia_paths::AcaciaPaths;

use crate::serve::{LauncherRequests, Requests, SocketRoutes};
use crate::store::LauncherStore;

#[cfg(unix)]
const SOCKET_BIND_WAIT_ATTEMPTS: usize = 20;
#[cfg(unix)]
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

/// Exclusive ownership of the active launcher process, and the route socket it
/// serves: `list`, `run` and `observe` over the Launcher routes, and
/// the Focus route.
pub struct LauncherInstance {
    // Drop the socket guard before releasing the file lock so another launcher
    // never removes our socket or binds before we stop serving it.
    #[cfg(unix)]
    _guard: ControlGuard,
    _lock: LauncherLock,
    requests: Arc<Requests>,
}

/// Result of attempting to become the active desktop launcher.
pub enum StartLauncherOutcome {
    Primary(LauncherInstance),
    FocusedExisting,
}

impl LauncherInstance {
    /// Acquire the single-instance launcher lock and serve the route socket
    /// over `store`, or run the Focus route on the running launcher and
    /// report [`StartLauncherOutcome::FocusedExisting`]. `waker` wakes the app
    /// when a route leaves it a request.
    pub fn start(
        paths: &LauncherInstancePaths,
        store: &LauncherStore,
        waker: Option<Waker>,
    ) -> io::Result<StartLauncherOutcome> {
        Self::start_with_open_files(paths, store, waker, &[])
    }

    /// Acquire the single-instance launcher lock and serve the route socket
    /// over `store`, or run the Focus route on the running launcher (handing
    /// over any `.acaprj` paths in `open_files`) and report
    /// [`StartLauncherOutcome::FocusedExisting`].
    pub fn start_with_open_files(
        paths: &LauncherInstancePaths,
        store: &LauncherStore,
        waker: Option<Waker>,
        open_files: &[PathBuf],
    ) -> io::Result<StartLauncherOutcome> {
        let Some(lock) = try_acquire_lock(&paths.lock)? else {
            focus_locked_launcher(&paths.socket, open_files)?;
            return Ok(StartLauncherOutcome::FocusedExisting);
        };

        let requests = Arc::new(Requests::new(waker));
        let routes = SocketRoutes::new(store.clone(), Arc::clone(&requests));
        #[cfg(unix)]
        let guard = {
            if let Some(parent) = paths.socket.parent() {
                std::fs::create_dir_all(parent)?;
            }
            acacia_editor_protocol::control::spawn(paths.socket.clone(), move |line, stop| routes.answer(line, stop))?
        };
        #[cfg(not(unix))]
        drop(routes);

        Ok(StartLauncherOutcome::Primary(Self {
            #[cfg(unix)]
            _guard: guard,
            _lock: lock,
            requests,
        }))
    }

    /// What the routes asked of the window since the previous call.
    pub fn take_requests(&self) -> LauncherRequests {
        self.requests.take()
    }
}

fn focus_locked_launcher(socket: &Path, open_files: &[PathBuf]) -> io::Result<()> {
    if focus_with_open_files(socket, open_files)? {
        return Ok(());
    }
    #[cfg(unix)]
    for _ in 0..SOCKET_BIND_WAIT_ATTEMPTS {
        thread::sleep(SOCKET_BIND_WAIT_STEP);
        if focus_with_open_files(socket, open_files)? {
            return Ok(());
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/instance/mod.rs"]
mod tests;
