use crate::ffi_types::{FfiGesturePhase, FfiPanGesture, FfiPinchGesture};
use acacia_ffi_abi::query_out_slice;
use acacia_input::{GesturePhase, InputResource, PanGesture, PinchGesture};
use acacia_scripting_core::ffi::access::read_resource;
use acacia_scripting_core::report;

fn phase_to_ffi(phase: GesturePhase) -> FfiGesturePhase {
    match phase {
        GesturePhase::Started => FfiGesturePhase::STARTED,
        GesturePhase::Updated => FfiGesturePhase::UPDATED,
        GesturePhase::Ended => FfiGesturePhase::ENDED,
        GesturePhase::Canceled => FfiGesturePhase::CANCELED,
    }
}

fn pan_to_ffi(pan: PanGesture) -> FfiPanGesture {
    FfiPanGesture {
        phase: phase_to_ffi(pan.phase),
        pointer: pan.pointer,
        position_x: pan.position.x,
        position_y: pan.position.y,
        delta_x: pan.delta.x,
        delta_y: pan.delta.y,
    }
}

fn pinch_to_ffi(pinch: PinchGesture) -> FfiPinchGesture {
    FfiPinchGesture {
        phase: phase_to_ffi(pinch.phase),
        first_pointer: pinch.first_pointer,
        second_pointer: pinch.second_pointer,
        center_x: pinch.center.x,
        center_y: pinch.center.y,
        scale: pinch.scale,
        rotation_radians: pinch.rotation_radians,
    }
}

/// # Safety
/// `out` is null or points to `capacity` writable [`FfiPanGesture`] entries.
///
/// A negative `capacity`, or a misaligned non-null `out` with a nonzero
/// `capacity`, is refused with the last error set and returns `-1`; a null
/// `out` with non-negative `capacity` is a count query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_read_pan_gestures(window_id: u64, out: *mut FfiPanGesture, capacity: i32) -> i32 {
    acacia_ffi_abi::guard_or(
        || -1,
        || {
            // SAFETY: caller passes `out` as `capacity` writable entries, or null to query the count.
            let out = match unsafe { query_out_slice(out, capacity) } {
                Ok(out) => out,
                Err(err) => {
                    report("out", err);
                    return -1;
                }
            };
            read_resource::<InputResource, _>(|input| {
                let Ok(rec) = input.gestures.lock() else {
                    return 0;
                };
                let Some(frame) = rec.gameplay_frame(window_id) else {
                    return 0;
                };
                for (slot, pan) in out.iter_mut().zip(frame.pans.iter().copied()) {
                    slot.write(pan_to_ffi(pan));
                }
                i32::try_from(frame.pans.len()).unwrap_or(i32::MAX)
            })
            .unwrap_or(0)
        },
    )
}

/// # Safety
/// `out` is null or points to `capacity` writable [`FfiPinchGesture`] entries.
///
/// A negative `capacity`, or a misaligned non-null `out` with a nonzero
/// `capacity`, is refused with the last error set and returns `-1`; a null
/// `out` with non-negative `capacity` is a count query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_read_pinch_gestures(
    window_id: u64,
    out: *mut FfiPinchGesture,
    capacity: i32,
) -> i32 {
    acacia_ffi_abi::guard_or(
        || -1,
        || {
            // SAFETY: caller passes `out` as `capacity` writable entries, or null to query the count.
            let out = match unsafe { query_out_slice(out, capacity) } {
                Ok(out) => out,
                Err(err) => {
                    report("out", err);
                    return -1;
                }
            };
            read_resource::<InputResource, _>(|input| {
                let Ok(rec) = input.gestures.lock() else {
                    return 0;
                };
                let Some(frame) = rec.gameplay_frame(window_id) else {
                    return 0;
                };
                for (slot, pinch) in out.iter_mut().zip(frame.pinches.iter().copied()) {
                    slot.write(pinch_to_ffi(pinch));
                }
                i32::try_from(frame.pinches.len()).unwrap_or(i32::MAX)
            })
            .unwrap_or(0)
        },
    )
}
