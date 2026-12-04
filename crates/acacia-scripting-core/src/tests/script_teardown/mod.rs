use std::cell::RefCell;

use acacia_core::Entity;
use acacia_ecs::world::World;

use super::*;
use crate::dispatch::ScriptDispatcher;
use crate::managed_dispatch::ManagedDispatchState;
use crate::script_packet::{
    DispatchControlRecord, DispatchLifecycleEntry, Opcode, PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES, PacketHeader,
    PacketStatus, PacketView, ScriptDispatchControl, ScriptStorageEpoch,
};
use crate::{ManagedScriptEntry, ManagedScriptStore, ScriptSlot, ScriptTypeMap};
use {
    crate::script_host::{CallbackMask, ScriptTypeId},
    acacia_script_fields::ScriptReferenceTable,
    acacia_script_fields::field_map::FieldMapResource,
    acacia_script_fields::reference_table::GCHandle,
};

thread_local! {
    static LIFECYCLE: RefCell<Vec<(ScriptDispatchControl, u64, u64)>> = const {
        RefCell::new(Vec::new())
    };
}

unsafe extern "C" fn capture_teardown(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    // SAFETY: `teardown_world` installs `capture_teardown` as the world's `ScriptDispatcher`, and
    // teardown reaches it only through `dispatch_controls`, whose `managed_dispatch::invoke` lends
    // `state.packet` (sized by `ensure_capacity` to at most `MAX_PACKET_BYTES`, control request
    // encoded) with its full length, exclusively for this call.
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let request = {
        let view = PacketView::decode_request(packet).expect("teardown request");
        let request = view.header();
        assert_eq!(request.opcode, Opcode::DispatchControl);
        let controls = view
            .records::<DispatchControlRecord>(request.records_offset, request.record_count, "teardown controls")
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
                    capture
                        .borrow_mut()
                        .push((control.control, entry.script_type_id, entry.gc_handle));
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
    world
        .resource_mut::<ScriptTypeMap>()
        .register(type_id, name.to_owned(), 0x8cf6_3e21_f2a1_4d09, mask);
}

fn insert_script(world: &mut World, entity: Entity, type_id: ScriptTypeId, handle: u64, mask: CallbackMask) {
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
    crate::managed_component::attach(world, entity, type_id, true);
    world
        .resource_mut::<ManagedScriptStore>()
        .set_lifecycle_active(entity, type_id, true)
        .unwrap();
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
fn teardown_uses_execution_order_and_disables_before_destroying() {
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
    world.resource_mut::<ScriptTypeMap>().set_execution_order(first, 100);
    world.resource_mut::<ScriptTypeMap>().set_execution_order(third, -100);

    insert_script(&mut world, entity, third, 33, destroy);
    insert_script(&mut world, entity, orphan, 99, destroy);
    insert_script(&mut world, entity, second, 22, destroy);
    insert_script(&mut world, entity, first, 11, destroy);

    fire_entity_script_teardown(&mut world, entity);

    LIFECYCLE.with(|capture| {
        assert_eq!(
            *capture.borrow(),
            vec![
                (ScriptDispatchControl::Disable, third.0, 33),
                (ScriptDispatchControl::Disable, second.0, 22),
                (ScriptDispatchControl::Disable, orphan.0, 99),
                (ScriptDispatchControl::Disable, first.0, 11),
                (ScriptDispatchControl::Destroy, third.0, 33),
                (ScriptDispatchControl::Destroy, second.0, 22),
                (ScriptDispatchControl::Destroy, orphan.0, 99),
                (ScriptDispatchControl::Destroy, first.0, 11),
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
fn single_script_teardown_targets_only_the_requested_type() {
    let mut world = teardown_world();
    let entity = world.spawn();
    let first = ScriptTypeId(8);
    let second = ScriptTypeId(9);
    register_type(&mut world, first, "First", CallbackMask::NONE);
    register_type(&mut world, second, "Second", CallbackMask::NONE);
    insert_script(&mut world, entity, first, 88, CallbackMask::NONE);
    insert_script(&mut world, entity, second, 99, CallbackMask::NONE);

    fire_script_teardown(&mut world, entity, first.0);

    LIFECYCLE.with(|capture| {
        assert_eq!(
            *capture.borrow(),
            vec![
                (ScriptDispatchControl::Disable, first.0, 88),
                (ScriptDispatchControl::Destroy, first.0, 88),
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
        .set_lifecycle_active(entity, type_id, false)
        .unwrap();

    fire_entity_script_teardown(&mut world, entity);

    LIFECYCLE.with(|capture| {
        assert_eq!(
            *capture.borrow(),
            vec![(ScriptDispatchControl::Destroy, type_id.0, 100)]
        );
    });
}

#[test]
fn retirement_scopes_clear_after_panics() {
    let mut world = World::new();
    let entity = world.spawn();
    let script_type_id = ScriptTypeId(11);
    let attachment_identity = 41;

    let attachment_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        with_script_attachment_retiring(&mut world, entity, script_type_id, attachment_identity, |world| {
            assert!(is_script_attachment_retiring(
                world,
                entity,
                script_type_id,
                attachment_identity
            ));
            assert!(!is_script_entity_retiring(world, entity));
            panic!("attachment retirement panic");
        });
    }));
    assert!(attachment_result.is_err());
    assert!(!is_script_attachment_retiring(
        &world,
        entity,
        script_type_id,
        attachment_identity
    ));

    let entity_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        with_script_entity_retiring(&mut world, entity, |world| {
            assert!(is_script_entity_retiring(world, entity));
            assert!(is_script_attachment_retiring(
                world,
                entity,
                script_type_id,
                attachment_identity
            ));
            panic!("entity retirement panic");
        });
    }));
    assert!(entity_result.is_err());
    assert!(!is_script_entity_retiring(&world, entity));
    assert!(!is_script_attachment_retiring(
        &world,
        entity,
        script_type_id,
        attachment_identity
    ));
}

#[test]
fn reference_teardown_removes_a_table_that_holds_no_managed_handles() {
    let mut world = World::new();
    ScriptReferenceTable::register(&mut world);
    let entity = world.spawn();
    let mut table = ScriptReferenceTable::new(FieldMapResource::new().reference_schema());
    table.bind_entity(entity).unwrap();
    world.add_component(entity, table);

    fire_entity_reference_teardown(&mut world, entity).unwrap();

    assert!(world.get_component::<ScriptReferenceTable>(entity).is_none());
    assert!(world.is_alive(entity));
    fire_entity_reference_teardown(&mut world, entity).unwrap();
}
