use acacia_core::engine::EntityBits;
use std::cell::RefCell;

use acacia_core::Entity;
use acacia_ecs::world::World;

use super::*;
use crate::dispatch::ScriptDispatcher;
use crate::managed_dispatch::ManagedDispatchState;
use crate::script_packet::{
    DispatchControlRecord, DispatchLifecycleEntry, Opcode, PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES, PacketHeader,
    PacketStatus, PacketView, RetirementIdentity, ScriptDispatchControl, ScriptStorageEpoch,
};
use crate::{ManagedScriptEntry, ManagedScriptStore, ScriptSlot, ScriptTypeMap};
use {
    crate::script_host::{CallbackMask, ScriptTypeId},
    acacia_script_fields::ScriptReferenceTable,
    acacia_script_fields::field_map::{
        FIELD_TAG_REFERENCE_RID, FieldBlobEntry, FieldEntry, FieldMapMetadata, FieldMapResource, ReferenceBinding,
        ReferenceContract, ReferenceContractId, ReferenceFieldRole, ReferenceImplementer, ReferenceTypeEntry,
        SerializedTypeOwnerKind, reflection::seal_field_map_metadata_layout_fingerprints,
    },
    acacia_script_fields::reference_table::GCHandle,
};

mod detach_hooks;

thread_local! {
    static LIFECYCLE: RefCell<Vec<(ScriptDispatchControl, u64, u64)>> = const {
        RefCell::new(Vec::new())
    };
    static RETIREMENTS: RefCell<Vec<(u64, Vec<RetirementIdentity>)>> = const {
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
            if control.control == ScriptDispatchControl::RetireReferences {
                let entries = view
                    .records::<RetirementIdentity>(
                        control.entries_offset,
                        control.entry_count,
                        "teardown retirement entries",
                    )
                    .expect("teardown retirement entries");
                RETIREMENTS.with(|capture| {
                    capture.borrow_mut().push((control.context_entity_bits, entries));
                });
                continue;
            }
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
    RETIREMENTS.with(|capture| capture.borrow_mut().clear());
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
    let first = ScriptTypeId::from_raw_unchecked(1);
    let second = ScriptTypeId::from_raw_unchecked(2);
    let third = ScriptTypeId::from_raw_unchecked(3);
    let orphan = ScriptTypeId::from_raw_unchecked(99);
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
                (ScriptDispatchControl::Disable, third.value(), 33),
                (ScriptDispatchControl::Disable, second.value(), 22),
                (ScriptDispatchControl::Disable, orphan.value(), 99),
                (ScriptDispatchControl::Disable, first.value(), 11),
                (ScriptDispatchControl::Destroy, third.value(), 33),
                (ScriptDispatchControl::Destroy, second.value(), 22),
                (ScriptDispatchControl::Destroy, orphan.value(), 99),
                (ScriptDispatchControl::Destroy, first.value(), 11),
            ]
        );
    });
}

#[test]
fn teardown_does_not_require_the_current_registered_disable_mask() {
    let mut world = teardown_world();
    let entity = world.spawn();
    let type_id = ScriptTypeId::from_raw_unchecked(7);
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
                (ScriptDispatchControl::Disable, type_id.value(), 77),
                (ScriptDispatchControl::Destroy, type_id.value(), 77),
            ]
        );
    });
}

#[test]
fn callback_free_teardown_dispatches_disable_before_release_destroy() {
    let mut world = teardown_world();
    let entity = world.spawn();
    let type_id = ScriptTypeId::from_raw_unchecked(8);
    register_type(&mut world, type_id, "CallbackFree", CallbackMask::NONE);
    insert_script(&mut world, entity, type_id, 88, CallbackMask::NONE);

    fire_entity_script_teardown(&mut world, entity);

    LIFECYCLE.with(|capture| {
        assert_eq!(
            *capture.borrow(),
            vec![
                (ScriptDispatchControl::Disable, type_id.value(), 88),
                (ScriptDispatchControl::Destroy, type_id.value(), 88),
            ]
        );
    });
}

