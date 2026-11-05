use crate::completion::{CompletionQueueFfi, CompletionTable};
use crate::pool::{TweenId, TweenPool};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;

use super::TweenCompletedFfi;

/// Register a completion callback by opaque id. The id is stored in the
/// `CompletionTable` and surfaced on the [`CompletionQueueFfi`] when the tween
/// finishes naturally or via [`acacia_tween_complete`].
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_set_on_complete(
    index: u32,
    generation: u32,
    callback_id: u64,
) -> StatusCode {
    let result = with_world_mut(|world| {
        let id = TweenId { index, generation };
        if world.get_resource::<TweenPool>().is_none() {
            return StatusCode::InternalError;
        }
        // Validate the handle without holding a borrow on TweenPool while we
        // touch CompletionTable.
        {
            let Some(pool) = world.get_resource_mut::<TweenPool>() else {
                return StatusCode::InternalError;
            };
            if pool.get_mut(id).is_none() {
                return StatusCode::InvalidHandle;
            }
        }
        let Some(table) = world.get_resource_mut::<CompletionTable>() else {
            return StatusCode::InternalError;
        };
        let slot = table.reserve(callback_id);
        if slot == u32::MAX {
            return StatusCode::PoolFull;
        }
        let Some(pool) = world.get_resource_mut::<TweenPool>() else {
            return StatusCode::InternalError;
        };
        let Some(tween) = pool.get_mut(id) else {
            return StatusCode::InvalidHandle;
        };
        // If a completion was previously registered for this tween, release the
        // old slot back to the free list before overwriting.
        let prev = tween.completion;
        tween.completion = slot;
        if prev != u32::MAX {
            if let Some(table) = world.get_resource_mut::<CompletionTable>() {
                let _ = table.take(prev);
            }
        }
        StatusCode::Ok
    });
    result.unwrap_or(StatusCode::InternalError)
}

/// Drain up to `buffer_capacity` completion entries into `out_buffer`. The
/// number actually written is stored at `out_count`. A null `out_count` is
/// rejected; a null `out_buffer` with `buffer_capacity > 0` is also rejected.
/// A zero-capacity drain still returns the current queue length.
///
/// # Safety
///
/// `out_count` must be null or point to writable `u32` storage. `out_buffer`
/// must be null or point to at least `buffer_capacity` writable entries.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_drain_completions(
    out_buffer: *mut TweenCompletedFfi,
    buffer_capacity: u32,
    out_count: *mut u32,
) -> StatusCode {
    if out_count.is_null() {
        return StatusCode::InvalidArgument;
    }
    if out_buffer.is_null() && buffer_capacity > 0 {
        return StatusCode::InvalidArgument;
    }
    let result = with_world_mut(|world| {
        let Some(queue) = world.get_resource_mut::<CompletionQueueFfi>() else {
            // SAFETY: out_count was null-checked above.
            unsafe {
                core::ptr::write(out_count, 0);
            }
            return StatusCode::Ok;
        };
        let take = (buffer_capacity as usize).min(queue.pending.len());
        for (i, entry) in queue.pending.drain(..take).enumerate() {
            // SAFETY: 0 <= i < take <= buffer_capacity, and out_buffer was
            // either non-null with at least buffer_capacity entries (caller
            // contract) or take == 0 (no writes happen).
            unsafe {
                core::ptr::write(
                    out_buffer.add(i),
                    TweenCompletedFfi {
                        tween_id_index: entry.tween_id_index,
                        tween_id_generation: entry.tween_id_generation,
                        entity: entry.entity_bits,
                        callback_id: entry.callback_id,
                    },
                );
            }
        }
        // SAFETY: out_count is null-checked above.
        unsafe {
            core::ptr::write(out_count, take as u32);
        }
        StatusCode::Ok
    });
    result.unwrap_or(StatusCode::InternalError)
}
