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

use crate::managed_dispatch::{
    advance_reference_retirement_epoch, dispatch_controls, dispatch_reference_retirements,
    has_managed_dispatch_callback, DispatchControlBatch,
};
use crate::script_host::CallbackMask;
use crate::script_packet::{DispatchLifecycleEntry, RetirementIdentity, ScriptDispatchControl};
use crate::script_slot::ScriptSlot;
use crate::script_type_map::ScriptTypeMap;
use crate::ScriptReferenceTable;

/// Snapshot of one script slot, taken before any callback fires so the managed
/// callbacks cannot observe a half-torn-down entity.
struct TeardownSlot {
    gc_handle: u64,
    entity_bits: u64,
    script_type_id: u64,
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
    let comp_ids: Vec<(ComponentTypeId, u64)> = match world.get_resource::<ScriptTypeMap>() {
        Some(stm) => stm
            .iter_script_components()
            .map(|(cid, type_id)| (*cid, type_id.0))
            .collect(),
        None => return,
    };
    if comp_ids.is_empty() {
        return;
    }

    // Snapshot every attached script slot before firing any callback, mirroring
    // the per-script read in `acacia_script_detach`.
    let mut pending: Vec<TeardownSlot> = Vec::new();
    for (comp_id, script_type_id) in comp_ids {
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
            script_type_id,
            mask: slot.mask(),
            was_enabled: slot.is_enabled(),
        });
    }
    if pending.is_empty() {
        return;
    }

    let mut controls = Vec::with_capacity(pending.len() * 2);
    for slot in pending {
        let entry = DispatchLifecycleEntry {
            gc_handle: slot.gc_handle,
            entity_bits: slot.entity_bits,
            script_type_id: slot.script_type_id,
        };
        if slot.was_enabled && slot.mask.has(CallbackMask::CB_ON_DISABLE) {
            controls.push(DispatchControlBatch::Lifecycle {
                control: ScriptDispatchControl::Disable,
                entries: vec![entry],
            });
        }
        if slot.mask.has(CallbackMask::CB_DESTROY) {
            controls.push(DispatchControlBatch::Lifecycle {
                control: ScriptDispatchControl::Destroy,
                entries: vec![entry],
            });
        }
    }
    dispatch_controls(world, &controls);
}

pub fn fire_entity_reference_teardown(
    world: &mut World,
    entity: Entity,
) -> Result<(), crate::reference_table::ReferenceTableError> {
    let (owner, required) = {
        let Some(table) = world.get_component::<ScriptReferenceTable>(entity) else {
            return Ok(());
        };
        (table.owner().get(), table.preflight_drain_gc_handles()?)
    };
    require_retirement_dispatcher(world, required);
    if required != 0 {
        advance_reference_retirement_epoch(world)
            .map_err(|_| crate::reference_table::ReferenceTableError::RevisionExhausted)?;
    }
    let records = world
        .get_component_mut::<ScriptReferenceTable>(entity)
        .expect("reference table disappeared after retirement preflight")
        .drain_gc_handles()?
        .into_iter()
        .map(|drained| RetirementIdentity {
            table_owner_id: owner,
            reference_id: drained.id().get(),
            concrete_type_id: drained.concrete_type_id(),
            layout_id: drained.layout_id().get(),
            gc_handle: drained.gc_handle().0,
            reason: 2,
        })
        .collect::<Vec<_>>();
    debug_assert_eq!(records.len(), required);
    if !world.remove_component::<ScriptReferenceTable>(entity) {
        panic!("script reference table disappeared during entity teardown");
    }
    dispatch_reference_batches(world, vec![(entity, records)]);
    Ok(())
}

pub fn drain_all_reference_handles(
    world: &mut World,
) -> Result<usize, crate::reference_table::ReferenceTableError> {
    let mut planned = Vec::new();
    for (entity, pointer) in
        world.iter_component_by_id_mut(ComponentTypeId::of::<ScriptReferenceTable>())
    {
        let table = unsafe { &*(pointer as *const ScriptReferenceTable) };
        let required = table.preflight_drain_gc_handles()?;
        if required != 0 {
            planned.push((entity, required));
        }
    }
    let count = planned.iter().map(|(_, required)| *required).sum();
    require_retirement_dispatcher(world, count);
    if count != 0 {
        advance_reference_retirement_epoch(world)
            .map_err(|_| crate::reference_table::ReferenceTableError::RevisionExhausted)?;
    }

    let mut batches = Vec::with_capacity(planned.len());
    for (entity, required) in planned {
        let table = world
            .get_component_mut::<ScriptReferenceTable>(entity)
            .expect("reference table disappeared after retirement preflight");
        let owner = table.owner().get();
        let records = table
            .drain_gc_handles()?
            .into_iter()
            .map(|drained| RetirementIdentity {
                table_owner_id: owner,
                reference_id: drained.id().get(),
                concrete_type_id: drained.concrete_type_id(),
                layout_id: drained.layout_id().get(),
                gc_handle: drained.gc_handle().0,
                reason: 4,
            })
            .collect::<Vec<_>>();
        debug_assert_eq!(records.len(), required);
        batches.push((entity, records));
    }
    dispatch_reference_batches(world, batches);
    Ok(count)
}

fn dispatch_reference_batches(world: &mut World, batches: Vec<(Entity, Vec<RetirementIdentity>)>) {
    if batches.iter().all(|(_, records)| records.is_empty()) {
        return;
    }
    for (entity, records) in batches {
        if records.is_empty() {
            continue;
        }
        if !dispatch_reference_retirements(world, entity_bits(entity), &records) {
            panic!("script reference retirement dispatch callback disappeared");
        }
    }
}

fn require_retirement_dispatcher(world: &World, count: usize) {
    if count != 0 && !has_managed_dispatch_callback(world) {
        panic!("nonzero script reference handles have no managed dispatch callback");
    }
}

fn entity_bits(entity: Entity) -> u64 {
    ((entity.generation() as u64) << 32) | entity.index() as u64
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
