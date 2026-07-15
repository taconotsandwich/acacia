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
//! it sends `Disable` for an active lifecycle, then a destroy/release control
//! for every attached script. Managed dispatch invokes user callbacks only when
//! implemented, but always updates lifecycle state, cancels the instance,
//! unbinds it, and frees its `GCHandle`.
//!
//! A parallel UI-framework effort will emit its `Unmounted` event from an
//! analogous despawn observer — this is the managed-script instance of that
//! shared ECS mechanism.
//!
//! Teardown fires only the managed callbacks; the observer removes the entity's
//! entries from `ManagedScriptStore` afterward. It is a safe no-op in
//! pure-native worlds and when the entity has no managed script entries. A
//! detached script leaves no live entry to find, so detach followed by despawn
//! cannot dispatch teardown twice.

use std::collections::HashSet;

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::world::World;

use crate::managed_dispatch::{
    advance_reference_retirement_epoch, dispatch_controls, dispatch_reference_retirements,
    has_managed_dispatch_callback, DispatchControlBatch,
};
use crate::script_packet::{DispatchLifecycleEntry, RetirementIdentity, ScriptDispatchControl};
use crate::script_type_map::ScriptTypeMap;
use crate::{ManagedScriptStore, ScriptReferenceTable};

/// Snapshot of one script slot, taken before any callback fires so the managed
/// callbacks cannot observe a half-torn-down entity.
struct TeardownSlot {
    gc_handle: u64,
    entity_bits: u64,
    script_type_id: u64,
    was_lifecycle_active: bool,
}

