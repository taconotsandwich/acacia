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
#[no_mangle]
pub unsafe extern "C" fn acacia_script_report_engine_access_fatal(
    entity_bits: u64,
    script_type_id: u64,
    violation: u32,
    message_ptr: *const u8,
    message_len: i32,
) {
    let message = if message_ptr.is_null() || message_len <= 0 {
        String::new()
    } else {
        let bytes = unsafe { std::slice::from_raw_parts(message_ptr, message_len as usize) };
        String::from_utf8_lossy(bytes).into_owned()
    };

    script_fatal::report(EngineAccessFatal {
        violation: EngineAccessViolation::from_raw(violation),
        entity_bits,
        script_type_id,
        message,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_reported_fatal_with_context() {
        script_fatal::clear();

        let message = b"PlayerController touched detached storage";
        unsafe {
            acacia_script_report_engine_access_fatal(
                0x1_0000_0002,
                0xabcd,
                EngineAccessViolation::DetachedScript as u32,
                message.as_ptr(),
                message.len() as i32,
            );
        }

        let fatal = script_fatal::take().expect("the FFI must record a fatal");
        assert_eq!(fatal.violation, EngineAccessViolation::DetachedScript);
        assert_eq!(fatal.entity_bits, 0x1_0000_0002);
        assert_eq!(fatal.script_type_id, 0xabcd);
        assert_eq!(fatal.message, "PlayerController touched detached storage");
    }

    #[test]
    fn null_message_is_recorded_as_empty() {
        script_fatal::clear();

        unsafe {
            acacia_script_report_engine_access_fatal(
                0,
                0,
                EngineAccessViolation::OffThread as u32,
                std::ptr::null(),
                0,
            );
        }

        let fatal = script_fatal::take().expect("the FFI must record a fatal");
        assert_eq!(fatal.violation, EngineAccessViolation::OffThread);
        assert!(fatal.message.is_empty());
    }
}
