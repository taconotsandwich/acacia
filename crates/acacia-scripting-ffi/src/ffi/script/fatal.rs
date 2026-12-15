//! FFI entry point for the managed engine-access fatal channel.
//!
//! `Acacia.Engine.ScriptBridge.Guard` calls this when a script callback throws
//! the dedicated `EngineAccessException` instead of an ordinary user exception.
//! It records the violation in the thread-local
//! [`acacia_scripting_core::script_fatal`] slot; the native dispatch loops poll
//! [`acacia_scripting_core::script_fatal::bail_if_fatal`] after each callback and
//! panic if a fatal is pending, which the engine's existing tick-panic path turns
//! into "stop play" (editor) or a loud abort (standalone). Reporting never
//! re-enters managed code and never unwinds, so the guard returns normally across
//! the FFI boundary.

use acacia_scripting_core::script_fatal::{self, EngineAccessFatal, EngineAccessViolation};

/// Record an engine-access fatal reported by the managed script guard.
///
/// `message_ptr`/`message_len` are a UTF-8 string (not NUL-terminated) owned by
/// the caller for the duration of the call; the bytes are copied into the record.
/// A null pointer or non-positive length is recorded as an empty message.
/// `violation` is an [`EngineAccessViolation`] discriminant; unrecognized values
/// are retained as `Unknown` rather than dropped so a mismatched managed build
/// can never be silently ignored.
///
/// # Safety
///
/// `message_ptr` must be null or point to at least `message_len` initialized
/// bytes for the duration of the call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_script_report_engine_access_fatal(
    entity_bits: u64,
    script_type_id: u64,
    violation: u32,
    message_ptr: *const u8,
    message_len: i32,
) {
    acacia_scripting_core::abi::guard(|| {
        let message = if message_ptr.is_null() || message_len <= 0 {
            String::new()
        } else {
            // SAFETY: this branch only runs when `message_ptr` is non-null and `message_len` is
            // positive, and the `# Safety` contract then gives `message_len` initialized bytes at
            // `message_ptr` that the managed guard keeps alive for the call. u8 needs no alignment, a
            // positive i32 converts to usize losslessly and stays below isize::MAX, and the bytes are
            // copied into an owned String before return.
            let bytes = unsafe { std::slice::from_raw_parts(message_ptr, message_len as usize) };
            String::from_utf8_lossy(bytes).into_owned()
        };

        script_fatal::report(EngineAccessFatal {
            violation: EngineAccessViolation::from_raw(violation),
            entity_bits,
            script_type_id,
            message,
        });
    })
}

#[cfg(test)]
#[path = "../../tests/ffi/script/fatal/mod.rs"]
mod tests;
