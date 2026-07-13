use acacia_ecs::world::World;
use acacia_scripting_core::script_host::CallbackMask;
use acacia_scripting_core::script_packet::{
    DispatchPhaseEntry, PHASE_ENTRY_FLAG_INVOKE, PHASE_ENTRY_FLAG_START,
};
use acacia_scripting_core::script_slot::ScriptSlot;

use super::index::{DispatchIndexKey, ScriptDispatchIndex};

// ---------------------------------------------------------------------------
// Batch-entry construction for the single managed crossing per dispatch phase.
//
// Entry flags encode exactly the gating the per-script loops used to apply:
//
// - Start fires for enabled, unstarted scripts whose mask has CB_START.
// - the phase callback fires for enabled scripts that are started after the
//   phase's start pass (i.e. including scripts starting this Update).
// ---------------------------------------------------------------------------

/// Build the ordered entry array for the Update phase (Start + Update).
pub(super) fn build_update_batch(
    index: &ScriptDispatchIndex,
    entries: &mut Vec<DispatchPhaseEntry>,
    started: &mut Vec<DispatchIndexKey>,
) {
    entries.clear();
    started.clear();
    for s in index.ordered() {
        if !s.phase_active_in_hierarchy || s.enabled == 0 {
            continue;
        }
        let mask = CallbackMask(s.callback_mask);

        let mut flags = 0u32;
        if s.started == 0 && mask.has(CallbackMask::CB_START) {
            flags |= PHASE_ENTRY_FLAG_START;
        }
        if s.started == 0 {
            started.push(s.key);
        }
        // Unstarted scripts are marked started between the start pass and the
        // update pass, so every enabled script is started by the update pass.
        if mask.has(CallbackMask::CB_UPDATE) {
            flags |= PHASE_ENTRY_FLAG_INVOKE;
        }

        if flags == 0 {
            continue;
        }
        entries.push(DispatchPhaseEntry {
            gc_handle: s.gc_handle,
            entity_bits: s.entity_bits,
            script_type_id: s.script_type_id,
            flags,
        });
    }
}

/// Build the ordered entry array for a tick phase (FixedUpdate or LateUpdate).
pub(super) fn build_tick_batch(
    index: &ScriptDispatchIndex,
    entries: &mut Vec<DispatchPhaseEntry>,
    mask_bit: u8,
) {
    entries.clear();
    for s in index.ordered() {
        if !s.phase_active_in_hierarchy || s.enabled == 0 || s.started == 0 {
            continue;
        }

        let mut flags = 0u32;
        if CallbackMask(s.callback_mask).has(mask_bit) {
            flags |= PHASE_ENTRY_FLAG_INVOKE;
        }

        if flags == 0 {
            continue;
        }
        entries.push(DispatchPhaseEntry {
            gc_handle: s.gc_handle,
            entity_bits: s.entity_bits,
            script_type_id: s.script_type_id,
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
pub(super) fn mark_started(world: &mut World, started: &[DispatchIndexKey]) {
    for key in started {
        unsafe {
            if let Some(ptr) = world.get_component_ptr_mut_by_id(key.entity, key.component_id) {
                let slot = &mut *(ptr as *mut ScriptSlot);
                slot.started = 1;
            }
        }
    }
    if let Some(index) = world.get_resource_mut::<ScriptDispatchIndex>() {
        for &key in started {
            index.mark_started(key);
        }
    }
}
