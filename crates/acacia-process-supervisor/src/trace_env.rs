use std::{ffi::OsStr, path::PathBuf, process::Command, sync::Mutex};

#[cfg(feature = "trace")]
use std::path::Path;

/// Environment variable naming the active Chrome/Perfetto trace output file.
pub const TRACE_OUT_ENV: &str = "ACACIA_TRACE_OUT";

/// Environment variable storing the shared Unix-epoch nanosecond origin.
pub const TRACE_EPOCH_NS_ENV: &str = "ACACIA_TRACE_EPOCH_NS";

static ACTIVE_TRACE_ENV: Mutex<Option<(PathBuf, u128)>> = Mutex::new(None);

#[cfg(feature = "trace")]
pub(crate) fn set_active_trace_env(path: PathBuf, epoch_ns: u128) {
    let mut guard = ACTIVE_TRACE_ENV.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    *guard = Some((path, epoch_ns));
}

#[cfg(feature = "trace")]
pub(crate) fn clear_active_trace_env_if_matches(path: &Path) {
    let mut guard = ACTIVE_TRACE_ENV.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if guard.as_ref().is_some_and(|(active, _)| active == path) {
        *guard = None;
    }
}

fn current_trace_env() -> Option<(PathBuf, u128)> {
    {
        let guard = ACTIVE_TRACE_ENV.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(active) = guard.as_ref() {
            return Some(active.clone());
        }
    }
    let path = std::env::var_os(TRACE_OUT_ENV).filter(|value| !value.is_empty())?;
    let epoch = std::env::var(TRACE_EPOCH_NS_ENV).ok()?.parse::<u128>().ok()?;
    Some((PathBuf::from(path), epoch))
}

/// Propagate active `ACACIA_TRACE_OUT` and `ACACIA_TRACE_EPOCH_NS` into `command`
/// unless `command` already configured `ACACIA_TRACE_OUT` explicitly.
pub fn propagate_trace_env(command: &mut Command) {
    let Some((trace_out, epoch_ns)) = current_trace_env() else {
        return;
    };
    let has_explicit_out = command.get_envs().any(|(key, _)| key == OsStr::new(TRACE_OUT_ENV));
    if has_explicit_out {
        return;
    }
    command.env(TRACE_OUT_ENV, trace_out);
    let has_explicit_epoch = command.get_envs().any(|(key, _)| key == OsStr::new(TRACE_EPOCH_NS_ENV));
    if !has_explicit_epoch {
        command.env(TRACE_EPOCH_NS_ENV, epoch_ns.to_string());
    }
}
