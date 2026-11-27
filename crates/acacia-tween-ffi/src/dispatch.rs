use super::playback::boundary;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::{StatusCode, ffi::access::write_world};
use acacia_scripting_core::{abi::ArgError, report};
use acacia_tween::TweenCallbackFailure;

type Failures = Vec<TweenCallbackFailure>;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct TweenDispatchReportFfi {
    pub invoked: u32,
    pub released: u32,
    pub failure_count: u32,
    pub failures: *mut u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct TweenCallbackFailureFfi {
    pub session: u64,
    pub index: u32,
    pub generation: u32,
    pub message: *const u8,
    pub message_length: u32,
}

/// Dispatch one native epoch. Returned failure storage is owned by the caller
/// and must be released once. Success without failures allocates no report storage.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_drain_callbacks(
    output: Out<'_, TweenDispatchReportFfi>,
) -> StatusCode {
    dispatch_report(output, false)
}

/// Dispatch reset notifications while retaining the reset creation guard.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_reset_dispatch(
    output: Out<'_, TweenDispatchReportFfi>,
) -> StatusCode {
    dispatch_report(output, true)
}

fn dispatch_report(mut output: Out<'_, TweenDispatchReportFfi>, reset: bool) -> StatusCode {
    boundary(|| {
        if output.is_null() {
            return report("output", ArgError::Null { len: None });
        }
        output.reborrow().write(TweenDispatchReportFfi {
            invoked: 0,
            released: 0,
            failure_count: 0,
            failures: core::ptr::null_mut(),
        });
        write_world(|world| {
            let report = if reset {
                acacia_tween::runtime::session::drain_reset(world)
            } else {
                acacia_tween::TweenPlugin::drain_callbacks(world)
            };
            let failure_count = report.failures.len() as u32;
            let failures = if failure_count == 0 {
                core::ptr::null_mut()
            } else {
                Box::into_raw(Box::new(report.failures)).cast()
            };
            output.write(TweenDispatchReportFfi {
                invoked: report.invoked,
                released: report.released,
                failure_count,
                failures,
            });
            StatusCode::Ok
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

/// Inspect one failure; its message is borrowed from the retained report.
///
/// # Safety
/// `failures` is a live owned report pointer, unreleased throughout this call.
/// `output` points to writable aligned storage. The returned message remains
/// readable for message_length bytes until that report is released.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_callback_failure(
    failures: *const u8,
    index: u32,
    output: Out<'_, TweenCallbackFailureFfi>,
) -> StatusCode {
    boundary(|| {
        let failures = failures.cast::<Failures>();
        if output.is_null() {
            return report("output", ArgError::Null { len: None });
        }
        if failures.is_null() || !failures.is_aligned() {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller retains its report ownership through the read.
        let Some(failure) = (unsafe { &*failures }).get(index as usize) else {
            return StatusCode::InvalidArgument;
        };
        output.write(TweenCallbackFailureFfi {
            session: failure.playback.session,
            index: failure.playback.slot.index,
            generation: failure.playback.slot.generation,
            message: failure.message.as_ptr(),
            message_length: failure.message.len() as u32,
        });
        StatusCode::Ok
    })
}

/// # Safety
/// `failures` is null or an unreleased owned report pointer. Release must not
/// overlap a read of this pointer or any of its borrowed messages.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_callback_failures_release(failures: *mut u8) -> StatusCode {
    boundary(|| {
        if failures.is_null() {
            return StatusCode::Ok;
        }
        let failures = failures.cast::<Failures>();
        if !failures.is_aligned() {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller transfers the one Box ownership exactly once.
        drop(unsafe { Box::from_raw(failures) });
        StatusCode::Ok
    })
}
