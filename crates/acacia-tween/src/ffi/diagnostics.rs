use acacia_scripting_core::{StatusCode, ffi::access::read_world};

use super::{TweenSnapshotFfi, playback::boundary};

/// Copy active root snapshots in dense storage order. Offset permits bounded
/// caller buffers; callers must not mutate playback between chunks. Zero
/// capacity or an offset past the live count copies zero records.
///
/// # Safety
/// `out_count` points to writable aligned u32 storage. For nonzero capacity,
/// `output` points to capacity writable aligned records, disjoint from out_count.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_copy_snapshots(
    offset: u32,
    output: *mut TweenSnapshotFfi,
    capacity: u32,
    out_count: *mut u32,
) -> StatusCode {
    boundary(|| {
        if out_count.is_null()
            || !out_count.is_aligned()
            || (capacity != 0 && (output.is_null() || !output.is_aligned()))
            || capacity as usize > isize::MAX as usize / size_of::<TweenSnapshotFfi>()
        {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller supplies checked aligned output storage.
        unsafe {
            out_count.write(0);
        }
        read_world(|world| {
            let Some(runtime) = world.get_resource::<crate::runtime::TweenRuntime>() else {
                return StatusCode::Ok;
            };
            let mut count = 0;
            for snapshot in runtime
                .snapshots()
                .skip(offset as usize)
                .take(capacity as usize)
            {
                // SAFETY: each index is below capacity; caller owns the output array.
                unsafe {
                    output.add(count).write(snapshot.into());
                }
                count += 1;
            }
            // SAFETY: caller supplies disjoint aligned count storage.
            unsafe {
                out_count.write(count as u32);
            }
            StatusCode::Ok
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TweenAdvanceDiagnosticFfi {
    pub clock: u8,
    pub phase: u8,
    pub has_error: u8,
    pub last_error: u8,
    pub consecutive_rejections: u64,
    pub discarded_time: f64,
}

/// # Safety
/// `out_count` is aligned writable storage. `output` holds `capacity` aligned
/// writable records disjoint from the count, or may be null for zero capacity.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_copy_scheduled_diagnostics(
    output: *mut TweenAdvanceDiagnosticFfi,
    capacity: u32,
    out_count: *mut u32,
) -> StatusCode {
    boundary(|| {
        if out_count.is_null()
            || !out_count.is_aligned()
            || (capacity != 0 && (output.is_null() || !output.is_aligned()))
            || capacity as usize > isize::MAX as usize / size_of::<TweenAdvanceDiagnosticFfi>()
        {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller provides aligned count storage.
        unsafe {
            out_count.write(0);
        }
        read_world(|world| {
            let mut values = [crate::TweenAdvanceDiagnostic::default(); 8];
            let count = crate::TweenPlugin::copy_scheduled_diagnostics(
                world,
                &mut values[..(capacity as usize).min(8)],
            );
            for (index, value) in values[..count].iter().enumerate() {
                // SAFETY: index < count <= capacity and caller owns the buffer.
                unsafe {
                    output.add(index).write(TweenAdvanceDiagnosticFfi {
                        clock: value.clock as u8,
                        phase: value.phase as u8,
                        has_error: u8::from(value.last_error.is_some()),
                        last_error: value.last_error.map_or(0, |error| error as u8),
                        consecutive_rejections: value.consecutive_rejections,
                        discarded_time: value.discarded_time,
                    });
                }
            }
            // SAFETY: caller provides disjoint count storage.
            unsafe {
                out_count.write(count as u32);
            }
            StatusCode::Ok
        })
        .unwrap_or(StatusCode::InternalError)
    })
}
