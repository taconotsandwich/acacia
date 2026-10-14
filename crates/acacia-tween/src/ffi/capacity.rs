use super::playback::{boundary, status};
use acacia_scripting_core::{StatusCode, ffi::access::write_world};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct TweenCapacityFfi {
    pub tweens: u32,
    pub sequences: u32,
    pub timeline_nodes: u32,
    pub callbacks: u32,
    pub pending_notifications: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct TweenStatisticsFfi {
    pub live_tweens: u32,
    pub live_sequences: u32,
    pub reserved_callbacks: u32,
    pub pending_notifications: u32,
}

/// # Safety
/// `capacity` points to readable, aligned configuration storage.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_init_capacity(
    capacity: *const TweenCapacityFfi,
) -> StatusCode {
    boundary(|| {
        if capacity.is_null() || !capacity.is_aligned() {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller guarantees readable aligned storage for this call.
        let capacity = unsafe { capacity.read() };
        write_world(|world| {
            crate::TweenPlugin::initialize(
                world,
                crate::TweenCapacity {
                    tweens: capacity.tweens,
                    sequences: capacity.sequences,
                    timeline_nodes: capacity.timeline_nodes,
                    callbacks: capacity.callbacks,
                    pending_notifications: capacity.pending_notifications,
                },
            )
            .map_or_else(status, |()| StatusCode::Ok)
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

/// # Safety
/// `output` points to writable, aligned statistics storage.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_get_statistics(
    output: *mut TweenStatisticsFfi,
) -> StatusCode {
    boundary(|| {
        if output.is_null() || !output.is_aligned() {
            return StatusCode::InvalidArgument;
        }
        write_world(|world| {
            let stats = crate::TweenPlugin::get_statistics(world);
            // SAFETY: caller guarantees writable aligned output storage.
            unsafe {
                output.write(TweenStatisticsFfi {
                    live_tweens: stats.live_tweens,
                    live_sequences: stats.live_sequences,
                    reserved_callbacks: stats.reserved_callbacks,
                    pending_notifications: stats.pending_notifications,
                });
            }
            StatusCode::Ok
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

/// Reserve or replace one managed handler. Registration after native terminal
/// dispatch is ignored, matching native handle registration semantics.
///
/// # Safety
/// `lease` is a retained playback lease; `applied` is writable byte storage.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_lease_observe(
    lease: *const u8,
    kind: u8,
    applied: *mut u8,
) -> StatusCode {
    boundary(|| {
        let lease = lease.cast::<crate::handle::PlaybackLease>();
        if lease.is_null() || !lease.is_aligned() || applied.is_null() || kind > 1 {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller retains the lease and supplies writable output.
        let lease = unsafe {
            applied.write(0);
            &*lease
        };
        let mut observers = lease.observers.lock().unwrap_or_else(|p| p.into_inner());
        if observers.delivered {
            return StatusCode::Ok;
        }
        if observers.managed_reservations[kind as usize].is_none() {
            let reservation = match lease.callback_budget.reserve(1) {
                Ok(value) => value,
                Err(error) => return status(error),
            };
            observers.managed_reservations[kind as usize] = Some(reservation);
        }
        // SAFETY: output was checked above.
        unsafe {
            applied.write(1);
        }
        StatusCode::Ok
    })
}
