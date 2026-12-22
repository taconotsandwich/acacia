use std::fs::{self, OpenOptions};
use std::io;
use std::path::Path;

use acacia_file_lock::{FileLock, TryLockError};

/// Exclusive lock file holding the identity of the active desktop launcher.
pub const LAUNCHER_LOCK_FILE: &str = "launcher.lock";

/// Unix domain socket bound alongside [`LAUNCHER_LOCK_FILE`], where the open
/// launcher app serves the route socket verbs.
pub const LAUNCHER_SOCKET_FILE: &str = "launcher.sock";

#[cfg(unix)]
const FOCUS_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(500);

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
        Err(TryLockError::IO(error)) => Err(error),
    }
}

/// Ask the launcher app serving `socket` to focus its window, by running the
/// Focus route on it.
///
/// Returns `Ok(true)` when a launcher ran the route, and `Ok(false)` when no
/// launcher answers at `socket` or it did not run it.
pub fn focus(socket: &Path) -> io::Result<bool> {
    #[cfg(unix)]
    {
        use crate::routes::api;

        let request = crate::agentic::request(
            api::AGENTIC_RUN,
            serde_json::json!({"operation": api::LAUNCHER_FOCUS, "args": {}}),
        )
        .map_err(io::Error::other)?;
        let line = crate::encode_request(&request).map_err(io::Error::other)?;
        let Some(reply) = crate::control::call(socket, &line, FOCUS_TIMEOUT)? else {
            return Ok(false);
        };
        Ok(crate::decode_response(reply.trim()).is_ok_and(|response| {
            response.is_success()
                && response
                    .value
                    .and_then(|value| serde_json::to_value(value).ok())
                    .and_then(|job| serde_json::from_value::<crate::jobs::JobStatus>(job["status"].clone()).ok())
                    .is_some_and(|status| status == crate::jobs::JobStatus::Succeeded)
        }))
    }
    #[cfg(not(unix))]
    {
        let _ = socket;
        Ok(false)
    }
}

#[cfg(test)]
#[path = "tests/launcher/mod.rs"]
mod tests;
