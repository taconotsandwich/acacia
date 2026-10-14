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