/// Fire managed teardown (`OnDisable` then destroy/release) for every script
/// attached to `entity`, immediately before the entity is despawned.
///
/// Call this while holding `&mut World` at the despawn site, *before* the
/// entity's storage is removed. Safe no-op when the managed runtime is absent or
/// the entity has no scripts.
pub fn fire_entity_script_teardown(world: &mut World, entity: Entity) {
    let Some(store) = world.get_resource::<ManagedScriptStore>() else {
        return;
    };
    let mut pending: Vec<TeardownSlot> = Vec::new();
    let mut registered = HashSet::new();
    if let Some(type_map) = world.get_resource::<ScriptTypeMap>() {
        for script_type_id in type_map.iter_script_types() {
            let Some(entry) = store.get(entity, *script_type_id) else {
                continue;
            };
            registered.insert(*script_type_id);
            let slot = *entry.slot();
            if slot.gc_handle == 0 {
                continue;
            }
            pending.push(TeardownSlot {
                gc_handle: slot.gc_handle,
                entity_bits: slot.entity_bits,
                script_type_id: script_type_id.0,
                was_lifecycle_active: entry.is_lifecycle_active(),
            });
        }
    }
    for (script_type_id, entry) in store.scripts_for_entity(entity) {
        if registered.contains(&script_type_id) {
            continue;
        }
        let slot = *entry.slot();
        if slot.gc_handle == 0 {
            continue;
        }
        pending.push(TeardownSlot {
            gc_handle: slot.gc_handle,
            entity_bits: slot.entity_bits,
            script_type_id: script_type_id.0,
            was_lifecycle_active: entry.is_lifecycle_active(),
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
        if slot.was_lifecycle_active {
            controls.push(DispatchControlBatch::Lifecycle {
                control: ScriptDispatchControl::Disable,
                entries: vec![entry],
            });
        }
        controls.push(DispatchControlBatch::Lifecycle {
            control: ScriptDispatchControl::Destroy,
            entries: vec![entry],
        });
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
    use std::cell::RefCell;

    use super::*;
    use crate::dispatch::ScriptDispatcher;
    use crate::managed_dispatch::ManagedDispatchState;
    use crate::script_host::{CallbackMask, GCHandle, ScriptTypeId};
    use crate::script_packet::{
        DispatchControlRecord, Opcode, PacketHeader, PacketStatus, PacketView, ScriptStorageEpoch,
        PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES,
    };
    use crate::{ManagedScriptEntry, ScriptSlot};

    thread_local! {
        static LIFECYCLE: RefCell<Vec<(ScriptDispatchControl, u64, u64)>> = const {
            RefCell::new(Vec::new())
        };
    }

    unsafe extern "C" fn capture_teardown(packet_ptr: *mut u8, packet_len: u32) -> u32 {
        let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
        let request = {
            let view = PacketView::decode_request(packet).expect("teardown request");
            let request = view.header();
            assert_eq!(request.opcode, Opcode::DispatchControl);
            let controls = view
                .records::<DispatchControlRecord>(
                    request.records_offset,
                    request.record_count,
                    "teardown controls",
                )
                .expect("teardown control records");
            for control in controls {
                let entries = view
                    .records::<DispatchLifecycleEntry>(
                        control.entries_offset,
                        control.entry_count,
                        "teardown lifecycle entries",
                    )
                    .expect("teardown lifecycle entries");
                for entry in entries {
                    LIFECYCLE.with(|capture| {
                        capture.borrow_mut().push((
                            control.control,
                            entry.script_type_id,
                            entry.gc_handle,
                        ));
                    });
                }
            }
            request
        };

        packet.fill(0);
        PacketHeader {
            opcode: request.opcode,
            flags: PACKET_FLAG_RESPONSE,
            status: PacketStatus::Ok,
            used_bytes: PACKET_HEADER_BYTES as u32,
            required_bytes: PACKET_HEADER_BYTES as u32,
            record_count: 0,
            records_offset: 0,
            payload_offset: 0,
            payload_length: 0,
            request_id: request.request_id,
            transaction_id: 0,
            storage_epoch: request.storage_epoch,
        }
        .encode(packet)
        .expect("teardown response");
        u32::from(PacketStatus::Ok)
    }

    fn teardown_world() -> World {
        LIFECYCLE.with(|capture| capture.borrow_mut().clear());
        let mut world = World::new();
        world.insert_resource(ScriptDispatcher {
            dispatch_packet: Some(capture_teardown),
        });
        world.insert_resource(ScriptStorageEpoch::default());
        world.insert_resource(ManagedDispatchState::default());
        world.insert_resource(ScriptTypeMap::new());
        world.insert_resource(ManagedScriptStore::new());
        world
    }

    fn register_type(world: &mut World, type_id: ScriptTypeId, name: &str, mask: CallbackMask) {
        world.resource_mut::<ScriptTypeMap>().register(
            type_id,
            name.to_owned(),
            0x8cf6_3e21_f2a1_4d09,
            mask,
        );
    }

    fn insert_script(
        world: &mut World,
        entity: Entity,
        type_id: ScriptTypeId,
        handle: u64,
        mask: CallbackMask,
    ) {
        let bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
        world
            .resource_mut::<ManagedScriptStore>()
            .insert(
                entity,
                type_id,
                ManagedScriptEntry::new(ScriptSlot::new(GCHandle(handle), bits, mask), Vec::new()),
                0,
            )
            .expect("teardown test script insertion");
    }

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

    #[test]
    fn teardown_uses_registered_order_then_releases_unregistered_scripts() {
        let mut world = teardown_world();
        let entity = world.spawn();
        let first = ScriptTypeId(1);
        let second = ScriptTypeId(2);
        let third = ScriptTypeId(3);
        let orphan = ScriptTypeId(99);
        let destroy = CallbackMask(CallbackMask::CB_DESTROY);
        register_type(&mut world, first, "First", destroy);
        register_type(&mut world, second, "Second", destroy);
        register_type(&mut world, third, "Third", destroy);
        world
            .resource_mut::<ScriptTypeMap>()
            .set_execution_order(first, 100);
        world
            .resource_mut::<ScriptTypeMap>()
            .set_execution_order(third, -100);

        insert_script(&mut world, entity, third, 33, destroy);
        insert_script(&mut world, entity, orphan, 99, destroy);
        insert_script(&mut world, entity, second, 22, destroy);
        insert_script(&mut world, entity, first, 11, destroy);

        fire_entity_script_teardown(&mut world, entity);

        LIFECYCLE.with(|capture| {
            assert_eq!(
                *capture.borrow(),
                vec![
                    (ScriptDispatchControl::Disable, first.0, 11),
                    (ScriptDispatchControl::Destroy, first.0, 11),
                    (ScriptDispatchControl::Disable, second.0, 22),
                    (ScriptDispatchControl::Destroy, second.0, 22),
                    (ScriptDispatchControl::Disable, third.0, 33),
                    (ScriptDispatchControl::Destroy, third.0, 33),
                    (ScriptDispatchControl::Disable, orphan.0, 99),
                    (ScriptDispatchControl::Destroy, orphan.0, 99),
                ]
            );
        });
    }

    #[test]
    fn teardown_does_not_require_the_current_registered_disable_mask() {
        let mut world = teardown_world();
        let entity = world.spawn();
        let type_id = ScriptTypeId(7);
        let stale = CallbackMask(CallbackMask::CB_DESTROY);
        let current = CallbackMask::NONE;
        register_type(&mut world, type_id, "Reloaded", stale);
        insert_script(&mut world, entity, type_id, 77, stale);
        register_type(&mut world, type_id, "Reloaded", current);

        fire_entity_script_teardown(&mut world, entity);

        LIFECYCLE.with(|capture| {
            assert_eq!(
                *capture.borrow(),
                vec![
                    (ScriptDispatchControl::Disable, type_id.0, 77),
                    (ScriptDispatchControl::Destroy, type_id.0, 77),
                ]
            );
        });
    }

    #[test]
    fn callback_free_teardown_dispatches_disable_before_release_destroy() {
        let mut world = teardown_world();
        let entity = world.spawn();
        let type_id = ScriptTypeId(8);
        register_type(&mut world, type_id, "CallbackFree", CallbackMask::NONE);
        insert_script(&mut world, entity, type_id, 88, CallbackMask::NONE);

        fire_entity_script_teardown(&mut world, entity);

        LIFECYCLE.with(|capture| {
            assert_eq!(
                *capture.borrow(),
                vec![
                    (ScriptDispatchControl::Disable, type_id.0, 88),
                    (ScriptDispatchControl::Destroy, type_id.0, 88),
                ]
            );
        });
    }

    #[test]
    fn teardown_without_type_registry_does_not_require_a_stored_disable_mask() {
        let mut world = teardown_world();
        let entity = world.spawn();
        let type_id = ScriptTypeId(9);
        world.remove_resource::<ScriptTypeMap>();
        let mask = CallbackMask::NONE;
        insert_script(&mut world, entity, type_id, 99, mask);

        fire_entity_script_teardown(&mut world, entity);

        LIFECYCLE.with(|capture| {
            assert_eq!(
                *capture.borrow(),
                vec![
                    (ScriptDispatchControl::Disable, type_id.0, 99),
                    (ScriptDispatchControl::Destroy, type_id.0, 99),
                ]
            );
        });
    }

    #[test]
    fn teardown_does_not_disable_an_already_inactive_lifecycle() {
        let mut world = teardown_world();
        let entity = world.spawn();
        let type_id = ScriptTypeId(10);
        let mask = CallbackMask(CallbackMask::CB_ON_DISABLE);
        register_type(&mut world, type_id, "Inactive", mask);
        insert_script(&mut world, entity, type_id, 100, mask);
        world
            .resource_mut::<ManagedScriptStore>()
            .get_mut(entity, type_id)
            .unwrap()
            .set_lifecycle_active(false);

        fire_entity_script_teardown(&mut world, entity);

        LIFECYCLE.with(|capture| {
            assert_eq!(
                *capture.borrow(),
                vec![(ScriptDispatchControl::Destroy, type_id.0, 100)]
            );
        });
    }
}
