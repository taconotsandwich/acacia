use super::TweenCompletedFfi;
use acacia_scripting_core::abi::{ArgError, Out, out_slice};
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{StatusCode, report};
use acacia_tween::completion::CompletionQueueFfi;

/// Drain up to `buffer_capacity` completion entries into `out_buffer`. The
/// number actually written is stored at `out_count`. A null `out_count` is
/// rejected; a null `out_buffer` with `buffer_capacity > 0` is also rejected.
/// A zero-capacity drain still returns the current queue length.
///
/// # Safety
///
/// Unless `buffer_capacity` is zero, `out_buffer` must point to
/// `buffer_capacity` writable entries.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_drain_completions(
    out_buffer: *mut TweenCompletedFfi,
    buffer_capacity: u32,
    out_count: Out<'_, u32>,
) -> StatusCode {
    super::error::boundary(|| {
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
        }
        // SAFETY: C# passes `out_buffer` as `buffer_capacity` writable entries.
        let out = match unsafe { out_slice(out_buffer, buffer_capacity) } {
            Ok(out) => out,
            Err(err) => return report("out_buffer", err),
        };
        let result = with_world_mut(|world| {
            let Some(queue) = world.get_resource_mut::<CompletionQueueFfi>() else {
                out_count.write(0);
                return StatusCode::Ok;
            };
            if out.is_empty() {
                out_count.write(queue.pending.len() as u32);
                return StatusCode::Ok;
            }
            let take = out.len().min(queue.pending.len());
            for (slot, entry) in out.iter_mut().zip(queue.pending.drain(..take)) {
                slot.write(TweenCompletedFfi {
                    tween_id_index: entry.tween_id_index,
                    tween_id_generation: entry.tween_id_generation,
                    entity: entry.entity_bits,
                    callback_id: entry.callback_id,
                    invoke: entry.invoke,
                    value_shape: entry.value_shape,
                    value_x: entry.value[0],
                    value_y: entry.value[1],
                    value_z: entry.value[2],
                    value_w: entry.value[3],
                });
            }
            out_count.write(take as u32);
            StatusCode::Ok
        });
        result.unwrap_or(StatusCode::InternalError)
    })
}