#[test]
fn single_script_teardown_targets_only_the_requested_type() {
    let mut world = teardown_world();
    let entity = world.spawn();
    let first = ScriptTypeId::from_raw_unchecked(8);
    let second = ScriptTypeId::from_raw_unchecked(9);
    register_type(&mut world, first, "First", CallbackMask::NONE);
    register_type(&mut world, second, "Second", CallbackMask::NONE);
    insert_script(&mut world, entity, first, 88, CallbackMask::NONE);
    insert_script(&mut world, entity, second, 99, CallbackMask::NONE);

    fire_script_teardown(&mut world, entity, first.value());

    LIFECYCLE.with(|capture| {
        assert_eq!(
            *capture.borrow(),
            vec![
                (ScriptDispatchControl::Disable, first.value(), 88),
                (ScriptDispatchControl::Destroy, first.value(), 88),
            ]
        );
    });
}

#[test]
fn teardown_without_type_registry_does_not_require_a_stored_disable_mask() {
    let mut world = teardown_world();
    let entity = world.spawn();
    let type_id = ScriptTypeId::from_raw_unchecked(9);
    world.remove_resource::<ScriptTypeMap>();
    let mask = CallbackMask::NONE;
    insert_script(&mut world, entity, type_id, 99, mask);

    fire_entity_script_teardown(&mut world, entity);

    LIFECYCLE.with(|capture| {
        assert_eq!(
            *capture.borrow(),
            vec![
                (ScriptDispatchControl::Disable, type_id.value(), 99),
                (ScriptDispatchControl::Destroy, type_id.value(), 99),
            ]
        );
    });
}

#[test]
fn teardown_does_not_disable_an_already_inactive_lifecycle() {
    let mut world = teardown_world();
    let entity = world.spawn();
    let type_id = ScriptTypeId::from_raw_unchecked(10);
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
            vec![(ScriptDispatchControl::Destroy, type_id.value(), 100)]
        );
    });
}

