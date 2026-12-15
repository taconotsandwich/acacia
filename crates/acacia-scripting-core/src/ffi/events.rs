//! Unified FFI drain for [`EngineEventQueue`] across all domain blocks (`0x0000..=0x09FF`).

use acacia_events::{
    DRAIN_FLAG_ALLOW_UI_PROXY, EngineEventQueue, EventDrainQuery, FfiEngineEvent, FfiEngineEventBatchInfo,
    read_thread_event_proxy,
};
pub use acacia_events::{ThreadEventProxyReader, set_thread_event_proxy};

use crate::error_buffer::set_last_error;
use crate::ffi::access::write_world;
use crate::report;
use crate::status::StatusCode;
use acacia_ffi_abi::{Out, out_slice};

/// Reads or drains events from the active world's [`EngineEventQueue`].
///
/// # Safety
///
/// `out_events` is null when `event_capacity == 0`, or points to `event_capacity` writable
/// [`FfiEngineEvent`] entries. `out_arena` is null when `arena_capacity == 0`, or points to
/// `arena_capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_events_drain(
    domain_mask: u32,
    entity_filter: u64,
    cursor: u64,
    flags: u32,
    out_events: *mut FfiEngineEvent,
    event_capacity: i32,
    out_arena: *mut u8,
    arena_capacity: i32,
    mut out_info: Out<'_, FfiEngineEventBatchInfo>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_info.is_null() {
            return report("out_info", acacia_ffi_abi::ArgError::Null { len: None });
        }
        out_info.reborrow().write(FfiEngineEventBatchInfo::default());

        // SAFETY: Caller passes valid capacities matching `out_events` and `out_arena`, or null with 0.
        let event_slots = match unsafe { out_slice(out_events, event_capacity) } {
            Ok(slots) => slots,
            Err(err) => return report("out_events", err),
        };
        // SAFETY: Caller passes valid arena capacity matching `out_arena`, or null with 0.
        let arena_slots = match unsafe { out_slice(out_arena, arena_capacity) } {
            Ok(slots) => slots,
            Err(err) => return report("out_arena", err),
        };

        let query = EventDrainQuery {
            domain_mask,
            entity_filter,
            cursor,
            flags,
        };

        let info =
            write_world(|world| EngineEventQueue::ensure_mut(world).read_batch_uninit(query, event_slots, arena_slots))
                .or_else(|| {
                    ((flags & DRAIN_FLAG_ALLOW_UI_PROXY) != 0)
                        .then(|| read_thread_event_proxy(query, event_slots, arena_slots))
                        .flatten()
                });

        let Some(info) = info else {
            set_last_error("no world pointer set");
            return StatusCode::InternalError;
        };

        out_info.write(info);
        StatusCode::Ok
    })
}
