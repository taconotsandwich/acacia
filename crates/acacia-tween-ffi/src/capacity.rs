use super::playback::{boundary, status};
use acacia_scripting_core::abi::{In, Out, required};
use acacia_scripting_core::{StatusCode, ffi::access::write_world};
use acacia_scripting_core::{abi::ArgError, report};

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

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_init_capacity(capacity: In<'_, TweenCapacityFfi>) -> StatusCode {
    boundary(|| {
        let capacity = match required(capacity) {
            Ok(value) => value,
            Err(err) => return report("capacity", err),
        };
        write_world(|world| {
            acacia_tween::TweenPlugin::initialize(
                world,
                acacia_tween::TweenCapacity {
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

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_get_statistics(output: Out<'_, TweenStatisticsFfi>) -> StatusCode {
    boundary(|| {
        if output.is_null() {
            return report("output", ArgError::Null { len: None });
        }
        write_world(|world| {
            let stats = acacia_tween::TweenPlugin::get_statistics(world);
            output.write(TweenStatisticsFfi {
                live_tweens: stats.live_tweens,
                live_sequences: stats.live_sequences,
                reserved_callbacks: stats.reserved_callbacks,
                pending_notifications: stats.pending_notifications,
            });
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
    mut applied: Out<'_, u8>,
) -> StatusCode {
    boundary(|| {
        let lease = lease.cast::<acacia_tween::handle::PlaybackLease>();
        if applied.is_null() {
            return report("applied", ArgError::Null { len: None });
        }
        if lease.is_null() || !lease.is_aligned() || kind > 1 {
            return StatusCode::InvalidArgument;
        }
        applied.reborrow().write(0);
        // SAFETY: caller retains the lease for this shared borrow.
        let lease = unsafe { &*lease };
        match lease.reserve_managed_observer(kind as usize) {
            Ok(value) => {
                applied.write(u8::from(value));
                StatusCode::Ok
            }
            Err(error) => status(error),
        }
    })
}