#[test]
fn retirement_scopes_clear_after_panics() {
    let mut world = World::new();
    let entity = world.spawn();
    let script_type_id = ScriptTypeId::from_raw_unchecked(11);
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

#[test]
fn drain_all_reference_handles_retires_every_handle_and_counts_drained() {
    let mut world = teardown_world();
    ScriptReferenceTable::register(&mut world);

    assert_eq!(drain_all_reference_handles(&mut world).unwrap(), 0);
    RETIREMENTS.with(|capture| assert!(capture.borrow().is_empty()));

    let ref_name = "Game.TeardownRef";
    let ref_type_id = xxhash_rust::xxh64::xxh64(ref_name.as_bytes(), 0);
    let script_type_id = 0x5151;
    let metadata = seal_field_map_metadata_layout_fingerprints(FieldMapMetadata {
        script_types: vec![FieldBlobEntry {
            network_schema_id: 0,
            type_id: script_type_id,
            layout_fingerprint: 0,
            blob_size: 8,
            blob_alignment: 8,
            fields: vec![FieldEntry {
                former_names: Vec::new(),
                replication: Default::default(),
                type_tag: FIELD_TAG_REFERENCE_RID,
                ecs_offset: 0,
                name: "Root".to_owned(),
            }],
            dynamic_fields: Vec::new(),
            default_blob: vec![0; 8],
            dynamic_defaults: Vec::new(),
        }],
        reference_types: vec![ReferenceTypeEntry {
            full_name: ref_name.to_owned(),
            factory_eligible: true,
            field_blob: FieldBlobEntry {
                network_schema_id: 0,
                type_id: ref_type_id,
                layout_fingerprint: 0,
                blob_size: 0,
                blob_alignment: 1,
                fields: Vec::new(),
                dynamic_fields: Vec::new(),
                default_blob: Vec::new(),
                dynamic_defaults: Vec::new(),
            },
        }],
        reference_contracts: vec![ReferenceContract {
            declared_type: ref_name.to_owned(),
            implementers: vec![ReferenceImplementer {
                full_name: ref_name.to_owned(),
                type_id: ref_type_id,
            }],
        }],
        reference_bindings: vec![ReferenceBinding {
            owner_kind: SerializedTypeOwnerKind::Script,
            owner_type_id: script_type_id,
            field_name: "Root".to_owned(),
            role: ReferenceFieldRole::Fixed,
            contract_id: ReferenceContractId(0),
        }],
    })
    .expect("seal reference schema");
    let schema = FieldMapResource::from_metadata(metadata).reference_schema();
    let layout_id = schema.reference_layout_id(ref_type_id).unwrap().value();

    let first_entity = world.spawn();
    let mut first_table = ScriptReferenceTable::new(schema.clone());
    first_table.bind_entity(first_entity).unwrap();
    let r1 = first_table.create(ref_type_id).unwrap();
    let r2 = first_table.create(ref_type_id).unwrap();
    first_table.try_install_gc_handle(r1, GCHandle(101)).unwrap();
    first_table.try_install_gc_handle(r2, GCHandle(102)).unwrap();
    let first_owner = first_table.owner().value();
    world.add_component(first_entity, first_table);

    let empty_entity = world.spawn();
    let mut empty_table = ScriptReferenceTable::new(schema.clone());
    empty_table.bind_entity(empty_entity).unwrap();
    let _r_unhandled = empty_table.create(ref_type_id).unwrap();
    world.add_component(empty_entity, empty_table);

    let second_entity = world.spawn();
    let mut second_table = ScriptReferenceTable::new(schema);
    second_table.bind_entity(second_entity).unwrap();
    let r3 = second_table.create(ref_type_id).unwrap();
    second_table.try_install_gc_handle(r3, GCHandle(201)).unwrap();
    let second_owner = second_table.owner().value();
    world.add_component(second_entity, second_table);

    assert_eq!(drain_all_reference_handles(&mut world).unwrap(), 3);
    assert_eq!(
        world
            .get_component::<ScriptReferenceTable>(first_entity)
            .unwrap()
            .get(r1)
            .unwrap()
            .gc_handle(),
        GCHandle(0)
    );
    assert_eq!(
        world
            .get_component::<ScriptReferenceTable>(first_entity)
            .unwrap()
            .get(r2)
            .unwrap()
            .gc_handle(),
        GCHandle(0)
    );
    assert_eq!(
        world
            .get_component::<ScriptReferenceTable>(second_entity)
            .unwrap()
            .get(r3)
            .unwrap()
            .gc_handle(),
        GCHandle(0)
    );
    RETIREMENTS.with(|capture| {
        let mut records = capture
            .borrow()
            .iter()
            .flat_map(|(_, entries)| entries.iter().copied())
            .collect::<Vec<_>>();
        records.sort_by_key(|entry| entry.gc_handle);
        assert_eq!(
            records,
            vec![
                RetirementIdentity {
                    table_owner_id: first_owner,
                    reference_id: r1.value(),
                    concrete_type_id: ref_type_id,
                    layout_id,
                    gc_handle: 101,
                    reason: 4,
                },
                RetirementIdentity {
                    table_owner_id: first_owner,
                    reference_id: r2.value(),
                    concrete_type_id: ref_type_id,
                    layout_id,
                    gc_handle: 102,
                    reason: 4,
                },
                RetirementIdentity {
                    table_owner_id: second_owner,
                    reference_id: r3.value(),
                    concrete_type_id: ref_type_id,
                    layout_id,
                    gc_handle: 201,
                    reason: 4,
                },
            ]
        );
    });
    assert_eq!(drain_all_reference_handles(&mut world).unwrap(), 0);
}
