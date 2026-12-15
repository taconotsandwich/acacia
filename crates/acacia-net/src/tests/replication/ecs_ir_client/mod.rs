use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use acacia_ecs::world::ComponentHook;
use acacia_script_fields::field_map::{
    DYNAMIC_TAG_I32, DYNAMIC_TAG_STRING, DynamicFieldEntry, DynamicFieldKind, FIELD_TAG_REFERENCE_RID, FieldEntry,
    FieldMapMetadata, ReferenceBinding, ReferenceContract, ReferenceContractId, ReferenceFieldRole,
    ReferenceImplementer, ReferenceTypeEntry, ReplicationPolicy, SerializedTypeOwnerKind,
    reflection::canonical_network_schema_id, reflection::canonical_script_layout_fingerprint,
    reflection::seal_field_map_metadata_layout_fingerprints,
};
use acacia_scripting_core::dispatch::ManagedScriptDispatchPacketFn;
use acacia_scripting_core::script_packet::{
    DispatchControlRecord, PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES, PacketHeader, PacketStatus, PacketView,
    ScriptDispatchControl, ScriptStorageEpoch,
};
use acacia_scripting_core::script_teardown::ScriptTeardownObserverInstalled;
use {
    acacia_script_fields::{GCHandle, ReferenceId, ReferenceSchema},
    acacia_scripting_core::{CallbackMask, FfiEntity, ScriptDispatcher, ScriptMutationJournal, ScriptSlot},
};

use super::*;
use crate::replication::script::{
    ScriptFieldRecord, ScriptFieldStorage, ScriptSnapshot, discover_script_replication_catalog, encode_script_snapshot,
    extract_script_snapshot,
};
use crate::replication::script_reference::{NetworkReferenceId, detach_script_reference_fields};

mod assets;
mod cleanup;
mod dispatch;
mod fixtures;
mod input;
mod reference_fixture;
mod references;
mod requirements;
mod storage;
mod validation;

use fixtures::{Fixture, RequiredFixture};
use reference_fixture::ReferenceFixture;

const SCRIPT_TYPE_ID: u64 = 0x1020_3040_5060_7080;
const REQUIRED_SCRIPT_TYPE_ID: u64 = 0x2020_3040_5060_7080;
const DEPENDENT_SCRIPT_TYPE_ID: u64 = 0x3020_3040_5060_7080;
const LOCAL_ROOT_SCRIPT_TYPE_ID: u64 = 0x3120_3040_5060_7080;
const REFERENCE_SCRIPT_A: u64 = 0x4020_3040_5060_7080;
const REFERENCE_SCRIPT_B: u64 = 0x5020_3040_5060_7080;
const REFERENCE_TYPE_ID: u64 = 0x60a1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ComponentDomainMarker(u32);

acacia_ecs::impl_component!(ComponentDomainMarker);

thread_local! {
    static TEARDOWN_DISPATCHES: Cell<usize> = const { Cell::new(0) };
    static ENTITY_DESTROYED_DISPATCHES: Cell<usize> = const { Cell::new(0) };
    static TEARDOWN_STORAGE: RefCell<Vec<(u64, Vec<u64>)>> = const { RefCell::new(Vec::new()) };
    static TEARDOWN_FIRST_STORAGE_EPOCH: Cell<Option<u64>> = const { Cell::new(None) };
    static TEARDOWN_LAST_STORAGE_EPOCH: Cell<Option<u64>> = const { Cell::new(None) };
    static PREFLIGHT_REFERENCE_ENTITY: Cell<Option<Entity>> = const { Cell::new(None) };
    static PREFLIGHT_REFERENCE_ID: Cell<Option<ReferenceId>> = const { Cell::new(None) };
}

fn teardown_dispatch() -> ManagedScriptDispatchPacketFn {
    crate::test_dispatch::install(handle_teardown_dispatch);
    crate::test_dispatch::dispatch_packet_adapter
}

fn handle_teardown_dispatch(packet: &mut [u8]) -> u32 {
    let request = {
        let view = PacketView::decode_request(packet).expect("valid teardown request");
        let request = view.header();
        let controls = view
            .records::<DispatchControlRecord>(request.records_offset, request.record_count, "test dispatch controls")
            .expect("valid dispatch control records");
        for control in controls
            .iter()
            .filter(|control| control.control == ScriptDispatchControl::Destroy)
        {
            let entries = view
                .records::<acacia_scripting_core::script_packet::DispatchLifecycleEntry>(
                    control.entries_offset,
                    control.entry_count,
                    "test teardown entries",
                )
                .expect("valid teardown entries");
            for entry in entries {
                if let Some(mut present) = acacia_scripting_core::ffi::access::read_world(|world| {
                    let entity = Entity::from(FfiEntity(entry.entity_bits));
                    world
                        .get_resource::<ManagedScriptStore>()
                        .map(|store| {
                            store
                                .scripts_for_entity(entity)
                                .map(|(script_type_id, _)| script_type_id.value())
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default()
                }) {
                    present.sort_unstable();
                    TEARDOWN_STORAGE.with(|observed| {
                        observed.borrow_mut().push((entry.script_type_id, present));
                    });
                }
            }
        }
        let destroyed = controls
            .iter()
            .filter(|control| control.control == ScriptDispatchControl::EntityDestroyed)
            .count();
        ENTITY_DESTROYED_DISPATCHES.with(|count| count.set(count.get() + destroyed));
        request
    };
    TEARDOWN_DISPATCHES.with(|count| count.set(count.get() + 1));
    TEARDOWN_FIRST_STORAGE_EPOCH.with(|first| {
        if first.get().is_none() {
            first.set(Some(request.storage_epoch));
        }
    });
    TEARDOWN_LAST_STORAGE_EPOCH.with(|last| last.set(Some(request.storage_epoch)));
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
    .unwrap();
    u32::from(PacketStatus::Ok)
}

fn exact_once_dispatch_scope(world: &mut World, callback: &mut dyn FnMut(&mut World)) -> bool {
    callback(world);
    true
}

fn string_payload(value: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(4 + value.len());
    bytes.extend_from_slice(&(value.len() as i32).to_le_bytes());
    bytes.extend_from_slice(value.as_bytes());
    bytes
}

fn insert_managed_script(
    world: &mut World,
    entity: Entity,
    script_type_id: u64,
    fixed_fields: Vec<u8>,
    gc_handle: GCHandle,
) {
    let callback_mask = world
        .resource::<ScriptTypeMap>()
        .callback_mask(ScriptTypeId::from_raw_unchecked(script_type_id))
        .unwrap();
    let fixed_size = fixed_fields.len();
    let slot = ScriptSlot::new(gc_handle, super::entity_bits(entity), callback_mask);
    world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            entity,
            ScriptTypeId::from_raw_unchecked(script_type_id),
            ManagedScriptEntry::new(slot, fixed_fields),
            fixed_size,
        )
        .unwrap();
    acacia_scripting_core::managed_component::attach(
        world,
        entity,
        ScriptTypeId::from_raw_unchecked(script_type_id),
        true,
    );
}

fn managed_fixed_fields(world: &World, entity: Entity, script_type_id: u64) -> Vec<u8> {
    world
        .resource::<ManagedScriptStore>()
        .get(entity, ScriptTypeId::from_raw_unchecked(script_type_id))
        .unwrap()
        .fixed_fields()
        .to_vec()
}

fn has_managed_script(world: &World, entity: Entity, script_type_id: u64) -> bool {
    world
        .resource::<ManagedScriptStore>()
        .contains(entity, ScriptTypeId::from_raw_unchecked(script_type_id))
}
