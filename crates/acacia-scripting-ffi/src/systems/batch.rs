use acacia_ecs::world::World;
use acacia_scripting_core::dispatch::{
    ScriptBatchEntry, BATCH_FLAG_INVOKE, BATCH_FLAG_START, BATCH_FLAG_SYNC_IN, BATCH_FLAG_SYNC_OUT,
};
use acacia_scripting_core::script_host::CallbackMask;
use acacia_scripting_core::script_slot::ScriptSlot;

use super::slots::SlotSnapshot;

// ---------------------------------------------------------------------------
// Batch-entry construction for the single managed crossing per dispatch phase.
//
// Entry flags encode exactly the gating the per-script loops used to apply:
//
// - sync-in fires for enabled scripts that were started BEFORE this phase
//   (a script starting this Update must not read the blob before Start).
// - Start fires for enabled, unstarted scripts whose mask has CB_START.
// - the phase callback fires for enabled scripts that are started after the
//   phase's start pass (i.e. including scripts starting this Update).
// - sync-out fires for enabled scripts that are started after the start pass.
//
// Blob pointers are pre-resolved here, before the crossing. This is sound
// because the crossing runs inside the deferred-dispatch window: structural
// world changes requested by script callbacks are queued and applied only
// after the crossing returns, so component storage cannot move mid-batch.
// ---------------------------------------------------------------------------

/// Build the ordered entry array for the Update phase (Start + Update).
pub(super) fn build_update_batch(
    world: &mut World,
    slots: &[SlotSnapshot],
    entries: &mut Vec<ScriptBatchEntry>,
) {
    entries.clear();
    for s in slots {
        if s.enabled == 0 {
            continue;
        }
        let started_pre = s.started != 0;
        let mask = CallbackMask(s.callback_mask);

        let mut flags = 0u32;
        if !started_pre && mask.has(CallbackMask::CB_START) {
            flags |= BATCH_FLAG_START;
        }
        // Unstarted scripts are marked started between the start pass and the
        // update pass, so every enabled script is started by the update pass.
        if mask.has(CallbackMask::CB_UPDATE) {
            flags |= BATCH_FLAG_INVOKE;
        }

        let (blob_ptr, blob_size) = resolve_blob(world, s);
        if !blob_ptr.is_null() {
            if started_pre {
                flags |= BATCH_FLAG_SYNC_IN;
            }
            flags |= BATCH_FLAG_SYNC_OUT;
        }

        if flags == 0 {
            continue;
        }
        entries.push(ScriptBatchEntry {
            gc_handle: s.gc_handle,
            entity_bits: s.entity_bits,
            blob_ptr,
            blob_size,
            flags,
        });
    }
}

/// Build the ordered entry array for a tick phase (FixedUpdate or LateUpdate).
pub(super) fn build_tick_batch(
    world: &mut World,
    slots: &[SlotSnapshot],
    entries: &mut Vec<ScriptBatchEntry>,
    mask_bit: u8,
) {
    entries.clear();
    for s in slots {
        if s.enabled == 0 || s.started == 0 {
            continue;
        }

        let mut flags = 0u32;
        if CallbackMask(s.callback_mask).has(mask_bit) {
            flags |= BATCH_FLAG_INVOKE;
        }

        let (blob_ptr, blob_size) = resolve_blob(world, s);
        if !blob_ptr.is_null() {
            flags |= BATCH_FLAG_SYNC_IN | BATCH_FLAG_SYNC_OUT;
        }

        if flags == 0 {
            continue;
        }
        entries.push(ScriptBatchEntry {
            gc_handle: s.gc_handle,
            entity_bits: s.entity_bits,
            blob_ptr,
            blob_size,
            flags,
        });
    }
}

/// Mark every enabled, unstarted slot as started, in ECS and in the snapshot.
///
/// Runs after the Update-phase crossing and after the fatal check, preserving
/// the per-script path's semantics: a fatal reported during the phase panics
/// out before any script is marked started, while contained (ordinary) script
/// exceptions still leave every enabled script marked.
pub(super) fn mark_started(world: &mut World, slots: &mut [SlotSnapshot]) {
    for s in slots.iter_mut() {
        if s.enabled != 0 && s.started == 0 {
            unsafe {
                if let Some(ptr) = world.get_component_ptr_mut_by_id(s.entity, s.component_id) {
                    let slot = &mut *(ptr as *mut ScriptSlot);
                    slot.started = 1;
                    s.started = 1;
                }
            }
        }
    }
}

/// Pre-resolve the field-blob component pointer for a slot, mirroring the
/// per-script sync helpers: no blob component id, or a missing component on
/// the entity, yields a null pointer and no sync flags.
fn resolve_blob(world: &mut World, s: &SlotSnapshot) -> (*mut u8, u32) {
    if let Some(blob_cid) = s.field_blob_component_id {
        unsafe {
            if let Some(ptr) = world.get_component_ptr_mut_by_id(s.entity, blob_cid) {
                return (ptr, s.field_blob_size);
            }
        }
    }
    (std::ptr::null_mut(), 0)
}
