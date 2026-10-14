use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, atomic::Ordering},
};

use acacia_scripting_core::{StatusCode, ffi::access::write_world};

use crate::{
    error::TweenError,
    handle::{PlaybackLease, TweenHandle},
    lifecycle::TweenOutcome,
    runtime::{self, Control},
};

use crate::wire;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct TweenSnapshotFfi {
    pub elapsed: f64,
    pub duration: f64,
    pub progress: f64,
    pub cycle_progress: f64,
    pub time_scale: f64,
    pub completed_cycles: u64,
    pub session: u64,
    pub index: u32,
    pub generation: u32,
    pub state: u8,
    /// 255 while active; otherwise a TweenOutcome discriminant.
    pub outcome: u8,
    pub is_reversing: u8,
}

impl From<crate::TweenSnapshot> for TweenSnapshotFfi {
    fn from(snapshot: crate::TweenSnapshot) -> Self {
        Self {
            elapsed: snapshot.elapsed,
            duration: snapshot.duration,
            progress: snapshot.progress,
            cycle_progress: snapshot.cycle_progress,
            time_scale: snapshot.time_scale,
            completed_cycles: snapshot.completed_cycles,
            session: snapshot.id.session,
            index: snapshot.id.slot.index,
            generation: snapshot.id.slot.generation,
            state: snapshot.state as u8,
            outcome: snapshot.result.map_or(255, |r| r.outcome as u8),
            is_reversing: u8::from(snapshot.is_reversing),
        }
    }
}

pub(super) fn boundary(operation: impl FnOnce() -> StatusCode) -> StatusCode {
    catch_unwind(AssertUnwindSafe(operation)).unwrap_or(StatusCode::InternalError)
}

pub(super) fn status(error: TweenError) -> StatusCode {
    match error {
        TweenError::InvalidHandle => StatusCode::InvalidHandle,
        TweenError::CapacityExceeded => StatusCode::PoolFull,
        TweenError::MissingBinding => StatusCode::ComponentNotFound,
        _ => StatusCode::InvalidArgument,
    }
}

