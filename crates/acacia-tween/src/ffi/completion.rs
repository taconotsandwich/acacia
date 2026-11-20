use crate::completion::{CompletionQueueFfi, CompletionTable};
use crate::pool::{TweenId, TweenPool};
use acacia_scripting_core::abi::{ArgError, Out, out_slice};
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{StatusCode, report};

use super::TweenCompletedFfi;

/// Register a completion callback by opaque id. The id is stored in the
/// `CompletionTable` and surfaced on the [`CompletionQueueFfi`] when the tween
/// finishes naturally or via [`acacia_tween_complete`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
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
        if prev != u32::MAX
            && let Some(table) = world.get_resource_mut::<CompletionTable>()
        {
            let _ = table.take(prev);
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
/// Unless `buffer_capacity` is zero, `out_buffer` must point to
/// `buffer_capacity` writable entries.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_drain_completions(
    out_buffer: *mut TweenCompletedFfi,
    buffer_capacity: u32,
    out_count: Out<'_, u32>,
) -> StatusCode {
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
        let take = out.len().min(queue.pending.len());
        for (slot, entry) in out.iter_mut().zip(queue.pending.drain(..take)) {
            slot.write(TweenCompletedFfi {
                tween_id_index: entry.tween_id_index,
                tween_id_generation: entry.tween_id_generation,
                entity: entry.entity_bits,
                callback_id: entry.callback_id,
            });
        }
        out_count.write(take as u32);
        StatusCode::Ok
    });
    result.unwrap_or(StatusCode::InternalError)
}
