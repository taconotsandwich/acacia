//! Managed script teardown fired when an entity is despawned.
//!
//! Every despawn -- immediate node/entity destroys, the deferred command-buffer
//! flush, recursive subtree despawns, and timer-delayed destroys ticked by the
//! ECS schedule -- flows through the single ECS choke point `World::despawn`,
//! which invokes registered despawn observers *before* the entity's storage is
//! removed. The scripting layer registers one such observer (see
//! `acacia_scripting_ffi::systems::install_script_teardown_observer`) that calls
//! [`fire_entity_script_teardown`]. This module is that observer's payload; it
//! does not know or care which despawn path triggered it.
//!
//! Teardown mirrors the per-script teardown performed by `acacia_script_detach`:
//! it fires `OnDisable` (when the instance was enabled) followed by `OnDestroy`
//! for every script attached to the entity. The managed `OnDestroy` handler is
//! what cancels the script's `Destroyed` token, unregisters it from the managed
//! component store, and frees its `GCHandle`; without this hook a despawn leaks
//! the handle and never tears the script down.
//!
//! A parallel UI-framework effort will emit its `Unmounted` event from an
//! analogous despawn observer — this is the managed-script instance of that
//! shared ECS mechanism.
//!
//! Teardown fires *only* the managed callbacks; the caller's despawn removes the
//! actual `ScriptSlot` component storage. It is a safe no-op when no managed
//! runtime is attached (no [`ScriptTypeMap`]/[`ScriptDispatcher`], as in
//! pure-native worlds) and when the entity carries no script slots. It is
//! idempotent: a script already detached leaves no slot to find, and the managed
//! `OnDestroy` handler tolerates an already-freed handle, so a detach-then-
//! despawn (or a double despawn) never double-frees.

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::world::World;

use crate::dispatch::ScriptDispatcher;
use crate::script_host::CallbackMask;
use crate::script_slot::ScriptSlot;
use crate::script_type_map::ScriptTypeMap;
use crate::{FfiEntity, FfiScriptReferenceCollected, ScriptReferenceTable, StatusCode};

/// Snapshot of one script slot, taken before any callback fires so the managed
/// callbacks cannot observe a half-torn-down entity.
struct TeardownSlot {
    gc_handle: u64,
    entity_bits: u64,
    mask: CallbackMask,
    was_enabled: bool,
}

/// Fire managed teardown (`OnDisable` then `OnDestroy`) for every script
/// attached to `entity`, immediately before the entity is despawned.
///
/// Call this while holding `&mut World` at the despawn site, *before* the
/// entity's storage is removed. Safe no-op when the managed runtime is absent or
/// the entity has no scripts.
pub fn fire_entity_script_teardown(world: &mut World, entity: Entity) {
    // Collect the registered script component ids up front so the ScriptTypeMap
    // borrow is released before we touch component storage.
    let comp_ids: Vec<ComponentTypeId> = match world.get_resource::<ScriptTypeMap>() {
        Some(stm) => stm.iter_script_components().map(|(cid, _)| *cid).collect(),
        None => return,
    };
    if comp_ids.is_empty() {
        return;
    }

    // Snapshot every attached script slot before firing any callback, mirroring
    // the per-script read in `acacia_script_detach`.
    let mut pending: Vec<TeardownSlot> = Vec::new();
    for comp_id in comp_ids {
        // SAFETY: read-only view of the fixed-size `ScriptSlot` stored in the
        // archetype column for this script type. `ScriptSlot` is `Copy`.
        let Some(ptr) = (unsafe { world.get_component_ptr_mut_by_id(entity, comp_id) }) else {
            continue;
        };
        let slot = unsafe { *(ptr as *const ScriptSlot) };
        // A zero handle is a pending/neutralized placeholder (e.g. a cloned slot
        // awaiting its fresh managed shell), never a live managed instance.
        // Firing OnDisable/OnDestroy on it would dispatch to a null handle.
        if slot.gc_handle == 0 {
            continue;
        }
        pending.push(TeardownSlot {
            gc_handle: slot.gc_handle,
            entity_bits: slot.entity_bits,
            mask: slot.mask(),
            was_enabled: slot.is_enabled(),
        });
    }
    if pending.is_empty() {
        return;
    }

    // Resolve the managed lifecycle callbacks; without a dispatcher there is
    // nothing to invoke.
    let (on_disable, on_destroy) = match world.get_resource::<ScriptDispatcher>() {
        Some(dispatcher) => (dispatcher.on_disable, dispatcher.on_destroy),
        None => return,
    };

    // Fire OnDisable (only for instances that were enabled) then OnDestroy for
    // each script, matching the detach teardown order. No world borrow is held
    // across the callbacks.
    for slot in pending {
        if slot.was_enabled && slot.mask.has(CallbackMask::CB_ON_DISABLE) {
            if let Some(f) = on_disable {
                unsafe { f(slot.gc_handle, slot.entity_bits) };
                crate::script_fatal::bail_if_fatal();
            }
        }
        if slot.mask.has(CallbackMask::CB_DESTROY) {
            if let Some(f) = on_destroy {
                unsafe { f(slot.gc_handle, slot.entity_bits) };
                crate::script_fatal::bail_if_fatal();
            }
        }
    }
}

