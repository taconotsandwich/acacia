pub(crate) use acacia_ecs::world::World;
pub(crate) use acacia_scripting_core::script_slot::ScriptSlot;
pub(crate) use acacia_scripting_core::script_type_map::ScriptTypeMap;
pub(crate) use {
    acacia_script_fields::reference_table::GCHandle,
    acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId},
};
pub(crate) use {
    acacia_script_fields::{DynamicFieldEncoding, PendingScriptFields, ScriptReferenceTable},
    acacia_scripting_core::{
        ManagedScriptEntry, ManagedScriptStore, NativeScriptClaims, ScriptQuarantine,
    },
};

pub(crate) use crate::ffi::entity_ext::acacia_entity_destroy_deferred;
pub(crate) use crate::ffi::node::{acacia_node_destroy, acacia_node_destroy_deferred};
pub(crate) use crate::ffi::script::*;
pub(crate) use acacia_script_fields::field_map::{
    AggregateLeaf, DYNAMIC_TAG_CHAR, DYNAMIC_TAG_I32, DYNAMIC_TAG_STRING, DynamicFieldDefault,
    DynamicFieldEntry, DynamicFieldKind, FIELD_MAP_V1, FieldBlobEntry, FieldEntry,
    FieldMapResource, dynamic_binary_to_value,
};
pub(crate) use acacia_scripting_core::dispatch::ScriptDispatcher;
pub(crate) use acacia_scripting_core::ffi::entity::{acacia_entity_create, acacia_entity_destroy};
pub(crate) use acacia_scripting_core::ffi::world_ptr::{WorldScope, cross_world, enter_world};
pub(crate) use acacia_scripting_core::script_commands;
pub(crate) use acacia_scripting_core::script_packet::{
    DispatchAttachmentEntry, DispatchControlRecord, DispatchLifecycleEntry, DispatchPhaseEntry,
    DispatchPhaseRecord, Opcode, PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES,
    PHASE_ENTRY_FLAG_INVOKE, PacketHeader, PacketStatus, PacketView, ScriptDispatchControl,
    ScriptDispatchPhase, ScriptStorageEpoch, WireResult,
};
pub(crate) use acacia_scripting_core::{
    FfiBool, FfiEntity, FfiGCHandle, FfiScriptTypeId, StatusCode,
};
pub(crate) use std::fs::File;
pub(crate) use std::io::Write;
pub(crate) use std::path::PathBuf;

pub(crate) const TYPE_ID: FfiScriptTypeId = FfiScriptTypeId(42);
pub(crate) const GC_HANDLE: FfiGCHandle = FfiGCHandle(0xDEAD);
pub(crate) const FIELD_MAP_SCRIPT_NAME: &str = "TestScript";
pub(crate) const TEST_LAYOUT_FINGERPRINT: u64 = 0x9a6d_4467_667b_832d;

pub(crate) fn authored_fields(source: &str) -> Vec<u8> {
    let table = toml::from_str::<acacia_binary::Table>(source).expect("parse authored test fields");
    acacia_binary::binary_value::encode_table(&table).unwrap()
}

pub(crate) fn empty_authored_fields() -> Vec<u8> {
    acacia_binary::binary_value::encode_table(&acacia_binary::Table::new()).unwrap()
}

pub(crate) fn field_map_script_type_id() -> FfiScriptTypeId {
    FfiScriptTypeId(xxhash_rust::xxh64::xxh64(
        FIELD_MAP_SCRIPT_NAME.as_bytes(),
        0,
    ))
}

pub(crate) fn setup_world() -> World {
    let mut world = World::new();
    let mut dispatcher = ScriptDispatcher::new();
    dispatcher.dispatch_packet = Some(super::lifecycle::mock_lifecycle_dispatch_packet);
    world.insert_resource(dispatcher);
    world.insert_resource(ManagedScriptStore::new());
    world.insert_resource(ScriptStorageEpoch::default());
    world.insert_resource(acacia_scripting_core::managed_dispatch::ManagedDispatchState::default());
    super::lifecycle::AWAKE_HOOK.with(|hook| hook.set(None));
    super::lifecycle::ENABLE_HOOK.with(|hook| hook.set(None));
    super::lifecycle::DISABLE_HOOK.with(|hook| hook.set(None));
    super::lifecycle::DESTROY_HOOK.with(|hook| hook.set(None));
    world
}

pub(crate) fn script_entry(
    world: &World,
    entity: acacia_core::Entity,
    type_id: FfiScriptTypeId,
) -> acacia_ecs::Borrow<'_, acacia_scripting_core::ManagedScriptEntry> {
    acacia_ecs::Borrow::map(world.resource::<ManagedScriptStore>(), |store| {
        store
            .get(entity, ScriptTypeId::from(type_id))
            .expect("managed script entry")
    })
}

pub(crate) fn script_fixed_fields(
    world: &World,
    entity: acacia_core::Entity,
    type_id: FfiScriptTypeId,
) -> Vec<u8> {
    script_entry(world, entity, type_id).fixed_fields().to_vec()
}

pub(crate) fn script_attachment_identity(
    world: &World,
    entity: FfiEntity,
    type_id: FfiScriptTypeId,
) -> u64 {
    script_entry(world, acacia_core::Entity::from(entity), type_id).attachment_identity()
}

pub(crate) fn script_dynamic_fields(
    world: &World,
    entity: acacia_core::Entity,
) -> acacia_ecs::Borrow<'_, acacia_script_fields::DynamicScriptFields> {
    acacia_ecs::Borrow::map(world.resource::<ManagedScriptStore>(), |store| {
        store
            .dynamic_fields(entity)
            .expect("managed dynamic script fields")
    })
}

pub(crate) fn register_type(type_id: FfiScriptTypeId) -> StatusCode {
    register_type_with_metadata(type_id, FIELD_MAP_SCRIPT_NAME, TEST_LAYOUT_FINGERPRINT)
}

pub(crate) fn register_type_with_metadata(
    type_id: FfiScriptTypeId,
    name: &str,
    layout_fingerprint: u64,
) -> StatusCode {
    // SAFETY: `name` is a borrowed `&str` that outlives the call, so `name_ptr` points to
    // `name_len` valid UTF-8 bytes as `acacia_script_register_type` requires; callers pass short
    // script type names whose length fits in i32.
    unsafe {
        acacia_script_register_type(
            type_id,
            layout_fingerprint,
            name.as_ptr(),
            name.len() as i32,
            0xFF,
        )
    }
}

pub(crate) fn register_default_type_with_callback_mask(
    type_id: FfiScriptTypeId,
    callback_mask: u16,
) -> StatusCode {
    // SAFETY: `FIELD_MAP_SCRIPT_NAME` is a static `&str`, so its pointer addresses `len()` valid
    // UTF-8 bytes for the whole call as `acacia_script_register_type` requires, and that short
    // length fits in i32.
    unsafe {
        acacia_script_register_type(
            type_id,
            TEST_LAYOUT_FINGERPRINT,
            FIELD_MAP_SCRIPT_NAME.as_ptr(),
            FIELD_MAP_SCRIPT_NAME.len() as i32,
            callback_mask,
        )
    }
}
