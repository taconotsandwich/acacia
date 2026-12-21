use super::error::status;
use super::playback::boundary;
use acacia_ffi_abi::{ArgError, Out, SyncHandleTable};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{StatusCode, ffi::access::write_world, report};
use acacia_tween::{TweenCallbackFailure, TweenError};

type Failures = Vec<TweenCallbackFailure>;

static FAILURES: SyncHandleTable<Failures> = SyncHandleTable::new();

#[repr(C)]
#[derive(Clone, Copy)]
pub struct TweenDispatchReportFfi {
    pub invoked: u32,
    pub released: u32,
    pub failure_count: u32,
    pub failures: u64,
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
pub extern "C" fn acacia_tween_drain_callbacks(output: Out<'_, TweenDispatchReportFfi>) -> StatusCode {
    dispatch_report(output, false)
}

/// Dispatch reset notifications while retaining the reset creation guard.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_reset_dispatch(output: Out<'_, TweenDispatchReportFfi>) -> StatusCode {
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
            failures: 0,
        });
        write_world(|world| {
            let report = if reset {
                acacia_tween::runtime::session::drain_reset(world)
            } else {
                acacia_tween::TweenPlugin::drain_callbacks(world)
            };
            let failure_count = report.failures.len() as u32;
            let failures = if failure_count == 0 {
                0
            } else {
                let Some(handle) = FAILURES.insert(report.failures) else {
                    return status(TweenError::CapacityExceeded);
                };
                handle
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

/// Inspect one failure; its message is borrowed from the retained report until
/// that report handle is released.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_callback_failure(
    failures: u64,
    index: u32,
    output: Out<'_, TweenCallbackFailureFfi>,
) -> StatusCode {
    boundary(|| {
        if output.is_null() {
            return report("output", ArgError::Null { len: None });
        }
        match FAILURES.with_checked(failures, "tween callback failures", |entries| {
            entries.get(index as usize).map(|failure| {
                let slot = acacia_tween::engine::tween_id_slot(failure.playback);
                TweenCallbackFailureFfi {
                    session: acacia_tween::engine::tween_id_session(failure.playback),
                    index: slot.index,
                    generation: slot.generation,
                    message: failure.message.as_ptr(),
                    message_length: failure.message.len() as u32,
                }
            })
        }) {
            Ok(Some(entry)) => {
                output.write(entry);
                StatusCode::Ok
            }
            Ok(None) => StatusCode::InvalidArgument,
            Err(err) => err.into(),
        }
    })
}

/// Release one failure report handle returned by callback dispatch.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_callback_failures_release(failures: u64) -> StatusCode {
    boundary(|| {
        if failures == 0 {
            set_last_error("null tween callback failures handle");
            return StatusCode::InvalidArgument;
        }
        if FAILURES.remove(failures).is_some() {
            StatusCode::Ok
        } else {
            set_last_error(&format!("tween callback failures handle {failures} is not live"));
            StatusCode::InvalidHandle
        }
    })
}
