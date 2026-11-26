use acacia_scripting_core::StatusCode;

use acacia_tween::handle::PlaybackLease;

use super::{TweenSnapshotFfi, error::boundary};

/// Attach the managed wait bridge independently of deferred user callbacks.
/// A successful registration signals once, including when already retired.
///
/// # Safety
/// `lease` remains owned for this call. `callback` and `context` stay valid until
/// notification, which may occur before this call returns or on the retiring
/// thread. The callback must not unwind, access the world, or invoke user code.
/// Its snapshot is readable only during notification. On failure, ownership of
/// context stays with the caller; on success the callback must release it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_lease_wait(
    lease: *const u8,
    callback: Option<unsafe extern "C" fn(*mut u8, *const TweenSnapshotFfi)>,
    context: *mut u8,
) -> StatusCode {
    boundary(|| {
        let lease = lease.cast::<PlaybackLease>();
        let Some(callback) = callback else {
            return StatusCode::InvalidArgument;
        };
        if lease.is_null() || !lease.is_aligned() || context.is_null() {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller retains an owned lease for the complete registration.
        let lease = unsafe { &*lease };
        let context = context as usize;
        let notify = Box::new(move |snapshot: acacia_tween::TweenSnapshot| {
            let snapshot = TweenSnapshotFfi::from(snapshot);
            // SAFETY: the caller guarantees callback/context lifetime and thread
            // safety. FnOnce consumes this registration; snapshot stays on stack.
            unsafe { callback(context as *mut u8, &snapshot) };
        });
        if lease.observe_retirement(notify) {
            StatusCode::Ok
        } else {
            StatusCode::InvalidArgument
        }
    })
}
