use std::sync::atomic::Ordering;
use std::time::Duration;

use acacia_scripting_core::error_buffer::set_last_error;

use crate::core::net::NetworkSession;

use super::super::common::{read_inout, status_invalid, status_ok, write_out};
use super::super::net_status;
use super::{
    ACTIVE_STANDALONE_SESSION_COUNT, STANDALONE_LIFECYCLE_GATE,
    STANDALONE_SESSION_INVARIANT_BROKEN, STANDALONE_SESSIONS, StandaloneSession,
    restore_standalone_session, shutdown_and_drop_standalone_session, standalone_panic_message,
    take_standalone_session,
};

#[cfg(test)]
#[path = "../../tests/ffi/standalone/teardown/mod.rs"]
mod tests;

const ACTIVE_BORROW_RETRY: &str = "an active FFI world borrow prevented clearing the world pointer; retry after the active call returns";

struct ClearedStandaloneSession {
    handle: u64,
    session: StandaloneSession,
}

fn clear_before_teardown(
    handle: u64,
    mut session: StandaloneSession,
) -> Result<ClearedStandaloneSession, StandaloneSession> {
    if session.app.try_uninstall() {
        Ok(ClearedStandaloneSession { handle, session })
    } else {
        Err(session)
    }
}

fn retryable_clear_error(handle: u64) -> String {
    format!("standalone session {handle} transport teardown is retryable: {ACTIVE_BORROW_RETRY}")
}

fn stop_session(ready: &ClearedStandaloneSession, timeout: Duration, failures: &mut Vec<String>) {
    if let Some(net) = ready
        .session
        .app
        .owner()
        .and_then(|app| app.world.get_resource::<NetworkSession>())
    {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| net.stop_and_wait(timeout)))
        {
            Ok(Ok(())) => {}
            Ok(Err(error)) => failures.push(format!(
                "standalone session {} stop failed: {error}",
                ready.handle
            )),
            Err(payload) => failures.push(format!(
                "standalone session {} stop panicked: {}",
                ready.handle,
                standalone_panic_message(payload)
            )),
        }
    }
}

fn report_foreign_sessions(remaining: u64, retained_on_thread: usize, failures: &mut Vec<String>) {
    let Ok(retained_on_thread) = u64::try_from(retained_on_thread) else {
        STANDALONE_SESSION_INVARIANT_BROKEN.store(true, Ordering::SeqCst);
        failures.push("standalone network session count overflow".to_string());
        return;
    };
    if remaining < retained_on_thread {
        STANDALONE_SESSION_INVARIANT_BROKEN.store(true, Ordering::SeqCst);
        failures.push("standalone network session count invariant was violated".to_string());
        return;
    }
    let foreign = remaining - retained_on_thread;
    if foreign != 0 {
        failures.push(format!(
            "{foreign} standalone network session(s) belong to a different creator thread"
        ));
    }
}

pub fn stop_and_destroy_all_standalone_sessions(timeout: Duration) -> Result<(), String> {
    let _lifecycle = STANDALONE_LIFECYCLE_GATE
        .lock()
        .map_err(|_| "standalone network lifecycle gate is poisoned".to_string())?;
    let session =
        STANDALONE_SESSIONS.with(|registered| std::mem::take(&mut *registered.borrow_mut()));
    let Some((handle, session)) = session else {
        let active = ACTIVE_STANDALONE_SESSION_COUNT.load(Ordering::SeqCst);
        return if active == 0 {
            Ok(())
        } else {
            Err(format!(
                "{active} standalone network session(s) belong to a different creator thread"
            ))
        };
    };

    let mut failures = Vec::new();
    let retained_count = match clear_before_teardown(handle, session) {
        Ok(ready) => {
            stop_session(&ready, timeout, &mut failures);
            shutdown_and_drop_standalone_session(ready.handle, ready.session, &mut failures);
            0
        }
        Err(session) => {
            failures.push(retryable_clear_error(handle));
            restore_standalone_session(handle, session);
            1
        }
    };

    let remaining = ACTIVE_STANDALONE_SESSION_COUNT.load(Ordering::SeqCst);
    report_foreign_sessions(remaining, retained_count, &mut failures);
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("; "))
    }
}

/// Tear down a standalone session, clearing the thread-local world pointer
/// before invoking shutdown or dropping its App. The in/out handle becomes
/// zero exactly when native ownership is consumed.
///
/// # Safety
///
/// `inout_handle` must be non-null, aligned for `u64`, initialized as one
/// `u64`, and exclusively available for reads and writes for this call. It is
/// an in/out pointer: the value is read before any write, so uninitialized
/// storage is not acceptable. The value must be zero or a live session ID
/// returned by `acacia_net_standalone_create` or
/// `acacia_net_standalone_create_quic_server_authenticated_v1` on the current
/// thread. When native ownership is consumed, the callee writes zero.
/// The pointer is not retained.
///
/// Teardown succeeds only on the creator thread. Unknown, stale, random, and
/// foreign-thread IDs are rejected; a foreign-thread call cannot free the
/// owning App.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_standalone_destroy(inout_handle: *mut u64) -> u32 {
    if inout_handle.is_null() {
        return status_invalid("standalone in/out handle is null");
    }
    // SAFETY: The null check above enforces that `inout_handle` is non-null. The
    // managed caller guarantees it is aligned, initialized as one `u64`, and
    // exclusively available for reads and writes until this call returns.
    unsafe {
        let handle = read_inout(inout_handle);
        if handle == 0 {
            return status_ok();
        }
        let _lifecycle = match STANDALONE_LIFECYCLE_GATE.lock() {
            Ok(guard) => guard,
            Err(_) => return status_invalid("standalone network lifecycle gate is poisoned"),
        };
        let session = match take_standalone_session(handle) {
            Ok(session) => session,
            Err(code) => return code,
        };
        debug_assert_eq!(session.creator_thread, std::thread::current().id());
        let ready = match clear_before_teardown(handle, session) {
            Ok(ready) => ready,
            Err(session) => {
                restore_standalone_session(handle, session);
                set_last_error(&retryable_clear_error(handle));
                return net_status::WorldUnavailable;
            }
        };
        write_out(inout_handle, 0);

        let mut failures = Vec::new();
        shutdown_and_drop_standalone_session(ready.handle, ready.session, &mut failures);
        if failures.is_empty() {
            status_ok()
        } else {
            set_last_error(&failures.join("; "));
            net_status::Transport
        }
    }
}