/// Validate a serialized symbolic clip without requiring an active world.
///
/// # Safety
/// `bytes` points to `length` readable bytes for this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_clip_validate_definition(
    bytes: *const u8,
    length: u32,
) -> StatusCode {
    boundary(|| {
        if bytes.is_null() || length == 0 || length > 16 * 1024 * 1024 {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller supplies length readable bytes, bounded to fit isize.
        let bytes = unsafe { core::slice::from_raw_parts(bytes, length as usize) };
        crate::TweenClip::deserialize(bytes).map_or_else(status, |_| StatusCode::Ok)
    })
}

/// Create one playback from a versioned flat clip description.
///
/// # Safety
/// `bytes` points to `length` readable bytes. `out_lease` is writable pointer
/// storage. On success its owned lease must be released exactly once. Observer
/// and marker IDs remain owned by the caller on failure, and by playback on success.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_clip_play(
    bytes: *const u8,
    length: u32,
    observer: u64,
    out_lease: *mut *mut u8,
) -> StatusCode {
    boundary(|| {
        if bytes.is_null()
            || out_lease.is_null()
            || length == 0
            || length > 16 * 1024 * 1024
            || !out_lease.is_aligned()
            || observer == 0
        {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller provides writable aligned pointer storage.
        unsafe {
            out_lease.write(core::ptr::null_mut());
        }
        // SAFETY: caller provides length readable bytes; the bounded length fits isize.
        let bytes = unsafe { core::slice::from_raw_parts(bytes, length as usize) };
        let clip = match wire::decode(bytes, observer) {
            Ok(clip) => clip,
            Err(error) => return status(error),
        };
        write_world(|world| {
            match clip.play(world) {
                Ok(handle) => {
                    let lease = handle.lease.expect("successful playback owns a lease");
                    lease.managed_observer.store(observer, Ordering::Release);
                    // SAFETY: writable output checked above; into_raw transfers one Arc reference.
                    unsafe {
                        out_lease.write(Arc::into_raw(lease).cast_mut().cast());
                    }
                    StatusCode::Ok
                }
                Err(error) => status(error),
            }
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

/// Release one owned lease; does not require an active world or kill playback.
///
/// # Safety
/// `lease` is null or an unreleased owned pointer returned by clip_play. It must
/// not be released concurrently with a read/control using that same ownership.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_lease_release(lease: *mut u8) -> StatusCode {
    boundary(|| {
        if lease.is_null() {
            return StatusCode::Ok;
        }
        let lease = lease.cast::<PlaybackLease>();
        if !lease.is_aligned() {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller transfers its one live Arc ownership back exactly once.
        drop(unsafe { Arc::from_raw(lease) });
        StatusCode::Ok
    })
}

/// Read retained state, including after slot reuse or world teardown.
///
/// # Safety
/// `lease` is a live owned lease and remains unreleased for this call.
/// `output` points to writable aligned TweenSnapshotFfi storage.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_lease_snapshot(
    lease: *const u8,
    output: *mut TweenSnapshotFfi,
) -> StatusCode {
    boundary(|| {
        let lease = lease.cast::<PlaybackLease>();
        if lease.is_null() || !lease.is_aligned() || output.is_null() || !output.is_aligned() {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: live Arc ownership keeps this shared lease valid for the call.
        let lease = unsafe { &*lease };
        let snapshot = lease.snapshot();
        // SAFETY: caller supplies writable aligned output; no references escape.
        unsafe {
            output.write(snapshot.into());
        }
        StatusCode::Ok
    })
}

/// Control playback. Operation 7 requests cancellation from any thread; other
/// operations use the active world's exclusive access.
///
/// # Safety
/// `lease` is a live owned lease and remains unreleased for this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_lease_control(
    lease: *const u8,
    operation: u8,
    value: f64,
) -> StatusCode {
    boundary(|| {
        let pointer = lease.cast::<PlaybackLease>();
        if pointer.is_null() || !pointer.is_aligned() {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller's owned lease remains alive. A new Arc reference pins it
        // across world access/reentrant native bookkeeping without borrowing it mutably.
        unsafe {
            Arc::increment_strong_count(pointer);
        }
        // SAFETY: consumes only the additional reference created immediately above.
        let lease = unsafe { Arc::from_raw(pointer) };
        if operation == 8 {
            lease.terminate(TweenOutcome::SessionReset);
            return StatusCode::Ok;
        }
        if operation == 7 {
            lease.cancel_requested.store(true, Ordering::Release);
            return StatusCode::Ok;
        }
        let control = match operation {
            0 => Control::Pause,
            1 => Control::Resume,
            2 => Control::Terminate(TweenOutcome::Killed),
            3 => Control::Terminate(TweenOutcome::Canceled),
            4 => Control::Complete,
            5 | 6 if value.is_finite() && value >= 0.0 => {
                if operation == 5 {
                    Control::Seek(value)
                } else {
                    Control::TimeScale(value)
                }
            }
            _ => return StatusCode::InvalidArgument,
        };
        let handle = TweenHandle { lease: Some(lease) };
        write_world(|world| {
            runtime::control(world, &handle, control).map_or_else(status, |()| StatusCode::Ok)
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

/// Advance a native timeline domain and enqueue managed deliveries.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_advance(delta: f64, clock: u8, phase: u8) -> StatusCode {
    boundary(|| {
        let clock = match wire::clock(clock) {
            Ok(v) => v,
            Err(e) => return status(e),
        };
        let phase = match wire::phase(phase) {
            Ok(v) => v,
            Err(e) => return status(e),
        };
        write_world(|world| {
            if let Err(error) = runtime::advance(world, delta, clock, phase) {
                return status(error);
            }
            if runtime::dispatch(world).is_empty() {
                StatusCode::Ok
            } else {
                StatusCode::InternalError
            }
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

/// Flush native notifications without advancing time.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_dispatch() -> StatusCode {
    boundary(|| {
        write_world(|world| {
            if runtime::dispatch(world).is_empty() {
                StatusCode::Ok
            } else {
                StatusCode::InternalError
            }
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

/// Advance Manual playback without invoking callbacks or draining notifications.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_advance_manual(delta: f64) -> StatusCode {
    boundary(|| {
        write_world(|world| {
            crate::TweenPlugin::advance_manual(world, delta)
                .map_or_else(status, |()| StatusCode::Ok)
        })
        .unwrap_or(StatusCode::InternalError)
    })
}
