use std::panic::resume_unwind;

pub(super) fn finish_initialized_managed_setup<T>(
    setup: std::thread::Result<Result<T, acacia_scripting::hosting::runtime::ScriptingError>>,
    cleanup: impl FnOnce() -> Result<(), String>,
) -> Result<T, acacia_scripting::hosting::runtime::ScriptingError> {
    match setup {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => match cleanup() {
            Ok(()) => Err(error),
            Err(cleanup_error) => Err(
                acacia_scripting::hosting::runtime::ScriptingError::ManagedLoadFailed(format!(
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
    callbacks: &acacia_scripting::hosting::reload::ReloadCallbacks,
) {
    unsafe {
        (callbacks.deserialize_all)(std::ptr::null(), 0);
    }
}
