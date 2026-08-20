use acacia_ecs::world::World;
use acacia_scripting_core::script_host::CallbackMask;
use acacia_scripting_core::script_packet::{
    DispatchPhaseEntry, PHASE_ENTRY_FLAG_INVOKE, PHASE_ENTRY_FLAG_START,
};
use acacia_scripting_core::ManagedScriptStore;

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
    mask_bit: u8,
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
mod tests {
    use acacia_ecs::{Disabled, DisabledByParent};
    use acacia_scripting_core::script_host::{GCHandle, ScriptTypeId};
    use acacia_scripting_core::script_slot::ScriptSlot;
    use acacia_scripting_core::{ManagedScriptEntry, ScriptTypeMap};

    use super::*;
    use crate::systems::index::{ensure_dispatch_index, index_attached_script};

    #[test]
    fn marking_started_skips_same_key_replacement_attachment() {
        let mut world = World::new();
        world.register_component::<Disabled>("Disabled");
        world.register_component::<DisabledByParent>("DisabledByParent");
        let entity = world.spawn();
        let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
        let script_type_id = ScriptTypeId(1);
        let mask = CallbackMask(CallbackMask::CB_START);
        let mut script_types = ScriptTypeMap::new();
        script_types.register(
            script_type_id,
            "Game.Script".to_string(),
            0x7259_7cc5_c88d_4883,
            mask,
        );
        world.insert_resource(script_types);

        let original_slot = ScriptSlot::new(GCHandle(11), entity_bits, mask);
        let mut store = ManagedScriptStore::new();
        store
            .insert(
                entity,
                script_type_id,
                ManagedScriptEntry::new(original_slot, Vec::new()),
                0,
            )
            .unwrap();
        world.insert_resource(store);
        assert!(ensure_dispatch_index(&mut world));

        let mut phase_entries = Vec::new();
        let mut started = Vec::new();
        build_update_batch(
            &world.resource::<ScriptDispatchIndex>(),
            &mut phase_entries,
            &mut started,
        );
        assert_eq!(started.len(), 1);

        let replacement_slot = ScriptSlot::new(GCHandle(22), entity_bits, mask);
        let revisions_before = world.resource::<ManagedScriptStore>().revisions();
        let store = world.resource_mut::<ManagedScriptStore>();
        store.remove(entity, script_type_id).unwrap();
        store
            .insert(
                entity,
                script_type_id,
                ManagedScriptEntry::new(replacement_slot, Vec::new()),
                0,
            )
            .unwrap();
        index_attached_script(&mut world, entity, script_type_id, revisions_before);

        mark_started(&mut world, &started);
        assert!(ensure_dispatch_index(&mut world));

        assert!(!world
            .resource::<ManagedScriptStore>()
            .get(entity, script_type_id)
            .unwrap()
            .slot()
            .is_started());
        assert_eq!(
            world
                .resource::<ScriptDispatchIndex>()
                .ordered()
                .next()
                .unwrap()
                .started,
            0
        );
    }
}
