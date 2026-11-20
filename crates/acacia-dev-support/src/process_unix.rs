use std::{
    io,
    sync::{
        Once,
        atomic::{AtomicI32, AtomicUsize, Ordering},
    },
};

static ACTIVE_HELPERS: AtomicUsize = AtomicUsize::new(0);
static PENDING_SIGNAL: AtomicI32 = AtomicI32::new(0);
static INSTALL_HANDLERS: Once = Once::new();
static INSTALL_ERROR: AtomicI32 = AtomicI32::new(0);

/// Records cancellation for each helper's supervisor to clean up. With no
/// helper running there is nothing to clean, so the verifier
/// exits the way the default action would have reported it.
extern "C" fn record_termination_signal(signal: libc::c_int) {
    let _ = PENDING_SIGNAL.compare_exchange(0, signal, Ordering::SeqCst, Ordering::SeqCst);
    if ACTIVE_HELPERS.load(Ordering::SeqCst) == 0 {
        // SAFETY: `_exit` is async-signal-safe and skips Rust destructors and atexit handlers,
        // which must not run inside a signal handler; it is reached only when no helper is active,
        // so no contained process is left behind.
        unsafe {
            libc::_exit(128 + signal);
        }
    }
}

pub(super) fn prepare() -> io::Result<HelperReservation> {
    install_handlers()?;
    ACTIVE_HELPERS.fetch_add(1, Ordering::SeqCst);
    let reservation = HelperReservation;
    if let Some(signal) = pending_signal() {
        return Err(super::unix_interrupted_error(signal));
    }
    Ok(reservation)
}

fn install_handlers() -> io::Result<()> {
    // SAFETY: `Once` runs this body exactly once. All-zero bytes are a valid `libc::sigaction`,
    // `sigemptyset` initializes its mask in place on this frame, and `sigaction` only reads
    // `action` (a null old-action pointer is allowed). The handler `record_termination_signal` is
    // an `extern "C" fn(c_int)`, the signature required without `SA_SIGINFO`, and uses only
    // atomics, `kill`, and `_exit`, all async-signal-safe.
    INSTALL_HANDLERS.call_once(|| unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = record_termination_signal as *const () as usize;
        libc::sigemptyset(&mut action.sa_mask);
        action.sa_flags = libc::SA_RESTART;
        for signal in [libc::SIGHUP, libc::SIGINT, libc::SIGQUIT, libc::SIGTERM] {
            if libc::sigaction(signal, &action, std::ptr::null_mut()) != 0 {
                INSTALL_ERROR.store(
                    io::Error::last_os_error().raw_os_error().unwrap_or(-1),
                    Ordering::SeqCst,
                );
                break;
            }
        }
    });
    let error = INSTALL_ERROR.load(Ordering::SeqCst);
    if error == 0 {
        Ok(())
    } else if error > 0 {
        Err(io::Error::from_raw_os_error(error))
    } else {
        Err(io::Error::other("install verifier signal handlers"))
    }
}

/// Keeps signal cancellation deferred until the helper has been cleaned.
pub(super) struct HelperReservation;

impl Drop for HelperReservation {
    fn drop(&mut self) {
        ACTIVE_HELPERS.fetch_sub(1, Ordering::SeqCst);
    }
}

pub(super) fn pending_signal() -> Option<i32> {
    match PENDING_SIGNAL.load(Ordering::SeqCst) {
        0 => None,
        signal => Some(signal),
    }
}
