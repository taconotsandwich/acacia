use acacia_ecs::world::World;
use acacia_scripting_core::ManagedScriptStore;
use acacia_scripting_core::script_host::CallbackMask;
use acacia_scripting_core::script_packet::{
    DispatchLifecycleEntry, DispatchPhaseEntry, PHASE_ENTRY_FLAG_INVOKE, PHASE_ENTRY_FLAG_START,
};

use super::index::{DispatchAttachmentKey, ScriptDispatchIndex};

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
    started: &mut Vec<DispatchAttachmentKey>,
) {
    entries.clear();
    started.clear();
    for s in index.update_phase() {
        if !s.phase_active_in_hierarchy || s.enabled == 0 {
            continue;
        }
        let mask = CallbackMask(s.callback_mask);

        let mut flags = 0u32;
        if s.started == 0 && mask.has(CallbackMask::CB_START) {
            flags |= PHASE_ENTRY_FLAG_START;
        }
        if s.started == 0 {
            started.push(DispatchAttachmentKey {
                key: s.key,
                attachment_identity: s.attachment_identity,
            });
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
    mask_bit: u16,
) {
    entries.clear();
    for s in index.tick_phase(mask_bit) {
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

/// Build the entry array for one application signal (`OnApplicationQuit`,
/// `OnApplicationFocusGained`, `OnApplicationFocusLost`).
///
/// Same gate as a tick phase - active in hierarchy, enabled, started - because
/// an application signal is a notification to a *live* script: one that has not
/// run its `Start` yet is not told the application gained focus or is quitting.
/// The entries are lifecycle entries, not phase entries: an application signal
/// carries no per-phase flags and no delta time, so it rides the same
/// `DispatchControlBatch::Lifecycle` vehicle as Awake/Enable/Disable/Destroy.
pub(super) fn build_signal_batch(
    index: &ScriptDispatchIndex,
    entries: &mut Vec<DispatchLifecycleEntry>,
    mask_bit: u16,
) {
    entries.clear();
    for s in index.signal_phase(mask_bit) {
        if !s.phase_active_in_hierarchy || s.enabled == 0 || s.started == 0 {
            continue;
        }
        entries.push(DispatchLifecycleEntry {
            gc_handle: s.gc_handle,
            entity_bits: s.entity_bits,
            script_type_id: s.script_type_id,
        });
    }
}

/// Mark every enabled, unstarted slot in managed storage and the dispatch index.
///
/// Runs after the Update-phase crossing and after the fatal check, preserving
/// the per-script path's semantics: a fatal reported during the phase panics
/// out before any script is marked started, while contained (ordinary) script
/// exceptions still leave every enabled script marked.
pub(crate) fn mark_started(world: &mut World, started: &[DispatchAttachmentKey]) {
    let Some(store) = world.get_resource_mut::<ManagedScriptStore>() else {
        return;
    };
    let revisions_before = store.revisions();
    for attachment in started {
        store.mark_started(
            attachment.key.entity,
            attachment.key.script_type_id,
            attachment.attachment_identity,
        );
    }
    let revisions_after = store.revisions();
    if let Some(index) = world.get_resource_mut::<ScriptDispatchIndex>() {
        if index.accept_state_change(revisions_before, revisions_after) {
            index.mark_started(started);
        }
    }
}

#[cfg(test)]
#[path = "../tests/systems/batch/mod.rs"]
mod tests;
