use std::panic::resume_unwind;

pub(super) fn finish_initialized_managed_setup<T>(
    setup: std::thread::Result<Result<T, acacia_script_cs::hosting::runtime::ScriptingError>>,
    cleanup: impl FnOnce() -> Result<(), String>,
) -> Result<T, acacia_script_cs::hosting::runtime::ScriptingError> {
    match setup {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => match cleanup() {
            Ok(()) => Err(error),
            Err(cleanup_error) => Err(
                acacia_script_cs::hosting::runtime::ScriptingError::ManagedLoadFailed(format!(
                    "{error}; managed play cleanup also failed: {cleanup_error}"
                )),
            ),
        },
        Err(payload) => {
            if let Err(error) = cleanup() {
                tracing::error!(%error, "managed play cleanup failed after setup panic");
            }
            resume_unwind(payload)
        }
    }
}

pub(super) fn finish_terminal_reload_stage<T>(
    stage: std::thread::Result<Result<T, String>>,
    clear_snapshot: impl FnOnce(),
    cleanup: impl FnOnce() -> Result<(), String>,
) -> Result<T, String> {
    match stage {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => {
            clear_snapshot();
            match cleanup() {
                Ok(()) => Err(error),
                Err(cleanup_error) => Err(format!(
                    "{error}; managed play cleanup also failed: {cleanup_error}"
                )),
            }
        }
        Err(payload) => {
            clear_snapshot();
            if let Err(error) = cleanup() {
                tracing::error!(%error, "managed play cleanup failed after reload terminal-stage panic");
            }
            resume_unwind(payload)
        }
    }
}

pub(super) fn clear_serialized_reload_snapshot(
    callbacks: &acacia_script_cs::hosting::reload::ReloadCallbacks,
) {
    // SAFETY: `deserialize_all` is `ReloadBridge.DeserializeAll`, resolved by
    // `ReloadCallbacks::resolve` as its exact `(byte*, int) -> int` signature from the runtime of
    // the `&'static` CoreCLR host, which is never unloaded. A null buffer with length 0 hits its
    // explicit `bufferPtr == null || bufferLen <= 0` early return, so nothing is read, and its
    // `finally` frees the pinned snapshot.
    unsafe {
        (callbacks.deserialize_all)(std::ptr::null(), 0);
    }
}