pub fn fire_entity_reference_teardown(world: &mut World, entity: Entity) {
    let Some(table) = world.get_component_mut::<ScriptReferenceTable>(entity) else {
        return;
    };
    let owner = table.owner().get();
    let records = table
        .drain_gc_handles()
        .into_iter()
        .map(|drained| FfiScriptReferenceCollected {
            table_owner_id: owner,
            reference_id: drained.id().get(),
            concrete_type_id: drained.concrete_type_id(),
            layout_id: drained.layout_id().get(),
            gc_handle: drained.gc_handle().0,
        })
        .collect::<Vec<_>>();
    if !world.remove_component::<ScriptReferenceTable>(entity) {
        panic!("script reference table disappeared during entity teardown");
    }
    dispatch_reference_batches(world, vec![(entity, records)]);
}

pub fn drain_all_reference_handles(world: &mut World) -> usize {
    let mut batches = Vec::new();
    for (entity, pointer) in
        world.iter_component_by_id_mut(ComponentTypeId::of::<ScriptReferenceTable>())
    {
        let table = unsafe { &mut *(pointer as *mut ScriptReferenceTable) };
        let owner = table.owner().get();
        let records = table
            .drain_gc_handles()
            .into_iter()
            .map(|drained| FfiScriptReferenceCollected {
                table_owner_id: owner,
                reference_id: drained.id().get(),
                concrete_type_id: drained.concrete_type_id(),
                layout_id: drained.layout_id().get(),
                gc_handle: drained.gc_handle().0,
            })
            .collect::<Vec<_>>();
        if !records.is_empty() {
            batches.push((entity, records));
        }
    }
    let count = batches.iter().map(|(_, records)| records.len()).sum();
    dispatch_reference_batches(world, batches);
    count
}

fn dispatch_reference_batches(
    world: &World,
    batches: Vec<(Entity, Vec<FfiScriptReferenceCollected>)>,
) {
    if batches.iter().all(|(_, records)| records.is_empty()) {
        return;
    }
    let callback = world
        .get_resource::<ScriptDispatcher>()
        .and_then(|dispatcher| dispatcher.on_references_collected)
        .unwrap_or_else(|| {
            panic!("nonzero script reference handles have no managed collection callback")
        });
    let mut first_failure = None;
    for (entity, records) in batches {
        if records.is_empty() {
            continue;
        }
        let count = i32::try_from(records.len())
            .expect("script reference collection batch exceeds the C ABI range");
        let status = unsafe { callback(FfiEntity::from(entity), records.as_ptr(), count) };
        if status != StatusCode::Ok && first_failure.is_none() {
            first_failure = Some(status);
        }
    }
    if let Some(status) = first_failure {
        panic!("managed script reference collection callback failed with {status:?}");
    }
    crate::script_fatal::bail_if_fatal();
}

/// Fire managed teardown for `root` and every descendant, immediately before a
/// recursive despawn of the subtree.
///
/// The full entity set is collected up front so a teardown callback that mutates
/// the hierarchy cannot change which entities are torn down.
pub fn fire_subtree_script_teardown(world: &mut World, root: Entity) {
    let mut entities = vec![root];
    entities.extend(world.collect_descendants(root));
    for entity in entities {
        fire_entity_script_teardown(world, entity);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn teardown_is_noop_without_runtime() {
        // Pure-native world: no ScriptTypeMap, no ScriptDispatcher.
        let mut world = World::new();
        let entity = world.spawn();

        // Must not panic and must not despawn the entity (teardown fires
        // callbacks only; removal is the caller's job).
        fire_entity_script_teardown(&mut world, entity);
        fire_subtree_script_teardown(&mut world, entity);

        assert!(world.is_alive(entity));
    }
}
