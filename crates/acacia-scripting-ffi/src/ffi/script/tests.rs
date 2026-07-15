use acacia_ecs::world::World;
use acacia_scripting_core::script_host::{CallbackMask, GCHandle, ScriptTypeId};
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{
    DynamicFieldEncoding, ManagedScriptEntry, ManagedScriptStore, PendingScriptFields,
    ScriptReferenceTable,
};

use super::*;
use crate::ffi::entity_ext::acacia_entity_destroy_deferred;
use crate::ffi::node::{acacia_node_destroy, acacia_node_destroy_deferred};
use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::ffi::entity::{acacia_entity_create, acacia_entity_destroy};
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
use acacia_scripting_core::field_map::{
    dynamic_binary_to_toml, AggregateLeaf, DynamicFieldDefault, DynamicFieldEntry,
    DynamicFieldKind, FieldBlobEntry, FieldEntry, FieldMapResource, DYNAMIC_TAG_CHAR,
    DYNAMIC_TAG_I32, DYNAMIC_TAG_STRING, VERSION,
};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::script_packet::{
    DispatchAttachmentEntry, DispatchControlRecord, DispatchLifecycleEntry, DispatchPhaseEntry,
    DispatchPhaseRecord, Opcode, PacketHeader, PacketStatus, PacketView, ScriptDispatchControl,
    ScriptDispatchPhase, ScriptStorageEpoch, WireResult, PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES,
    PHASE_ENTRY_FLAG_INVOKE,
};
use acacia_scripting_core::{FfiBool, FfiEntity, FfiGCHandle, FfiScriptTypeId, StatusCode};
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;

const TYPE_ID: FfiScriptTypeId = FfiScriptTypeId(42);
const GC_HANDLE: FfiGCHandle = FfiGCHandle(0xDEAD);
const FIELD_MAP_SCRIPT_NAME: &str = "TestScript";
const TEST_LAYOUT_FINGERPRINT: u64 = 0x9a6d_4467_667b_832d;

fn field_map_script_type_id() -> FfiScriptTypeId {
    FfiScriptTypeId(xxhash_rust::xxh64::xxh64(
        FIELD_MAP_SCRIPT_NAME.as_bytes(),
        0,
    ))
}

fn setup_world() -> World {
    let mut world = World::new();
    world.insert_resource(ScriptDispatcher::new());
    world.insert_resource(ManagedScriptStore::new());
    world
}

fn script_entry(
    world: &World,
    entity: acacia_core::Entity,
    type_id: FfiScriptTypeId,
) -> &acacia_scripting_core::ManagedScriptEntry {
    world
        .resource::<ManagedScriptStore>()
        .get(entity, ScriptTypeId::from(type_id))
        .expect("managed script entry")
}

fn script_fixed_fields(
    world: &World,
    entity: acacia_core::Entity,
    type_id: FfiScriptTypeId,
) -> &[u8] {
    script_entry(world, entity, type_id).fixed_fields()
}

fn script_attachment_identity(world: &World, entity: FfiEntity, type_id: FfiScriptTypeId) -> u64 {
    script_entry(world, acacia_core::Entity::from(entity), type_id).attachment_identity()
}

fn script_dynamic_fields(
    world: &World,
    entity: acacia_core::Entity,
) -> &acacia_scripting_core::DynamicScriptFields {
    world
        .resource::<ManagedScriptStore>()
        .dynamic_fields(entity)
        .expect("managed dynamic script fields")
}

fn register_type(type_id: FfiScriptTypeId) -> StatusCode {
    register_type_with_metadata(type_id, FIELD_MAP_SCRIPT_NAME, TEST_LAYOUT_FINGERPRINT)
}

fn register_type_with_metadata(
    type_id: FfiScriptTypeId,
    name: &str,
    layout_fingerprint: u64,
) -> StatusCode {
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

fn register_type_with_callback_mask(type_id: FfiScriptTypeId, callback_mask: u8) -> StatusCode {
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

#[test]
fn pending_script_blob_matches_full_or_simple_type_name() {
    let mut world = setup_world();
    let entity = world.spawn();
    let mut pending = PendingScriptFields::default();
    pending
        .scripts
        .insert("TestScript".to_string(), b"speed = 3.5\n".to_vec());
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    world.add_component(entity, pending);

    assert_eq!(
        pending_script_blob(&world, entity, "Game.Scripts.TestScript"),
        Some(b"speed = 3.5\n".to_vec())
    );
    assert_eq!(
        pending_script_blob(&world, entity, "TestScript"),
        Some(b"speed = 3.5\n".to_vec())
    );
}

#[test]
fn existing_native_intent_accepts_absent_nullable_dynamic_storage() {
    let mut world = setup_world();
    world.insert_resource(FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: TYPE_ID.0,
            layout_fingerprint: 0,
            type_aliases: Vec::new(),
            blob_size: 0,
            blob_alignment: 1,
            fields: Vec::new(),
            dynamic_fields: vec![DynamicFieldEntry {
                kind: DynamicFieldKind::Scalar,
                element_tag: 0,
                key_tag: 0,
                value_tag: DYNAMIC_TAG_STRING,
                name: "optional".to_string(),
                aliases: Vec::new(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            }],
            default_blob: Vec::new(),
            dynamic_defaults: Vec::new(),
        })
        .expect("seal canonical v7 field-map fixture"),
    ]));
    set_world_ptr(&mut world as *mut World);
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let entity = world.spawn();
    let mut pending = PendingScriptFields::default();
    pending.insert_existing_native(FIELD_MAP_SCRIPT_NAME.to_string());
    PendingScriptFields::register(&mut world);
    world.add_component(entity, pending);

    assert_eq!(
        acacia_script_attach(FfiEntity::from(entity), TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    assert!(script_dynamic_fields(&world, entity).is_empty());
    assert_eq!(
        world
            .get_component::<PendingScriptFields>(entity)
            .and_then(|pending| pending.origin(FIELD_MAP_SCRIPT_NAME)),
        Some(acacia_scripting_core::PendingScriptFieldOrigin::ExistingNativeStorage)
    );

    clear_world_ptr();
}

fn build_field_map_bin(entries: &[FieldBlobEntry]) -> Vec<u8> {
    let mut data = Vec::new();
    data.extend_from_slice(b"ACSF");
    data.extend_from_slice(&VERSION.to_le_bytes());
    data.extend_from_slice(&0u16.to_le_bytes());
    data.extend_from_slice(&(entries.len() as u16).to_le_bytes());

    for entry in entries {
        data.extend_from_slice(&entry.type_id.to_le_bytes());
        assert_ne!(entry.layout_fingerprint, 0);
        data.extend_from_slice(&entry.layout_fingerprint.to_le_bytes());
        data.extend_from_slice(&(entry.type_aliases.len() as u16).to_le_bytes());
        for alias in &entry.type_aliases {
            data.extend_from_slice(&alias.to_le_bytes());
        }
        data.extend_from_slice(&entry.blob_size.to_le_bytes());
        data.extend_from_slice(&entry.blob_alignment.to_le_bytes());
        data.extend_from_slice(&(entry.fields.len() as u16).to_le_bytes());

        for field in &entry.fields {
            data.push(field.type_tag);
            data.extend_from_slice(&u16::MAX.to_le_bytes());
            data.extend_from_slice(&field.ecs_offset.to_le_bytes());
            let name_bytes = field.name.as_bytes();
            data.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            data.extend_from_slice(name_bytes);
            write_alias_vector(&mut data, &field.aliases);
        }

        data.extend_from_slice(&(entry.dynamic_fields.len() as u16).to_le_bytes());
        for field in &entry.dynamic_fields {
            data.push(field.kind as u8);
            data.push(field.element_tag);
            data.push(field.key_tag);
            data.push(field.value_tag);
            data.extend_from_slice(&u16::MAX.to_le_bytes());
            let name_bytes = field.name.as_bytes();
            data.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            data.extend_from_slice(name_bytes);
            write_alias_vector(&mut data, &field.aliases);
            write_aggregate_layout(&mut data, &field.element_layout);
            write_aggregate_layout(&mut data, &field.key_layout);
            write_aggregate_layout(&mut data, &field.value_layout);
        }

        let mut defaults = serde_json::Map::new();
        for field in &entry.fields {
            assert_eq!(field.type_tag, DYNAMIC_TAG_I32);
            let offset = field.ecs_offset as usize;
            let bytes: [u8; 4] = entry.default_blob[offset..offset + 4]
                .try_into()
                .expect("fixed i32 declaration default");
            defaults.insert(
                field.name.clone(),
                serde_json::Value::from(i32::from_le_bytes(bytes)),
            );
        }
        let defaults = serde_json::to_vec(&defaults).expect("serialize declaration defaults");
        data.extend_from_slice(&(defaults.len() as u32).to_le_bytes());
        data.extend_from_slice(&defaults);
    }

    data.extend_from_slice(&0u16.to_le_bytes());
    data
}

fn write_aggregate_layout(data: &mut Vec<u8>, layout: &[AggregateLeaf]) {
    data.extend_from_slice(&(layout.len() as u16).to_le_bytes());
    for leaf in layout {
        data.push(leaf.tag);
        data.extend_from_slice(&u16::MAX.to_le_bytes());
        data.extend_from_slice(&(leaf.path.len() as u16).to_le_bytes());
        data.extend_from_slice(leaf.path.as_bytes());
        write_alias_vector(data, &leaf.aliases);
    }
}

fn write_alias_vector(data: &mut Vec<u8>, aliases: &[String]) {
    data.extend_from_slice(&(aliases.len() as u16).to_le_bytes());
    for alias in aliases {
        data.extend_from_slice(&(alias.len() as u16).to_le_bytes());
        data.extend_from_slice(alias.as_bytes());
    }
}

fn write_field_map(entries: &[FieldBlobEntry], behaviors: &[(&str, u64)]) -> PathBuf {
    // A process-wide atomic counter guarantees a distinct path per call. A bare
    // timestamp is not unique enough: two of these tests running in parallel can
    // land on the same clock tick, collide on one file, and read each other's
    // field map.
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let mut dir = std::env::temp_dir();
    dir.push(format!(
        "acacia_field_map_test_{}_{}",
        std::process::id(),
        SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).expect("failed to create temporary script metadata dir");

    let data = build_field_map_bin(entries);
    let path = dir.join("field_map.bin");
    let mut file = File::create(&path).expect("failed to create temporary field_map.bin");
    file.write_all(&data)
        .expect("failed to write temporary field_map.bin");
    let behaviors = behaviors
        .iter()
        .map(|(full_name, type_id)| {
            serde_json::json!({
                "fullName": full_name,
                "name": full_name.rsplit('.').next().unwrap_or(full_name),
                "typeId": type_id,
                "callbackMask": 255,
                "dimension": "general"
            })
        })
        .collect::<Vec<_>>();
    std::fs::write(
        dir.join("behavior_manifest.json"),
        serde_json::to_vec(&serde_json::json!({
            "schemaVersion": 1,
            "behaviors": behaviors
        }))
        .unwrap(),
    )
    .expect("failed to write temporary behavior_manifest.json");
    path
}

fn remove_field_map_pair(path: &std::path::Path) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::remove_dir_all(parent);
    }
}

fn call_field_map_load(path: &PathBuf) -> StatusCode {
    let bytes = path.to_string_lossy().as_bytes().to_vec();
    unsafe { acacia_field_map_load(bytes.as_ptr(), bytes.len() as i32) }
}

fn field_map_layout(user_field_size: usize, requested_alignment: usize) -> (usize, usize) {
    let total_blob_size = align_up(user_field_size, requested_alignment).unwrap();
    (requested_alignment, total_blob_size)
}

fn empty_blob_field_map(blob_size: u32, blob_alignment: u32) -> FieldMapResource {
    FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: TYPE_ID.0,
            layout_fingerprint: 0,
            type_aliases: vec![],
            blob_size,
            blob_alignment,
            fields: Vec::new(),
            dynamic_fields: Vec::new(),
            default_blob: vec![0; blob_size as usize],
            dynamic_defaults: Vec::new(),
        })
        .expect("seal canonical v7 field-map fixture"),
    ])
}

#[test]
fn register_type_success() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let status = register_type(TYPE_ID);
    assert_eq!(status, StatusCode::Ok);

    clear_world_ptr();
}

#[test]
fn register_field_blob_aligns_user_field_size() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let status = register_field_blob_layout(&mut world, ScriptTypeId::from(TYPE_ID), 1, 16);
    assert_eq!(status, StatusCode::Ok);

    let tid = ScriptTypeId::from(TYPE_ID);
    let map = world.resource::<ScriptTypeMap>();
    assert_eq!(map.user_field_size(tid), 1);
    assert_eq!(map.field_blob_size(tid), 16);
    assert_eq!(map.field_blob_alignment(tid), 16);

    clear_world_ptr();
}

#[test]
fn register_field_blob_zero_size_registers_no_storage_layout() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let status = register_field_blob_layout(&mut world, ScriptTypeId::from(TYPE_ID), 0, 16);
    assert_eq!(status, StatusCode::Ok);

    let tid = ScriptTypeId::from(TYPE_ID);
    let map = world.resource::<ScriptTypeMap>();
    assert_eq!(map.field_blob_size(tid), 0);
    assert_eq!(map.field_blob_alignment(tid), 1);

    clear_world_ptr();
}

#[test]
fn identical_type_reregistration_reuses_native_storage_metadata() {
    let mut world = setup_world();
    world.insert_resource(empty_blob_field_map(8, 8));
    set_world_ptr(&mut world as *mut World);

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = world.spawn();
    let type_id = ScriptTypeId::from(TYPE_ID);
    assert_eq!(
        acacia_script_attach(FfiEntity::from(entity), TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    let fixed = 0x0123_4567_89ab_cdefu64.to_le_bytes();
    world
        .resource_mut::<ManagedScriptStore>()
        .get_mut(entity, type_id)
        .expect("managed script entry")
        .fixed_fields_mut()
        .copy_from_slice(&fixed);
    let schema = world.resource::<FieldMapResource>().reference_schema();
    ScriptReferenceTable::register(&mut world);
    world.add_component(entity, ScriptReferenceTable::new(schema));
    let reference_owner = world
        .get_component::<ScriptReferenceTable>(entity)
        .expect("reference table")
        .owner();
    let registry_len = world.component_registry().iter().count();

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let script_types = world.resource::<ScriptTypeMap>();
    assert_eq!(script_types.field_blob_size(type_id), fixed.len());
    assert_eq!(script_types.field_blob_alignment(type_id), 8);
    assert_eq!(world.component_registry().iter().count(), registry_len);
    assert_eq!(script_fixed_fields(&world, entity, TYPE_ID), fixed);
    assert_eq!(
        world
            .get_component::<ScriptReferenceTable>(entity)
            .expect("reference table after re-registration")
            .owner(),
        reference_owner
    );

    clear_world_ptr();
}

#[test]
fn mismatched_blob_reregistration_fails_without_mutating_native_storage() {
    let mut world = setup_world();
    world.insert_resource(empty_blob_field_map(8, 8));
    set_world_ptr(&mut world as *mut World);

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = world.spawn();
    let type_id = ScriptTypeId::from(TYPE_ID);
    assert_eq!(
        acacia_script_attach(FfiEntity::from(entity), TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    let fixed = 0xfedc_ba98_7654_3210u64.to_le_bytes();
    world
        .resource_mut::<ManagedScriptStore>()
        .get_mut(entity, type_id)
        .expect("managed script entry")
        .fixed_fields_mut()
        .copy_from_slice(&fixed);
    let registry_len = world.component_registry().iter().count();

    assert_eq!(
        register_field_blob_layout(&mut world, type_id, 16, 8),
        StatusCode::InvalidArgument
    );

    let script_types = world.resource::<ScriptTypeMap>();
    assert_eq!(script_types.field_blob_size(type_id), fixed.len());
    assert_eq!(script_types.field_blob_alignment(type_id), 8);
    assert_eq!(world.component_registry().iter().count(), registry_len);
    assert_eq!(script_fixed_fields(&world, entity, TYPE_ID), fixed);

    clear_world_ptr();
}

#[test]
fn register_type_null_ptr_returns_invalid_argument() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let status = unsafe {
        acacia_script_register_type(TYPE_ID, TEST_LAYOUT_FINGERPRINT, std::ptr::null(), 0, 0xFF)
    };
    assert_eq!(status, StatusCode::InvalidArgument);

    clear_world_ptr();
}

#[test]
fn register_type_negative_len_returns_invalid_argument() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let name = "x";
    let status = unsafe {
        acacia_script_register_type(TYPE_ID, TEST_LAYOUT_FINGERPRINT, name.as_ptr(), -1, 0xFF)
    };
    assert_eq!(status, StatusCode::InvalidArgument);

    clear_world_ptr();
}

#[test]
fn field_map_load_rejects_nonempty_metadata_before_script_registration() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let type_id = field_map_script_type_id();
    let entry = acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        type_id: type_id.0,
        layout_fingerprint: 0,
        type_aliases: vec![],
        blob_size: 12,
        blob_alignment: 16,
        fields: Vec::new(),
        dynamic_fields: Vec::new(),
        default_blob: vec![0; 12],
        dynamic_defaults: Vec::new(),
    })
    .expect("seal canonical v7 field-map fixture");
    let path = write_field_map(
        std::slice::from_ref(&entry),
        &[(FIELD_MAP_SCRIPT_NAME, type_id.0)],
    );
    let status = call_field_map_load(&path);
    remove_field_map_pair(&path);
    assert_eq!(status, StatusCode::InternalError);
    assert!(world.get_resource::<FieldMapResource>().is_none());

    clear_world_ptr();
}

#[test]
fn field_map_load_after_register_updates_layout() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let type_id = field_map_script_type_id();
    let entry = acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        type_id: type_id.0,
        layout_fingerprint: 0,
        type_aliases: vec![],
        blob_size: 32,
        blob_alignment: 32,
        fields: Vec::new(),
        dynamic_fields: Vec::new(),
        default_blob: vec![0; 32],
        dynamic_defaults: Vec::new(),
    })
    .expect("seal canonical v7 field-map fixture");
    assert_eq!(
        register_type_with_metadata(type_id, FIELD_MAP_SCRIPT_NAME, entry.layout_fingerprint),
        StatusCode::Ok
    );
    let tid = ScriptTypeId::from(type_id);
    assert_eq!(world.resource::<ScriptTypeMap>().user_field_size(tid), 0);
    let path = write_field_map(
        std::slice::from_ref(&entry),
        &[(FIELD_MAP_SCRIPT_NAME, type_id.0)],
    );
    let status = call_field_map_load(&path);
    remove_field_map_pair(&path);
    assert_eq!(
        status,
        StatusCode::Ok,
        "{}",
        acacia_scripting_core::error_buffer::peek_last_error()
    );

    let (_, expected_total) = field_map_layout(32, 32);
    let map = world.resource::<ScriptTypeMap>();
    assert_eq!(map.user_field_size(tid), 32);
    assert_eq!(map.field_blob_size(tid), expected_total);
    assert!(world
        .resource::<FieldMapResource>()
        .get_by_name("TestScript")
        .is_some());

    clear_world_ptr();
}

fn fixed_i32_field_map_entry(name: &str, field_name: &str) -> FieldBlobEntry {
    acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        type_id: xxhash_rust::xxh64::xxh64(name.as_bytes(), 0),
        layout_fingerprint: 0,
        type_aliases: Vec::new(),
        blob_size: 4,
        blob_alignment: 4,
        fields: vec![FieldEntry {
            type_tag: DYNAMIC_TAG_I32,
            ecs_offset: 0,
            name: field_name.to_owned(),
            aliases: Vec::new(),
        }],
        dynamic_fields: Vec::new(),
        default_blob: vec![0; 4],
        dynamic_defaults: Vec::new(),
    })
    .expect("seal transactional registration fixture")
}

fn load_staged_registration_set(entries: &[FieldBlobEntry], names: &[&str]) -> StatusCode {
    assert_eq!(entries.len(), names.len());
    assert_eq!(acacia_script_registration_begin(), StatusCode::Ok);
    for (entry, name) in entries.iter().zip(names) {
        assert_eq!(
            register_type_with_metadata(
                FfiScriptTypeId(entry.type_id),
                name,
                entry.layout_fingerprint,
            ),
            StatusCode::Ok
        );
    }
    let behaviors = entries
        .iter()
        .zip(names)
        .map(|(entry, name)| (*name, entry.type_id))
        .collect::<Vec<_>>();
    let path = write_field_map(entries, &behaviors);
    let status = call_field_map_load(&path);
    remove_field_map_pair(&path);
    status
}

fn insert_registration_test_script(
    world: &mut World,
    type_id: ScriptTypeId,
    gc_handle: u64,
) -> acacia_core::Entity {
    let entity = world.spawn();
    let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
    let slot = ScriptSlot::new(GCHandle(gc_handle), entity_bits, CallbackMask::NONE);
    world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            entity,
            type_id,
            ManagedScriptEntry::new(slot, vec![0; 4]),
            4,
        )
        .expect("registration test script storage");
    entity
}

#[test]
fn registration_set_commit_replaces_removed_types_and_accepts_empty_set() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let first_name = "Game.FirstScript";
    let first = fixed_i32_field_map_entry(first_name, "Value");
    assert_eq!(
        load_staged_registration_set(std::slice::from_ref(&first), &[first_name]),
        StatusCode::Ok
    );
    assert!(world
        .resource::<ScriptTypeMap>()
        .get(ScriptTypeId(first.type_id))
        .is_some());

    let second_name = "Game.SecondScript";
    let second = fixed_i32_field_map_entry(second_name, "Value");
    assert_eq!(
        load_staged_registration_set(std::slice::from_ref(&second), &[second_name]),
        StatusCode::Ok
    );
    let script_types = world.resource::<ScriptTypeMap>();
    assert!(script_types.get(ScriptTypeId(first.type_id)).is_none());
    assert!(script_types.get(ScriptTypeId(second.type_id)).is_some());
    let field_map = world.resource::<FieldMapResource>();
    assert!(field_map.get_by_id(first.type_id).is_none());
    assert!(field_map.get_by_id(second.type_id).is_some());

    assert_eq!(load_staged_registration_set(&[], &[]), StatusCode::Ok);
    assert!(world
        .resource::<ScriptTypeMap>()
        .registration_snapshot()
        .is_empty());
    assert!(world
        .resource::<FieldMapResource>()
        .get_by_id(second.type_id)
        .is_none());

    clear_world_ptr();
}

#[test]
fn registration_set_commit_purges_removed_neutralized_storage() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let name = "Game.RemovedNeutralizedScript";
    let entry = fixed_i32_field_map_entry(name, "Value");
    assert_eq!(
        load_staged_registration_set(std::slice::from_ref(&entry), &[name]),
        StatusCode::Ok
    );
    let type_id = ScriptTypeId(entry.type_id);
    let entity = insert_registration_test_script(&mut world, type_id, 0);
    let retained_name = "Game.RetainedPendingScript";
    let mut pending = PendingScriptFields::default();
    pending.insert_existing_native(name.to_owned());
    pending.insert_authored(retained_name.to_owned(), b"value = 7".to_vec());
    PendingScriptFields::register(&mut world);
    world.add_component(entity, pending);
    assert!(world
        .resource::<ManagedScriptStore>()
        .contains(entity, type_id));

    assert_eq!(load_staged_registration_set(&[], &[]), StatusCode::Ok);
    assert!(!world.resource::<ScriptTypeMap>().is_registered(type_id));
    assert!(world
        .resource::<FieldMapResource>()
        .get_by_id(entry.type_id)
        .is_none());
    assert!(!world
        .resource::<ManagedScriptStore>()
        .contains(entity, type_id));
    let pending = world
        .get_component::<PendingScriptFields>(entity)
        .expect("unrelated pending script must remain");
    assert!(pending.origin(name).is_none());
    assert_eq!(
        pending.scripts.get(retained_name).map(Vec::as_slice),
        Some(b"value = 7".as_slice())
    );

    clear_world_ptr();
}

#[test]
fn registration_set_rejects_live_type_removal_without_partial_cleanup() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let name = "Game.LiveReloadScript";
    let entry = fixed_i32_field_map_entry(name, "Value");
    assert_eq!(
        load_staged_registration_set(std::slice::from_ref(&entry), &[name]),
        StatusCode::Ok
    );
    let type_id = ScriptTypeId(entry.type_id);
    let neutralized_entity = insert_registration_test_script(&mut world, type_id, 0);
    let live_entity = insert_registration_test_script(&mut world, type_id, 77);
    let active_info = world
        .resource::<ScriptTypeMap>()
        .get(type_id)
        .expect("active registration")
        .clone();

    assert_eq!(
        load_staged_registration_set(&[], &[]),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        world.resource::<ScriptTypeMap>().get(type_id),
        Some(&active_info)
    );
    assert!(!world.resource::<ScriptTypeMap>().registration_set_active());
    assert!(world
        .resource::<FieldMapResource>()
        .get_by_id(entry.type_id)
        .is_some());
    let store = world.resource::<ManagedScriptStore>();
    assert!(store.contains(neutralized_entity, type_id));
    assert_eq!(
        store
            .get(live_entity, type_id)
            .expect("live storage remains")
            .slot()
            .gc_handle,
        77
    );

    clear_world_ptr();
}

#[test]
fn failed_registration_sets_preserve_active_metadata_and_native_registry() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let active_name = "Game.ReloadableScript";
    let active = fixed_i32_field_map_entry(active_name, "Value");
    assert_eq!(
        load_staged_registration_set(std::slice::from_ref(&active), &[active_name]),
        StatusCode::Ok
    );
    let active_type_id = ScriptTypeId(active.type_id);
    let active_info = world
        .resource::<ScriptTypeMap>()
        .get(active_type_id)
        .expect("active registration")
        .clone();
    let registry_len = world.component_registry().iter().count();

    let extra_name = "Game.UnshippedScript";
    let extra = fixed_i32_field_map_entry(extra_name, "Value");
    assert_eq!(acacia_script_registration_begin(), StatusCode::Ok);
    assert_eq!(
        register_type_with_metadata(
            FfiScriptTypeId(extra.type_id),
            extra_name,
            extra.layout_fingerprint,
        ),
        StatusCode::Ok
    );
    let mismatched_path = write_field_map(
        std::slice::from_ref(&active),
        &[(active_name, active.type_id)],
    );
    assert_eq!(
        call_field_map_load(&mismatched_path),
        StatusCode::InternalError
    );
    remove_field_map_pair(&mismatched_path);
    assert_eq!(world.component_registry().iter().count(), registry_len);
    assert_eq!(
        world.resource::<ScriptTypeMap>().get(active_type_id),
        Some(&active_info)
    );
    assert!(!world.resource::<ScriptTypeMap>().registration_set_active());

    let changed = fixed_i32_field_map_entry(active_name, "RenamedValue");
    assert_ne!(changed.layout_fingerprint, active.layout_fingerprint);
    assert_eq!(
        load_staged_registration_set(std::slice::from_ref(&changed), &[active_name]),
        StatusCode::InvalidArgument
    );
    assert_eq!(world.component_registry().iter().count(), registry_len);
    assert_eq!(
        world.resource::<ScriptTypeMap>().get(active_type_id),
        Some(&active_info)
    );
    let retained = world
        .resource::<FieldMapResource>()
        .get_by_id(active.type_id)
        .expect("previous field map remains active");
    assert_eq!(retained.layout_fingerprint, active.layout_fingerprint);
    assert_eq!(retained.fields[0].name, "Value");

    clear_world_ptr();
}

#[test]
fn field_map_load_rejects_historical_alias_as_runtime_registration() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let stale_type_id = field_map_script_type_id();
    assert_eq!(register_type(stale_type_id), StatusCode::Ok);
    let canonical_name = "Game.RenamedScript";
    let canonical_type_id = xxhash_rust::xxh64::xxh64(canonical_name.as_bytes(), 0);
    let entry = acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        type_id: canonical_type_id,
        layout_fingerprint: 0,
        type_aliases: vec![stale_type_id.0],
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: Vec::new(),
        default_blob: Vec::new(),
        dynamic_defaults: Vec::new(),
    })
    .expect("seal canonical v7 field-map fixture");
    let path = write_field_map(
        std::slice::from_ref(&entry),
        &[(canonical_name, canonical_type_id)],
    );

    let status = call_field_map_load(&path);
    remove_field_map_pair(&path);

    assert_eq!(status, StatusCode::InternalError);
    assert!(world.get_resource::<FieldMapResource>().is_none());
    clear_world_ptr();
}

#[test]
fn sealed_field_map_accepts_exact_registration_and_rejects_alias_rewrite() {
    let mut world = setup_world();
    let canonical_type_id = field_map_script_type_id();
    let alias_type_id = FfiScriptTypeId(xxhash_rust::xxh64::xxh64(b"Old.TestScript", 0));
    let entry = acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
        type_id: canonical_type_id.0,
        layout_fingerprint: 0,
        type_aliases: vec![alias_type_id.0],
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: Vec::new(),
        default_blob: Vec::new(),
        dynamic_defaults: Vec::new(),
    })
    .expect("seal canonical v7 field-map fixture");
    let path = write_field_map(
        std::slice::from_ref(&entry),
        &[(FIELD_MAP_SCRIPT_NAME, canonical_type_id.0)],
    );
    let field_map_bytes = std::fs::read(&path).unwrap();
    let behavior_manifest_bytes =
        std::fs::read(path.parent().unwrap().join("behavior_manifest.json")).unwrap();
    let resource = acacia_scripting_core::field_map::parse_named_field_map(
        &field_map_bytes,
        &behavior_manifest_bytes,
    )
    .unwrap();
    remove_field_map_pair(&path);
    world.insert_resource(resource);
    set_world_ptr(&mut world as *mut World);

    assert_eq!(
        register_type_with_metadata(
            canonical_type_id,
            FIELD_MAP_SCRIPT_NAME,
            entry.layout_fingerprint,
        ),
        StatusCode::Ok
    );
    assert_eq!(register_type(alias_type_id), StatusCode::InvalidArgument);
    let script_types = world.resource::<ScriptTypeMap>();
    assert!(script_types.is_registered(ScriptTypeId::from(canonical_type_id)));
    assert!(!script_types.is_registered(ScriptTypeId::from(alias_type_id)));

    clear_world_ptr();
}

#[test]
fn register_type_no_world_returns_internal_error() {
    clear_world_ptr();
    let status = register_type(TYPE_ID);
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn attach_without_registered_type_returns_script_not_found() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = acacia_entity_create();
    let status = acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    assert_eq!(status, StatusCode::ScriptNotFound);

    clear_world_ptr();
}

#[test]
fn attach_success() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let entity = acacia_entity_create();
    let status = acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    assert_eq!(status, StatusCode::Ok);

    clear_world_ptr();
}

#[test]
fn attach_rejects_zero_gc_handle() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, FfiGCHandle(0)),
        StatusCode::InvalidArgument
    );
    assert!(!world.resource::<ManagedScriptStore>().contains(
        acacia_core::Entity::from(entity),
        ScriptTypeId::from(TYPE_ID)
    ));

    clear_world_ptr();
}

#[test]
fn attach_to_dead_entity_returns_entity_dead() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let entity = acacia_entity_create();
    acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);
    let status = acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    assert_eq!(status, StatusCode::EntityDead);

    clear_world_ptr();
}

#[test]
fn detach_success() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let entity = acacia_entity_create();
    acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    let status = acacia_script_detach(entity, TYPE_ID);
    assert_eq!(status, StatusCode::Ok);

    clear_world_ptr();
}

#[test]
fn detach_not_found_returns_script_not_found() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = acacia_entity_create();
    let status = acacia_script_detach(entity, TYPE_ID);
    assert_eq!(status, StatusCode::ScriptNotFound);

    clear_world_ptr();
}

#[test]
fn set_enabled_false_disables_script() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let entity = acacia_entity_create();
    acacia_script_attach(entity, TYPE_ID, GC_HANDLE);

    let identity = script_attachment_identity(&world, entity, TYPE_ID);
    let status = acacia_script_set_enabled(entity, TYPE_ID, identity, FfiBool::FALSE);
    assert_eq!(status, StatusCode::Ok);

    clear_world_ptr();

    let e = acacia_core::Entity::from(entity);
    assert!(!script_entry(&world, e, TYPE_ID).slot().is_enabled());
}

#[test]
fn set_enabled_no_script_returns_not_found() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = acacia_entity_create();
    let status = acacia_script_set_enabled(entity, TYPE_ID, 1, FfiBool::FALSE);
    assert_eq!(status, StatusCode::ScriptNotFound);

    clear_world_ptr();
}

#[test]
fn set_enabled_dead_entity_returns_entity_dead() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = acacia_entity_create();
    acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);
    let status = acacia_script_set_enabled(entity, TYPE_ID, 1, FfiBool::FALSE);
    assert_eq!(status, StatusCode::EntityDead);

    clear_world_ptr();
}

#[test]
fn stale_attachment_identity_cannot_toggle_same_key_replacement() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    let stale_identity = script_attachment_identity(&world, entity, TYPE_ID);
    assert_eq!(acacia_script_detach(entity, TYPE_ID), StatusCode::Ok);
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, FfiGCHandle(0xbeef)),
        StatusCode::Ok
    );
    let replacement_identity = script_attachment_identity(&world, entity, TYPE_ID);
    assert_ne!(replacement_identity, stale_identity);

    assert_eq!(
        acacia_script_set_enabled(entity, TYPE_ID, stale_identity, FfiBool::FALSE),
        StatusCode::InvalidHandle
    );
    assert!(
        script_entry(&world, acacia_core::Entity::from(entity), TYPE_ID)
            .slot()
            .is_enabled()
    );
    assert_eq!(
        acacia_script_set_enabled(entity, TYPE_ID, replacement_identity, FfiBool::FALSE),
        StatusCode::Ok
    );
    assert!(
        !script_entry(&world, acacia_core::Entity::from(entity), TYPE_ID)
            .slot()
            .is_enabled()
    );

    clear_world_ptr();
}

#[test]
fn attach_no_world_returns_internal_error() {
    clear_world_ptr();
    let status = acacia_script_attach(FfiEntity(1), TYPE_ID, GC_HANDLE);
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn detach_no_world_returns_internal_error() {
    clear_world_ptr();
    let status = acacia_script_detach(FfiEntity(1), TYPE_ID);
    assert_eq!(status, StatusCode::InternalError);
}

// --- Lifecycle callback tests ---

use std::cell::{Cell, RefCell};

thread_local! {
    static AWAKE_COUNT: Cell<u32> = const { Cell::new(0) };
    static ENABLE_COUNT: Cell<u32> = const { Cell::new(0) };
    static DISABLE_COUNT: Cell<u32> = const { Cell::new(0) };
    static DESTROY_COUNT: Cell<u32> = const { Cell::new(0) };
    static AWAKE_BLOB_BITS: Cell<Option<u32>> = const { Cell::new(None) };
    static AWAKE_DYNAMIC_FIELD: RefCell<Option<(u8, Vec<u8>)>> = const { RefCell::new(None) };
    static CALLBACK_ORDER: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    static BIND_ATTACHMENTS: RefCell<Vec<DispatchAttachmentEntry>> = const { RefCell::new(Vec::new()) };
    static AWAKE_HOOK: Cell<Option<LifecycleHook>> = const { Cell::new(None) };
    static ENABLE_HOOK: Cell<Option<LifecycleHook>> = const { Cell::new(None) };
    static DISABLE_HOOK: Cell<Option<LifecycleHook>> = const { Cell::new(None) };
    static DESTROY_HOOK: Cell<Option<LifecycleHook>> = const { Cell::new(None) };
    static PHASE_HOOK: Cell<Option<LifecycleHook>> = const { Cell::new(None) };
    static DESTROYED_ENTITIES: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
}

type LifecycleHook = fn(u64, u64);

fn reset_lifecycle_counts() {
    AWAKE_COUNT.with(|c| c.set(0));
    ENABLE_COUNT.with(|c| c.set(0));
    DISABLE_COUNT.with(|c| c.set(0));
    DESTROY_COUNT.with(|c| c.set(0));
    AWAKE_BLOB_BITS.with(|c| c.set(None));
    AWAKE_DYNAMIC_FIELD.with(|c| *c.borrow_mut() = None);
    CALLBACK_ORDER.with(|c| c.borrow_mut().clear());
    BIND_ATTACHMENTS.with(|entries| entries.borrow_mut().clear());
    DESTROYED_ENTITIES.with(|entities| entities.borrow_mut().clear());
    PHASE_HOOK.with(|hook| hook.set(None));
}

fn destroyed_entities() -> Vec<u64> {
    DESTROYED_ENTITIES.with(|entities| entities.borrow().clone())
}

fn mock_awake(_gc: u64, _e: u64) {
    AWAKE_COUNT.with(|c| c.set(c.get() + 1));
    CALLBACK_ORDER.with(|c| c.borrow_mut().push("awake"));
}

fn mock_enable(_gc: u64, _e: u64) {
    ENABLE_COUNT.with(|c| c.set(c.get() + 1));
    CALLBACK_ORDER.with(|c| c.borrow_mut().push("enable"));
}

fn mock_disable(_gc: u64, _e: u64) {
    DISABLE_COUNT.with(|c| c.set(c.get() + 1));
}

fn mock_destroy(_gc: u64, _e: u64) {
    DESTROY_COUNT.with(|c| c.set(c.get() + 1));
}

fn mock_phase_disables_script(_gc: u64, entity_bits: u64) {
    let identity = acacia_scripting_core::ffi::access::read_world(|world| {
        script_attachment_identity(world, FfiEntity(entity_bits), TYPE_ID)
    })
    .expect("phase callback must retain world access");
    assert_eq!(
        acacia_script_set_enabled(FfiEntity(entity_bits), TYPE_ID, identity, FfiBool::FALSE,),
        StatusCode::Ok
    );
    assert_eq!(
        DISABLE_COUNT.with(Cell::get),
        0,
        "script-originated lifecycle controls must wait for the phase callback to return"
    );
}

fn capture_awake_blob(entity_bits: u64) {
    let bits = acacia_scripting_core::ffi::access::read_world(|world| {
        let entity = acacia_core::Entity::from(FfiEntity(entity_bits));
        let bytes: [u8; 4] = world
            .get_resource::<ManagedScriptStore>()?
            .get(entity, ScriptTypeId::from(TYPE_ID))?
            .fixed_fields()
            .try_into()
            .ok()?;
        Some(u32::from_ne_bytes(bytes))
    })
    .flatten();
    if let Some(bits) = bits {
        AWAKE_BLOB_BITS.with(|cell| cell.set(Some(bits)));
    }
}

fn mock_awake_reads_blob(gc_handle: u64, entity_bits: u64) {
    capture_awake_blob(entity_bits);
    mock_awake(gc_handle, entity_bits);
}

fn capture_awake_dynamic_label(entity_bits: u64) {
    let value = acacia_scripting_core::ffi::access::read_world(|world| {
        world
            .get_resource::<ManagedScriptStore>()?
            .dynamic_fields(acacia_core::Entity::from(FfiEntity(entity_bits)))?
            .get(TYPE_ID.0, "Label")
            .map(|value| (value.encoding as u8, value.bytes.clone()))
    })
    .flatten();
    if let Some(value) = value {
        AWAKE_DYNAMIC_FIELD.with(|cell| *cell.borrow_mut() = Some(value));
    }
}

fn mock_awake_reads_dynamic_label(gc_handle: u64, entity_bits: u64) {
    capture_awake_dynamic_label(entity_bits);
    mock_awake(gc_handle, entity_bits);
}

fn mock_awake_reads_native_defaults(gc_handle: u64, entity_bits: u64) {
    capture_awake_blob(entity_bits);
    capture_awake_dynamic_label(entity_bits);
    mock_awake(gc_handle, entity_bits);
}

unsafe extern "C" fn mock_lifecycle_dispatch_packet(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    if packet_ptr.is_null() || packet_len < PACKET_HEADER_BYTES as u32 {
        return u32::from(PacketStatus::InvalidPacket);
    }
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let request_header = match PacketHeader::decode(packet) {
        Ok(header) => header,
        Err(_) => return u32::from(PacketStatus::InvalidPacket),
    };
    let status = match PacketView::decode_request(packet) {
        Ok(view) => match view.header().opcode {
            Opcode::DispatchControl => dispatch_lifecycle_controls(&view),
            Opcode::DispatchPhase => validate_lifecycle_phase(&view),
            _ => Err(
                acacia_scripting_core::script_packet::WireError::InvalidSemantics(
                    "lifecycle test dispatcher received a non-dispatch opcode",
                ),
            ),
        }
        .map_or(PacketStatus::InvalidPacket, |()| PacketStatus::Ok),
        Err(_) => PacketStatus::InvalidPacket,
    };
    packet.fill(0);
    let response = PacketHeader {
        opcode: request_header.opcode,
        flags: PACKET_FLAG_RESPONSE,
        status,
        used_bytes: PACKET_HEADER_BYTES as u32,
        required_bytes: PACKET_HEADER_BYTES as u32,
        record_count: 0,
        records_offset: 0,
        payload_offset: 0,
        payload_length: 0,
        request_id: request_header.request_id,
        transaction_id: 0,
        storage_epoch: request_header.storage_epoch,
    };
    if response.encode(packet).is_err() {
        return u32::from(PacketStatus::Internal);
    }
    u32::from(status)
}

fn validate_lifecycle_phase(view: &PacketView<'_>) -> WireResult<()> {
    view.validate_top_level::<DispatchPhaseRecord>()?;
    let header = view.header();
    let phase =
        view.records::<DispatchPhaseRecord>(header.records_offset, 1, "lifecycle test phase")?[0];
    let entries = view.records::<DispatchPhaseEntry>(
        phase.entries_offset,
        phase.entry_count,
        "lifecycle test phase entries",
    )?;
    phase.validate_entries(&entries)?;
    if let Some(hook) = PHASE_HOOK.with(Cell::get) {
        for entry in entries {
            if entry.flags & PHASE_ENTRY_FLAG_INVOKE != 0 {
                hook(entry.gc_handle, entry.entity_bits);
            }
        }
    }
    Ok(())
}

fn dispatch_lifecycle_controls(view: &PacketView<'_>) -> WireResult<()> {
    view.validate_top_level::<DispatchControlRecord>()?;
    let header = view.header();
    let controls = view.records::<DispatchControlRecord>(
        header.records_offset,
        header.record_count,
        "lifecycle test controls",
    )?;
    for control in controls {
        if control.control == ScriptDispatchControl::BindAttachment {
            let entries = view.records::<DispatchAttachmentEntry>(
                control.entries_offset,
                control.entry_count,
                "lifecycle test attachment entries",
            )?;
            BIND_ATTACHMENTS.with(|captured| captured.borrow_mut().extend(entries));
            CALLBACK_ORDER.with(|order| order.borrow_mut().push("bind"));
            continue;
        }
        let hook = match control.control {
            ScriptDispatchControl::Awake => AWAKE_HOOK.with(Cell::get),
            ScriptDispatchControl::Enable => ENABLE_HOOK.with(Cell::get),
            ScriptDispatchControl::Disable => DISABLE_HOOK.with(Cell::get),
            ScriptDispatchControl::Destroy => DESTROY_HOOK.with(Cell::get),
            ScriptDispatchControl::EntityDestroyed => {
                DESTROYED_ENTITIES
                    .with(|entities| entities.borrow_mut().push(control.context_entity_bits));
                None
            }
            ScriptDispatchControl::BeginFrame
            | ScriptDispatchControl::EndFrame
            | ScriptDispatchControl::RetireReferences
            | ScriptDispatchControl::PumpEvents
            | ScriptDispatchControl::Collision3D
            | ScriptDispatchControl::Trigger3D
            | ScriptDispatchControl::Collision2D
            | ScriptDispatchControl::Trigger2D
            | ScriptDispatchControl::BindAttachment => None,
        };
        let Some(hook) = hook else {
            continue;
        };
        let entries = view.records::<DispatchLifecycleEntry>(
            control.entries_offset,
            control.entry_count,
            "lifecycle test entries",
        )?;
        for entry in entries {
            hook(entry.gc_handle, entry.entity_bits);
        }
    }
    Ok(())
}

fn setup_world_with_lifecycle() -> World {
    let mut world = World::new();
    let mut dispatcher = ScriptDispatcher::new();
    dispatcher.dispatch_packet = Some(mock_lifecycle_dispatch_packet);
    world.insert_resource(dispatcher);
    world.insert_resource(ScriptStorageEpoch::default());
    AWAKE_HOOK.with(|hook| hook.set(Some(mock_awake)));
    ENABLE_HOOK.with(|hook| hook.set(Some(mock_enable)));
    DISABLE_HOOK.with(|hook| hook.set(Some(mock_disable)));
    DESTROY_HOOK.with(|hook| hook.set(Some(mock_destroy)));
    // Managed script teardown now fires exclusively via the ECS despawn observer
    // (the production `ScriptingPlugin` installs it at the same point it installs
    // the dispatcher); install it here so despawns exercise real teardown.
    crate::systems::install_script_teardown_observer(&mut world);
    // The production `ScriptingPlugin` installs the clone observer at the same
    // point; install it here so entity clones exercise real script re-shelling.
    crate::systems::install_script_clone_observer(&mut world);
    world
}

#[test]
fn attach_fires_awake_then_enable() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let entity = acacia_entity_create();
    let status = acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    assert_eq!(status, StatusCode::Ok);

    let expected_attachment_identity =
        script_entry(&world, acacia_core::Entity::from(entity), TYPE_ID).attachment_identity();
    BIND_ATTACHMENTS.with(|entries| {
        assert_eq!(
            entries.borrow().as_slice(),
            [DispatchAttachmentEntry {
                gc_handle: GC_HANDLE.0,
                entity_bits: entity.0,
                script_type_id: TYPE_ID.0,
                attachment_identity: expected_attachment_identity,
                enabled: 1,
            }]
        );
    });
    CALLBACK_ORDER.with(|order| {
        assert_eq!(order.borrow().as_slice(), ["bind", "awake", "enable"]);
    });

    assert_eq!(
        AWAKE_COUNT.with(|c| c.get()),
        1,
        "on_awake must fire once on attach"
    );
    assert_eq!(
        ENABLE_COUNT.with(|c| c.get()),
        1,
        "on_enable must fire once on attach"
    );
    assert_eq!(
        DISABLE_COUNT.with(|c| c.get()),
        0,
        "on_disable must not fire on attach"
    );
    assert_eq!(
        DESTROY_COUNT.with(|c| c.get()),
        0,
        "on_destroy must not fire on attach"
    );

    clear_world_ptr();
}

#[test]
fn callback_free_attach_binds_identity_and_synchronizes_lifecycle_state() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(
        register_type_with_callback_mask(TYPE_ID, CallbackMask::NONE.0),
        StatusCode::Ok
    );
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );

    let attachment_identity =
        script_entry(&world, acacia_core::Entity::from(entity), TYPE_ID).attachment_identity();
    BIND_ATTACHMENTS.with(|entries| {
        assert_eq!(
            entries.borrow().as_slice(),
            [DispatchAttachmentEntry {
                gc_handle: GC_HANDLE.0,
                entity_bits: entity.0,
                script_type_id: TYPE_ID.0,
                attachment_identity,
                enabled: 1,
            }]
        );
    });
    CALLBACK_ORDER.with(|order| assert_eq!(order.borrow().as_slice(), ["bind", "enable"]));
    assert_eq!(AWAKE_COUNT.with(Cell::get), 0);
    assert_eq!(ENABLE_COUNT.with(Cell::get), 1);

    clear_world_ptr();
}

#[test]
fn disabled_neutralized_adoption_does_not_dispatch_enable() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    let native_entity = acacia_core::Entity::from(entity);
    if world.get_resource::<ManagedScriptStore>().is_none() {
        world.insert_resource(ManagedScriptStore::new());
    }
    let mut placeholder = ManagedScriptEntry::new(
        ScriptSlot::new(GCHandle(0), entity.0, CallbackMask::ALL),
        Vec::new(),
    );
    placeholder.set_enabled(false);
    world
        .resource_mut::<ManagedScriptStore>()
        .insert(native_entity, ScriptTypeId::from(TYPE_ID), placeholder, 0)
        .expect("disabled placeholder insertion");

    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    assert!(!script_entry(&world, native_entity, TYPE_ID)
        .slot()
        .is_enabled());
    let attachment_identity = script_entry(&world, native_entity, TYPE_ID).attachment_identity();
    BIND_ATTACHMENTS.with(|entries| {
        assert_eq!(
            entries.borrow().as_slice(),
            [DispatchAttachmentEntry {
                gc_handle: GC_HANDLE.0,
                entity_bits: entity.0,
                script_type_id: TYPE_ID.0,
                attachment_identity,
                enabled: 0,
            }]
        );
    });
    assert_eq!(ENABLE_COUNT.with(Cell::get), 0);
    CALLBACK_ORDER.with(|order| assert_eq!(order.borrow().as_slice(), ["bind", "awake"]));

    clear_world_ptr();
}

#[test]
fn attach_installs_authored_ecs_blob_before_awake() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    AWAKE_HOOK.with(|hook| hook.set(Some(mock_awake_reads_blob)));
    set_world_ptr(&mut world as *mut World);

    world.insert_resource(FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: TYPE_ID.0,
            layout_fingerprint: 0,
            type_aliases: vec![],
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                type_tag: 0,
                ecs_offset: 0,
                name: "speed".to_string(),
                aliases: vec![],
            }],
            dynamic_fields: Vec::new(),
            default_blob: vec![0; 4],
            dynamic_defaults: Vec::new(),
        })
        .expect("seal canonical v7 field-map fixture"),
    ]));

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let entity = acacia_entity_create();
    let mut pending = PendingScriptFields::default();
    pending
        .scripts
        .insert("TestScript".to_string(), b"speed = 3.5\n".to_vec());
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    world.add_component(acacia_core::Entity::from(entity), pending);

    let status = acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    assert_eq!(status, StatusCode::Ok);

    CALLBACK_ORDER.with(|order| {
        assert_eq!(
            order.borrow().as_slice(),
            ["bind", "awake", "enable"],
            "attachment binding, Awake, and OnEnable must retain protocol order"
        );
    });
    assert_eq!(
        AWAKE_BLOB_BITS.with(|cell| cell.get()),
        Some(3.5f32.to_bits()),
        "authored fixed storage must be installed before Awake"
    );

    let blob = script_fixed_fields(&world, acacia_core::Entity::from(entity), TYPE_ID);
    assert_eq!(blob.len(), 4);
    assert_eq!(f32::from_le_bytes(blob.try_into().unwrap()), 3.5);

    clear_world_ptr();
}

#[test]
fn attach_to_world_installs_native_defaults_before_awake() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    AWAKE_HOOK.with(|hook| hook.set(Some(mock_awake_reads_native_defaults)));
    set_world_ptr(&mut world as *mut World);

    let label_field = DynamicFieldEntry {
        kind: DynamicFieldKind::Scalar,
        element_tag: 0,
        key_tag: 0,
        value_tag: DYNAMIC_TAG_STRING,
        name: "Label".to_string(),
        aliases: vec![],
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    let mut label_default = 5i32.to_le_bytes().to_vec();
    label_default.extend_from_slice(b"Ready");
    world.insert_resource(FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: TYPE_ID.0,
            layout_fingerprint: 0,
            type_aliases: vec![],
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                type_tag: 0,
                ecs_offset: 0,
                name: "speed".to_string(),
                aliases: vec![],
            }],
            dynamic_fields: vec![label_field.clone()],
            default_blob: 12.5f32.to_le_bytes().to_vec(),
            dynamic_defaults: vec![DynamicFieldDefault {
                name: "Label".to_string(),
                bytes: label_default,
            }],
        })
        .expect("seal canonical v7 field-map fixture"),
    ]));

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    let status = unsafe {
        acacia_script_attach_to_world(&mut world as *mut World, entity, TYPE_ID, GC_HANDLE)
    };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(
        AWAKE_BLOB_BITS.with(|cell| cell.get()),
        Some(12.5f32.to_bits()),
        "fixed declaration defaults must be installed before Awake"
    );
    let (encoding, bytes) = AWAKE_DYNAMIC_FIELD
        .with(|cell| cell.borrow().clone())
        .expect("dynamic declaration defaults must be installed before Awake");
    assert_eq!(encoding, DynamicFieldEncoding::Binary as u8);
    assert_eq!(
        dynamic_binary_to_toml(&bytes, &label_field),
        Some(toml::Value::String("Ready".to_string()))
    );

    clear_world_ptr();
}

#[test]
fn attach_hydrates_pending_dynamic_fields() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let label_field = DynamicFieldEntry {
        kind: DynamicFieldKind::Scalar,
        element_tag: 0,
        key_tag: 0,
        value_tag: DYNAMIC_TAG_STRING,
        name: "label".to_string(),
        aliases: vec![],
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    let mut label_default = 7i32.to_le_bytes().to_vec();
    label_default.extend_from_slice(b"Default");
    world.insert_resource(FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: TYPE_ID.0,
            layout_fingerprint: 0,
            type_aliases: vec![],
            blob_size: 0,
            blob_alignment: 1,
            fields: Vec::new(),
            dynamic_fields: vec![label_field.clone()],
            default_blob: Vec::new(),
            dynamic_defaults: vec![DynamicFieldDefault {
                name: "label".to_string(),
                bytes: label_default,
            }],
        })
        .expect("seal canonical v7 field-map fixture"),
    ]));

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let entity = acacia_entity_create();
    let mut pending = PendingScriptFields::default();
    pending
        .scripts
        .insert("TestScript".to_string(), b"label = \"Spawned\"\n".to_vec());
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    world.add_component(acacia_core::Entity::from(entity), pending);

    let status = acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    assert_eq!(status, StatusCode::Ok);

    let dynamic = script_dynamic_fields(&world, acacia_core::Entity::from(entity));
    let value = dynamic
        .get(TYPE_ID.0, "label")
        .expect("pending TOML should hydrate the dynamic field");
    assert_eq!(value.encoding, DynamicFieldEncoding::Binary);
    assert_eq!(
        dynamic_binary_to_toml(&value.bytes, &label_field),
        Some(toml::Value::String("Spawned".to_string()))
    );

    clear_world_ptr();
}

#[test]
fn attach_preserves_disabled_pending_attachment_state() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);
    world.insert_resource(FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: TYPE_ID.0,
            layout_fingerprint: 0,
            type_aliases: Vec::new(),
            blob_size: 0,
            blob_alignment: 1,
            fields: Vec::new(),
            dynamic_fields: Vec::new(),
            default_blob: Vec::new(),
            dynamic_defaults: Vec::new(),
        })
        .expect("seal disabled attachment field map"),
    ]));
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let entity = acacia_entity_create();
    let mut pending = PendingScriptFields::default();
    pending.insert_authored_with_enabled("TestScript".to_string(), Vec::new(), false);
    PendingScriptFields::register(&mut world);
    world.add_component(acacia_core::Entity::from(entity), pending);

    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    assert!(
        !script_entry(&world, acacia_core::Entity::from(entity), TYPE_ID)
            .slot()
            .is_enabled()
    );

    clear_world_ptr();
}

#[test]
fn attach_seeds_fixed_defaults_before_partial_toml_overlay() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let mut default_blob = Vec::new();
    default_blob.extend_from_slice(&12.5f32.to_le_bytes());
    default_blob.extend_from_slice(&42i32.to_le_bytes());
    world.insert_resource(FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: TYPE_ID.0,
            layout_fingerprint: 0,
            type_aliases: vec![],
            blob_size: 8,
            blob_alignment: 4,
            fields: vec![
                FieldEntry {
                    type_tag: 0,
                    ecs_offset: 0,
                    name: "speed".to_string(),
                    aliases: vec![],
                },
                FieldEntry {
                    type_tag: 1,
                    ecs_offset: 4,
                    name: "health".to_string(),
                    aliases: vec![],
                },
            ],
            dynamic_fields: Vec::new(),
            default_blob,
            dynamic_defaults: Vec::new(),
        })
        .expect("seal canonical v7 field-map fixture"),
    ]));
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let entity = acacia_entity_create();
    let mut pending = PendingScriptFields::default();
    pending
        .scripts
        .insert("TestScript".to_string(), b"health = 7\n".to_vec());
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    world.add_component(acacia_core::Entity::from(entity), pending);
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );

    let blob: [u8; 8] = script_fixed_fields(&world, acacia_core::Entity::from(entity), TYPE_ID)
        .try_into()
        .unwrap();
    assert_eq!(f32::from_le_bytes(blob[0..4].try_into().unwrap()), 12.5);
    assert_eq!(i32::from_le_bytes(blob[4..8].try_into().unwrap()), 7);

    clear_world_ptr();
}

#[test]
fn attach_parses_authored_toml_even_when_its_length_matches_blob_size() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    world.insert_resource(FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: TYPE_ID.0,
            layout_fingerprint: 0,
            type_aliases: vec![],
            blob_size: 12,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                type_tag: 0,
                ecs_offset: 0,
                name: "speed".to_string(),
                aliases: vec![],
            }],
            dynamic_fields: Vec::new(),
            default_blob: vec![0; 12],
            dynamic_defaults: Vec::new(),
        })
        .expect("seal canonical v7 field-map fixture"),
    ]));
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let authored = b"speed = 3.5\n".to_vec();
    assert_eq!(authored.len(), 12);
    let entity = acacia_entity_create();
    let mut pending = PendingScriptFields::default();
    pending.insert_authored("TestScript".to_string(), authored);
    PendingScriptFields::register(&mut world);
    world.add_component(acacia_core::Entity::from(entity), pending);
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );

    let blob: [u8; 12] = script_fixed_fields(&world, acacia_core::Entity::from(entity), TYPE_ID)
        .try_into()
        .unwrap();
    assert_eq!(f32::from_le_bytes(blob[0..4].try_into().unwrap()), 3.5);

    clear_world_ptr();
}

#[test]
fn attach_uses_explicit_materialized_blob_origin_verbatim() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    world.insert_resource(FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: TYPE_ID.0,
            layout_fingerprint: 0,
            type_aliases: vec![],
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                type_tag: 0,
                ecs_offset: 0,
                name: "speed".to_string(),
                aliases: vec![],
            }],
            dynamic_fields: Vec::new(),
            default_blob: 12.5f32.to_le_bytes().to_vec(),
            dynamic_defaults: Vec::new(),
        })
        .expect("seal canonical v7 field-map fixture"),
    ]));
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let entity = acacia_entity_create();
    let mut pending = PendingScriptFields::default();
    pending.insert_materialized("TestScript".to_string(), 3.5f32.to_le_bytes().to_vec());
    PendingScriptFields::register(&mut world);
    world.add_component(acacia_core::Entity::from(entity), pending);
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );

    let blob: [u8; 4] = script_fixed_fields(&world, acacia_core::Entity::from(entity), TYPE_ID)
        .try_into()
        .unwrap();
    assert_eq!(f32::from_le_bytes(blob), 3.5);

    clear_world_ptr();
}

#[test]
fn failed_materialized_attach_is_atomic_and_retry_succeeds() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);
    world.insert_resource(FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: TYPE_ID.0,
            layout_fingerprint: 0,
            type_aliases: vec![],
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                type_tag: 0,
                ecs_offset: 0,
                name: "speed".to_string(),
                aliases: vec![],
            }],
            dynamic_fields: Vec::new(),
            default_blob: 12.5f32.to_le_bytes().to_vec(),
            dynamic_defaults: Vec::new(),
        })
        .expect("seal canonical v7 field-map fixture"),
    ]));
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let entity = acacia_entity_create();
    let entity_id = acacia_core::Entity::from(entity);
    let mut pending = PendingScriptFields::default();
    pending.insert_materialized("TestScript".to_string(), vec![1, 2]);
    PendingScriptFields::register(&mut world);
    world.add_component(entity_id, pending);

    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::InternalError
    );
    let tid = ScriptTypeId::from(TYPE_ID);
    assert!(!world
        .resource::<ManagedScriptStore>()
        .contains(entity_id, tid));

    world
        .get_component_mut::<PendingScriptFields>(entity_id)
        .expect("pending fields retained after failed attach")
        .insert_materialized("TestScript".to_string(), 3.5f32.to_le_bytes().to_vec());
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    assert!(world
        .resource::<ManagedScriptStore>()
        .contains(entity_id, tid));

    clear_world_ptr();
}

#[test]
fn invalid_authored_fixed_fields_fail_atomically_and_can_be_retried() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);
    world.insert_resource(FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: TYPE_ID.0,
            layout_fingerprint: 0,
            type_aliases: vec![],
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                type_tag: 1,
                ecs_offset: 0,
                name: "count".to_string(),
                aliases: vec![],
            }],
            dynamic_fields: Vec::new(),
            default_blob: 42i32.to_le_bytes().to_vec(),
            dynamic_defaults: Vec::new(),
        })
        .expect("seal canonical v7 field-map fixture"),
    ]));
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    PendingScriptFields::register(&mut world);

    let tid = ScriptTypeId::from(TYPE_ID);

    let invalid_payloads = [
        vec![0xff],
        b"count = [".to_vec(),
        b"count = 2147483648\n".to_vec(),
        b"count = \"oops\"\n".to_vec(),
    ];
    let mut retry_entity = None;
    for payload in invalid_payloads {
        let entity = acacia_entity_create();
        let entity_id = acacia_core::Entity::from(entity);
        let mut pending = PendingScriptFields::default();
        pending.insert_authored("TestScript".to_string(), payload);
        world.add_component(entity_id, pending);

        assert_eq!(
            acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
            StatusCode::InvalidArgument
        );
        assert!(!world
            .resource::<ManagedScriptStore>()
            .contains(entity_id, tid));
        retry_entity = Some((entity, entity_id));
    }

    let (entity, entity_id) = retry_entity.expect("invalid fixture entity");
    world
        .get_component_mut::<PendingScriptFields>(entity_id)
        .expect("pending fields retained after failed attach")
        .insert_authored("TestScript".to_string(), b"count = 7\n".to_vec());
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    let blob: [u8; 4] = script_fixed_fields(&world, entity_id, TYPE_ID)
        .try_into()
        .unwrap();
    assert_eq!(i32::from_le_bytes(blob), 7);

    clear_world_ptr();
}

#[test]
fn alias_ambiguity_fails_attach_before_fixed_dynamic_or_slot_mutation() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);
    let label_field = DynamicFieldEntry {
        kind: DynamicFieldKind::Scalar,
        element_tag: 0,
        key_tag: 0,
        value_tag: DYNAMIC_TAG_STRING,
        name: "New.Label".into(),
        aliases: vec!["Old.Label".into()],
        element_layout: vec![],
        key_layout: vec![],
        value_layout: vec![],
    };
    let mut default_label = 7i32.to_le_bytes().to_vec();
    default_label.extend_from_slice(b"Default");
    world.insert_resource(FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: TYPE_ID.0,
            layout_fingerprint: 0,
            type_aliases: vec![],
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                type_tag: 1,
                ecs_offset: 0,
                name: "New.Count".into(),
                aliases: vec!["Old.Count".into()],
            }],
            dynamic_fields: vec![label_field.clone()],
            default_blob: 42i32.to_le_bytes().to_vec(),
            dynamic_defaults: vec![DynamicFieldDefault {
                name: "New.Label".into(),
                bytes: default_label,
            }],
        })
        .expect("seal canonical v7 field-map fixture"),
    ]));
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    PendingScriptFields::register(&mut world);

    let entity = acacia_entity_create();
    let entity_id = acacia_core::Entity::from(entity);
    let mut pending = PendingScriptFields::default();
    pending.insert_authored(
        "TestScript".into(),
        b"\"Old.Count\" = 7\n\"New.Label\" = \"one\"\n\"Old.Label\" = \"one\"\n".to_vec(),
    );
    world.add_component(entity_id, pending);

    let tid = ScriptTypeId::from(TYPE_ID);
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::InvalidArgument
    );
    assert!(!world
        .resource::<ManagedScriptStore>()
        .contains(entity_id, tid));

    world
        .get_component_mut::<PendingScriptFields>(entity_id)
        .unwrap()
        .insert_authored(
            "TestScript".into(),
            b"\"Old.Count\" = 7\n\"Old.Label\" = \"renamed\"\n".to_vec(),
        );
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    let blob: [u8; 4] = script_fixed_fields(&world, entity_id, TYPE_ID)
        .try_into()
        .unwrap();
    assert_eq!(i32::from_le_bytes(blob), 7);
    let stored = world
        .resource::<ManagedScriptStore>()
        .dynamic_fields(entity_id)
        .unwrap()
        .get(TYPE_ID.0, "New.Label")
        .unwrap();
    assert_eq!(
        dynamic_binary_to_toml(&stored.bytes, &label_field),
        Some(toml::Value::String("renamed".into()))
    );

    clear_world_ptr();
}

#[test]
fn attach_rejects_registered_blob_without_field_map_entry() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    assert_eq!(
        register_field_blob_layout(&mut world, ScriptTypeId::from(TYPE_ID), 4, 4),
        StatusCode::Ok
    );

    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::InternalError
    );
    assert!(!world.resource::<ManagedScriptStore>().contains(
        acacia_core::Entity::from(entity),
        ScriptTypeId::from(TYPE_ID)
    ));

    clear_world_ptr();
}

#[test]
fn attach_rejects_field_map_default_blob_layout_mismatch() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);
    world.insert_resource(FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: TYPE_ID.0,
            layout_fingerprint: 0,
            type_aliases: vec![],
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                type_tag: 0,
                ecs_offset: 0,
                name: "speed".to_string(),
                aliases: vec![],
            }],
            dynamic_fields: Vec::new(),
            default_blob: Vec::new(),
            dynamic_defaults: Vec::new(),
        })
        .expect("seal canonical v7 field-map fixture"),
    ]));
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::InternalError
    );
    assert!(!world.resource::<ManagedScriptStore>().contains(
        acacia_core::Entity::from(entity),
        ScriptTypeId::from(TYPE_ID)
    ));
    clear_world_ptr();
}

#[test]
fn attach_seeds_dynamic_defaults_with_null_distinct_from_empty() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    AWAKE_HOOK.with(|hook| hook.set(Some(mock_awake_reads_dynamic_label)));
    set_world_ptr(&mut world as *mut World);

    let string_field = |name: &str| DynamicFieldEntry {
        kind: DynamicFieldKind::Scalar,
        element_tag: 0,
        key_tag: 0,
        value_tag: DYNAMIC_TAG_STRING,
        name: name.to_string(),
        aliases: vec![],
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    let list_field = |name: &str| DynamicFieldEntry {
        kind: DynamicFieldKind::List,
        element_tag: DYNAMIC_TAG_I32,
        key_tag: 0,
        value_tag: 0,
        name: name.to_string(),
        aliases: vec![],
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    let dynamic_fields = vec![
        string_field("Label"),
        string_field("OptionalLabel"),
        list_field("Scores"),
        list_field("OptionalScores"),
    ];
    let mut scores = 2i32.to_le_bytes().to_vec();
    scores.extend_from_slice(&3i32.to_le_bytes());
    scores.extend_from_slice(&5i32.to_le_bytes());
    world.insert_resource(FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: TYPE_ID.0,
            layout_fingerprint: 0,
            type_aliases: vec![],
            blob_size: 0,
            blob_alignment: 1,
            fields: Vec::new(),
            dynamic_fields: dynamic_fields.clone(),
            default_blob: Vec::new(),
            dynamic_defaults: vec![
                DynamicFieldDefault {
                    name: "Label".to_string(),
                    bytes: 0i32.to_le_bytes().to_vec(),
                },
                DynamicFieldDefault {
                    name: "OptionalLabel".to_string(),
                    bytes: (-1i32).to_le_bytes().to_vec(),
                },
                DynamicFieldDefault {
                    name: "Scores".to_string(),
                    bytes: scores,
                },
                DynamicFieldDefault {
                    name: "OptionalScores".to_string(),
                    bytes: (-1i32).to_le_bytes().to_vec(),
                },
            ],
        })
        .expect("seal canonical v7 field-map fixture"),
    ]));
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let entity = acacia_entity_create();
    let mut pending = PendingScriptFields::default();
    pending
        .scripts
        .insert("TestScript".to_string(), b"Label = \"Override\"\n".to_vec());
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    world.add_component(acacia_core::Entity::from(entity), pending);
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );

    let (awake_encoding, awake_label) = AWAKE_DYNAMIC_FIELD
        .with(|cell| cell.borrow().clone())
        .expect("authored dynamic storage must be installed before Awake");
    assert_eq!(awake_encoding, DynamicFieldEncoding::Binary as u8);
    assert_eq!(
        dynamic_binary_to_toml(&awake_label, &dynamic_fields[0]),
        Some(toml::Value::String("Override".to_string()))
    );

    let fields = script_dynamic_fields(&world, acacia_core::Entity::from(entity));
    let read = |name: &str| {
        fields
            .get(TYPE_ID.0, name)
            .expect("declaration default seeded")
            .bytes
            .clone()
    };
    assert_eq!(
        dynamic_binary_to_toml(&read("Label"), &dynamic_fields[0]),
        Some(toml::Value::String("Override".to_string()))
    );
    assert_eq!(read("OptionalLabel"), (-1i32).to_le_bytes());
    assert_eq!(
        dynamic_binary_to_toml(&read("Scores"), &dynamic_fields[2]),
        Some(toml::Value::Array(vec![
            toml::Value::Integer(3),
            toml::Value::Integer(5),
        ]))
    );
    assert_eq!(read("OptionalScores"), (-1i32).to_le_bytes());

    clear_world_ptr();
}

#[test]
fn attach_seeds_fixed_default_without_seeding_absent_dynamic_defaults() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    world.insert_resource(FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: TYPE_ID.0,
            layout_fingerprint: 0,
            type_aliases: vec![],
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                type_tag: 0,
                ecs_offset: 0,
                name: "speed".to_string(),
                aliases: vec![],
            }],
            dynamic_fields: vec![
                DynamicFieldEntry {
                    kind: DynamicFieldKind::Dictionary,
                    element_tag: 0,
                    key_tag: DYNAMIC_TAG_STRING,
                    value_tag: DYNAMIC_TAG_I32,
                    name: "Lookup".to_string(),
                    aliases: vec![],
                    element_layout: Vec::new(),
                    key_layout: Vec::new(),
                    value_layout: Vec::new(),
                },
                DynamicFieldEntry {
                    kind: DynamicFieldKind::Scalar,
                    element_tag: 0,
                    key_tag: 0,
                    value_tag: DYNAMIC_TAG_CHAR,
                    name: "Letter".to_string(),
                    aliases: vec![],
                    element_layout: Vec::new(),
                    key_layout: Vec::new(),
                    value_layout: Vec::new(),
                },
            ],
            default_blob: 12.5f32.to_le_bytes().to_vec(),
            dynamic_defaults: Vec::new(),
        })
        .expect("seal canonical v7 field-map fixture"),
    ]));
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    let blob: [u8; 4] = script_fixed_fields(&world, acacia_core::Entity::from(entity), TYPE_ID)
        .try_into()
        .unwrap();
    assert_eq!(f32::from_le_bytes(blob), 12.5);

    let dynamic = script_dynamic_fields(&world, acacia_core::Entity::from(entity));
    assert!(
        dynamic.get(TYPE_ID.0, "Lookup").is_none(),
        "un-authored dictionary remains absent from native dynamic storage"
    );
    assert!(
        dynamic.get(TYPE_ID.0, "Letter").is_none(),
        "un-authored scalar remains absent from native dynamic storage"
    );

    clear_world_ptr();
}

#[test]
fn set_enabled_false_fires_on_disable() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let entity = acacia_entity_create();
    acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    reset_lifecycle_counts();

    let identity = script_attachment_identity(&world, entity, TYPE_ID);
    let status = acacia_script_set_enabled(entity, TYPE_ID, identity, FfiBool::FALSE);
    assert_eq!(status, StatusCode::Ok);

    assert_eq!(
        DISABLE_COUNT.with(|c| c.get()),
        1,
        "on_disable must fire on enabled->disabled"
    );
    assert_eq!(
        ENABLE_COUNT.with(|c| c.get()),
        0,
        "on_enable must not fire on enabled->disabled"
    );

    clear_world_ptr();
}

#[test]
fn phase_callback_defers_script_originated_lifecycle_controls() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    reset_lifecycle_counts();
    PHASE_HOOK.with(|hook| hook.set(Some(mock_phase_disables_script)));

    assert!(acacia_scripting_core::managed_dispatch::dispatch_phase(
        &mut world,
        ScriptDispatchPhase::Update,
        0.016,
        &[DispatchPhaseEntry {
            gc_handle: GC_HANDLE.0,
            entity_bits: entity.0,
            script_type_id: TYPE_ID.0,
            flags: PHASE_ENTRY_FLAG_INVOKE,
        }],
    ));

    assert_eq!(DISABLE_COUNT.with(Cell::get), 1);
    let entry = script_entry(&world, acacia_core::Entity::from(entity), TYPE_ID);
    assert!(!entry.slot().is_enabled());
    assert!(!entry.is_lifecycle_active());
    assert_eq!(
        BIND_ATTACHMENTS.with(|entries| entries.borrow().last().copied()),
        Some(DispatchAttachmentEntry {
            gc_handle: GC_HANDLE.0,
            entity_bits: entity.0,
            script_type_id: TYPE_ID.0,
            attachment_identity: entry.attachment_identity(),
            enabled: 0,
        })
    );

    clear_world_ptr();
}

#[test]
fn set_enabled_true_fires_on_enable() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let entity = acacia_entity_create();
    acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    let identity = script_attachment_identity(&world, entity, TYPE_ID);
    acacia_script_set_enabled(entity, TYPE_ID, identity, FfiBool::FALSE);
    reset_lifecycle_counts();

    let status = acacia_script_set_enabled(entity, TYPE_ID, identity, FfiBool::TRUE);
    assert_eq!(status, StatusCode::Ok);

    assert_eq!(
        ENABLE_COUNT.with(|c| c.get()),
        1,
        "on_enable must fire on disabled->enabled"
    );
    assert_eq!(
        DISABLE_COUNT.with(|c| c.get()),
        0,
        "on_disable must not fire on disabled->enabled"
    );

    clear_world_ptr();
}

#[test]
fn lifecycle_state_controls_do_not_depend_on_callback_mask() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(register_type_with_callback_mask(TYPE_ID, 0), StatusCode::Ok);
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    let identity = script_attachment_identity(&world, entity, TYPE_ID);
    assert_eq!(ENABLE_COUNT.with(Cell::get), 1);

    assert_eq!(
        acacia_script_set_enabled(entity, TYPE_ID, identity, FfiBool::FALSE),
        StatusCode::Ok
    );
    assert_eq!(DISABLE_COUNT.with(Cell::get), 1);

    assert_eq!(
        acacia_script_set_enabled(entity, TYPE_ID, identity, FfiBool::TRUE),
        StatusCode::Ok
    );
    assert_eq!(ENABLE_COUNT.with(Cell::get), 2);

    assert_eq!(acacia_script_detach(entity, TYPE_ID), StatusCode::Ok);
    assert_eq!(DISABLE_COUNT.with(Cell::get), 2);
    assert_eq!(DESTROY_COUNT.with(Cell::get), 1);

    clear_world_ptr();
}

#[test]
fn attach_to_inactive_entity_defers_on_enable() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let entity = acacia_entity_create();
    world.set_active(acacia_core::Entity::from(entity), false);
    let status = acacia_script_attach(entity, TYPE_ID, GC_HANDLE);

    assert_eq!(status, StatusCode::Ok);
    assert_eq!(AWAKE_COUNT.with(Cell::get), 1);
    assert_eq!(ENABLE_COUNT.with(Cell::get), 0);
    let entry = script_entry(&world, acacia_core::Entity::from(entity), TYPE_ID);
    assert!(entry.slot().is_enabled());
    assert!(!entry.is_lifecycle_active());

    clear_world_ptr();
}

#[test]
fn authored_enable_while_hierarchy_inactive_defers_on_enable() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    let identity = script_attachment_identity(&world, entity, TYPE_ID);
    assert_eq!(
        acacia_script_set_enabled(entity, TYPE_ID, identity, FfiBool::FALSE),
        StatusCode::Ok
    );
    world.set_active(acacia_core::Entity::from(entity), false);
    reset_lifecycle_counts();

    assert_eq!(
        acacia_script_set_enabled(entity, TYPE_ID, identity, FfiBool::TRUE),
        StatusCode::Ok
    );
    assert_eq!(ENABLE_COUNT.with(Cell::get), 0);
    let entry = script_entry(&world, acacia_core::Entity::from(entity), TYPE_ID);
    assert!(entry.slot().is_enabled());
    assert!(!entry.is_lifecycle_active());

    clear_world_ptr();
}

#[test]
fn set_enabled_same_state_no_callback() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let entity = acacia_entity_create();
    acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    reset_lifecycle_counts();

    let identity = script_attachment_identity(&world, entity, TYPE_ID);
    let status = acacia_script_set_enabled(entity, TYPE_ID, identity, FfiBool::TRUE);
    assert_eq!(status, StatusCode::Ok);

    assert_eq!(
        ENABLE_COUNT.with(|c| c.get()),
        0,
        "on_enable must not fire when already enabled"
    );
    assert_eq!(
        DISABLE_COUNT.with(|c| c.get()),
        0,
        "on_disable must not fire when already enabled"
    );

    clear_world_ptr();
}

#[test]
fn detach_fires_on_disable_then_on_destroy() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let entity = acacia_entity_create();
    acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    reset_lifecycle_counts();

    let status = acacia_script_detach(entity, TYPE_ID);
    assert_eq!(status, StatusCode::Ok);

    assert_eq!(
        DISABLE_COUNT.with(|c| c.get()),
        1,
        "on_disable must fire on detach of enabled script"
    );
    assert_eq!(
        DESTROY_COUNT.with(|c| c.get()),
        1,
        "on_destroy must fire on detach"
    );

    clear_world_ptr();
}

#[test]
fn detach_disabled_only_fires_on_destroy() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let entity = acacia_entity_create();
    acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    let identity = script_attachment_identity(&world, entity, TYPE_ID);
    acacia_script_set_enabled(entity, TYPE_ID, identity, FfiBool::FALSE);
    reset_lifecycle_counts();

    let status = acacia_script_detach(entity, TYPE_ID);
    assert_eq!(status, StatusCode::Ok);

    assert_eq!(
        DISABLE_COUNT.with(|c| c.get()),
        0,
        "on_disable must not fire on detach of disabled script"
    );
    assert_eq!(
        DESTROY_COUNT.with(|c| c.get()),
        1,
        "on_destroy must fire on detach regardless of enabled state"
    );

    clear_world_ptr();
}

#[test]
fn callback_free_detach_synchronizes_disable_before_release_destroy() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(
        register_type_with_callback_mask(TYPE_ID, CallbackMask::NONE.0),
        StatusCode::Ok
    );
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    reset_lifecycle_counts();

    assert_eq!(acacia_script_detach(entity, TYPE_ID), StatusCode::Ok);
    assert_eq!(DISABLE_COUNT.with(Cell::get), 1);
    assert_eq!(DESTROY_COUNT.with(Cell::get), 1);

    clear_world_ptr();
}

#[test]
fn detach_uses_stored_disable_mask_when_type_registration_is_absent() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    world.insert_resource(ScriptTypeMap::new());
    reset_lifecycle_counts();

    assert_eq!(acacia_script_detach(entity, TYPE_ID), StatusCode::Ok);
    assert_eq!(DISABLE_COUNT.with(Cell::get), 1);
    assert_eq!(DESTROY_COUNT.with(Cell::get), 1);
    assert!(!world.resource::<ManagedScriptStore>().contains(
        acacia_core::Entity::from(entity),
        ScriptTypeId::from(TYPE_ID)
    ));

    clear_world_ptr();
}

#[test]
fn detach_uses_stored_disable_mask_when_type_map_is_absent() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    world.remove_resource::<ScriptTypeMap>();
    reset_lifecycle_counts();

    assert_eq!(acacia_script_detach(entity, TYPE_ID), StatusCode::Ok);
    assert_eq!(DISABLE_COUNT.with(Cell::get), 1);
    assert_eq!(DESTROY_COUNT.with(Cell::get), 1);
    assert!(!world.resource::<ManagedScriptStore>().contains(
        acacia_core::Entity::from(entity),
        ScriptTypeId::from(TYPE_ID)
    ));

    clear_world_ptr();
}

// --- Despawn teardown tests ---

#[test]
fn scriptless_despawn_notifies_managed_once() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    let entity = world.spawn();
    let entity_bits = FfiEntity::from(entity).0;

    assert!(world.despawn(entity));

    assert_eq!(destroyed_entities(), vec![entity_bits]);
    assert_eq!(DESTROY_COUNT.with(|count| count.get()), 0);
}

#[test]
fn despawn_without_destroy_callback_still_releases_script_and_notifies_managed_once() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(
        register_type_with_callback_mask(TYPE_ID, CallbackMask::CB_ON_DISABLE),
        StatusCode::Ok
    );
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    reset_lifecycle_counts();

    assert_eq!(acacia_entity_destroy(entity), StatusCode::Ok);

    assert_eq!(DESTROY_COUNT.with(|count| count.get()), 1);
    assert_eq!(destroyed_entities(), vec![entity.0]);
    clear_world_ptr();
}

#[test]
fn immediate_despawn_fires_script_teardown() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let entity = acacia_entity_create();
    acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    reset_lifecycle_counts();

    let status = acacia_entity_destroy(entity);
    assert_eq!(status, StatusCode::Ok);

    assert_eq!(
        DISABLE_COUNT.with(|c| c.get()),
        1,
        "on_disable must fire on immediate despawn of an enabled script"
    );
    assert_eq!(
        DESTROY_COUNT.with(|c| c.get()),
        1,
        "on_destroy must fire on immediate despawn"
    );
    assert!(!world.is_alive(acacia_core::Entity::from(entity)));
    assert_eq!(destroyed_entities(), vec![entity.0]);

    clear_world_ptr();
}

#[test]
fn deferred_despawn_fires_script_teardown_at_flush() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let entity = acacia_entity_create();
    acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    reset_lifecycle_counts();

    script_commands::enter_deferred();
    let status = acacia_entity_destroy(entity);
    script_commands::exit_deferred();
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(
        DESTROY_COUNT.with(|c| c.get()),
        0,
        "teardown must not fire until the command buffer is flushed"
    );

    // The flush runs post-dispatch with the world pointer cleared; teardown must
    // still fire because it operates on `&mut World` directly.
    clear_world_ptr();
    script_commands::flush_core_commands(&mut world);

    assert_eq!(
        DISABLE_COUNT.with(|c| c.get()),
        1,
        "on_disable must fire at flush for an enabled script"
    );
    assert_eq!(
        DESTROY_COUNT.with(|c| c.get()),
        1,
        "on_destroy must fire at flush for a deferred despawn"
    );
    assert!(!world.is_alive(acacia_core::Entity::from(entity)));
}

#[test]
fn node_destroy_fires_teardown_for_whole_subtree() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let parent = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let child = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    world.set_parent(child, parent);

    assert_eq!(
        acacia_script_attach(FfiEntity::from(parent), TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_script_attach(FfiEntity::from(child), TYPE_ID, FfiGCHandle(0xBEEF)),
        StatusCode::Ok
    );
    reset_lifecycle_counts();

    let status = acacia_node_destroy(FfiEntity::from(parent));
    assert_eq!(status, StatusCode::Ok);

    assert_eq!(
        DESTROY_COUNT.with(|c| c.get()),
        2,
        "on_destroy must fire for every script in the despawned subtree"
    );
    assert_eq!(
        DISABLE_COUNT.with(|c| c.get()),
        2,
        "on_disable must fire for every enabled script in the subtree"
    );
    assert!(!world.is_alive(parent), "parent must be despawned");
    assert!(!world.is_alive(child), "child must be despawned");
    let notifications = destroyed_entities();
    assert_eq!(notifications.len(), 2);
    assert!(notifications.contains(&FfiEntity::from(parent).0));
    assert!(notifications.contains(&FfiEntity::from(child).0));

    clear_world_ptr();
}

#[test]
fn despawn_after_detach_does_not_double_fire_teardown() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let entity = acacia_entity_create();
    acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    reset_lifecycle_counts();

    // Detach fires teardown once and removes the managed store entry.
    assert_eq!(acacia_script_detach(entity, TYPE_ID), StatusCode::Ok);
    assert_eq!(DESTROY_COUNT.with(|c| c.get()), 1);
    assert!(world.is_alive(acacia_core::Entity::from(entity)));

    // Despawning the now-scriptless (but still alive) entity must NOT fire
    // teardown a second time.
    assert_eq!(acacia_entity_destroy(entity), StatusCode::Ok);
    assert_eq!(
        DESTROY_COUNT.with(|c| c.get()),
        1,
        "despawn after detach must not double-fire on_destroy"
    );
    assert!(!world.is_alive(acacia_core::Entity::from(entity)));

    clear_world_ptr();
}

// --- Timer-delayed despawn teardown tests ---
//
// These exercise the path the per-site FFI teardown calls could never reach:
// `*_destroy_deferred(delay > 0)` enqueues into the ECS delayed-destroy list,
// which is drained by `World::tick_delayed_destroys` inside the schedule with no
// script dispatch context installed. Teardown must fire there via the despawn
// observer. The timer is driven with the world pointer cleared, matching the
// real schedule.

#[test]
fn timer_delayed_scriptless_destroy_notifies_managed_once() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    set_world_ptr(&mut world as *mut World);

    let entity = acacia_entity_create();
    assert_eq!(acacia_entity_destroy_deferred(entity, 1.0), StatusCode::Ok);
    assert!(destroyed_entities().is_empty());

    clear_world_ptr();
    world.tick_delayed_destroys(1.0);

    assert!(!world.is_alive(acacia_core::Entity::from(entity)));
    assert_eq!(destroyed_entities(), vec![entity.0]);
    assert_eq!(DESTROY_COUNT.with(|count| count.get()), 0);
}

#[test]
fn timer_delayed_entity_destroy_fires_teardown_once() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let entity = acacia_entity_create();
    acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    reset_lifecycle_counts();

    assert_eq!(acacia_entity_destroy_deferred(entity, 1.0), StatusCode::Ok);
    assert_eq!(
        DESTROY_COUNT.with(|c| c.get()),
        0,
        "scheduling a delayed destroy must not fire teardown yet"
    );
    assert!(world.is_alive(acacia_core::Entity::from(entity)));

    // Drive the timer as the schedule does: no world pointer installed.
    clear_world_ptr();
    world.tick_delayed_destroys(0.5);
    assert!(
        world.is_alive(acacia_core::Entity::from(entity)),
        "timer has not elapsed"
    );
    assert_eq!(DESTROY_COUNT.with(|c| c.get()), 0);

    world.tick_delayed_destroys(0.6);
    assert!(
        !world.is_alive(acacia_core::Entity::from(entity)),
        "timer elapsed -> entity despawned"
    );
    // Teardown found the still-attached managed entry, so it necessarily ran before
    // the entity's storage was removed.
    assert_eq!(
        DISABLE_COUNT.with(|c| c.get()),
        1,
        "on_disable must fire once on timer expiry"
    );
    assert_eq!(
        DESTROY_COUNT.with(|c| c.get()),
        1,
        "on_destroy must fire exactly once on timer expiry"
    );
    assert_eq!(destroyed_entities(), vec![entity.0]);
}

#[test]
fn timer_delayed_node_destroy_fires_teardown_once() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let node = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    assert_eq!(
        acacia_script_attach(FfiEntity::from(node), TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    reset_lifecycle_counts();

    assert_eq!(
        acacia_node_destroy_deferred(FfiEntity::from(node), 1.0),
        StatusCode::Ok
    );
    assert_eq!(DESTROY_COUNT.with(|c| c.get()), 0);
    assert!(world.is_alive(node));

    clear_world_ptr();
    world.tick_delayed_destroys(1.0);

    assert!(!world.is_alive(node), "timer elapsed -> node despawned");
    assert_eq!(
        DESTROY_COUNT.with(|c| c.get()),
        1,
        "on_destroy must fire exactly once on the timer path"
    );
    assert_eq!(DISABLE_COUNT.with(|c| c.get()), 1);
    assert_eq!(destroyed_entities(), vec![FfiEntity::from(node).0]);
}

#[test]
fn timer_delayed_node_destroy_fires_teardown_for_subtree() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let parent = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let child = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    world.set_parent(child, parent);
    assert_eq!(
        acacia_script_attach(FfiEntity::from(parent), TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_script_attach(FfiEntity::from(child), TYPE_ID, FfiGCHandle(0xBEEF)),
        StatusCode::Ok
    );
    reset_lifecycle_counts();

    // A delayed node destroy enqueues the whole current subtree; each node is
    // despawned individually by the tick and each fires the observer.
    assert_eq!(
        acacia_node_destroy_deferred(FfiEntity::from(parent), 1.0),
        StatusCode::Ok
    );
    clear_world_ptr();
    world.tick_delayed_destroys(1.0);

    assert!(!world.is_alive(parent), "parent despawned on timer");
    assert!(!world.is_alive(child), "child despawned on timer");
    assert_eq!(
        DESTROY_COUNT.with(|c| c.get()),
        2,
        "on_destroy must fire for every node in the delayed subtree"
    );
    assert_eq!(DISABLE_COUNT.with(|c| c.get()), 2);
    let notifications = destroyed_entities();
    assert_eq!(notifications.len(), 2);
    assert!(notifications.contains(&FfiEntity::from(parent).0));
    assert!(notifications.contains(&FfiEntity::from(child).0));
}

thread_local! {
    static TEARDOWN_VICTIM: Cell<Option<FfiEntity>> = const { Cell::new(None) };
    static REENTRANT_DESTROY_COUNT: Cell<u32> = const { Cell::new(0) };
    static TEARDOWN_LOOKUP_TARGET: Cell<Option<FfiEntity>> = const { Cell::new(None) };
    static TEARDOWN_LOOKUP_STATUS: Cell<Option<StatusCode>> = const { Cell::new(None) };
    static TEARDOWN_LOOKUP_HANDLES: RefCell<Option<Vec<u64>>> = const { RefCell::new(None) };
}

/// `on_destroy` mock that despawns another entity (a structural mutation from
/// inside teardown) exactly once, to exercise the deferred-and-flush rule.
fn mock_destroy_despawns_victim(_gc: u64, _e: u64) {
    REENTRANT_DESTROY_COUNT.with(|c| c.set(c.get() + 1));
    if let Some(victim) = TEARDOWN_VICTIM.with(|v| v.take()) {
        // Inside the observer's deferred window this is recorded as a command
        // and applied after the current teardown returns, so it cannot corrupt
        // the in-progress despawn's iteration.
        assert_eq!(
            acacia_entity_destroy(victim),
            StatusCode::Ok,
            "OnDestroy despawn of another entity must be accepted"
        );
    } else if let Some(target) = TEARDOWN_LOOKUP_TARGET.with(|value| value.take()) {
        let (status, handles) = collect_handles(target);
        TEARDOWN_LOOKUP_STATUS.with(|value| value.set(Some(status)));
        TEARDOWN_LOOKUP_HANDLES.with(|value| *value.borrow_mut() = Some(handles));
    }
}

fn mock_second_destroy_looks_up_entity(_gc: u64, _e: u64) {
    let count = REENTRANT_DESTROY_COUNT.with(|value| {
        let count = value.get() + 1;
        value.set(count);
        count
    });
    if count != 2 {
        return;
    }
    let target = TEARDOWN_LOOKUP_TARGET
        .with(|value| value.take())
        .expect("lookup target");
    let (status, handles) = collect_handles(target);
    TEARDOWN_LOOKUP_STATUS.with(|value| value.set(Some(status)));
    TEARDOWN_LOOKUP_HANDLES.with(|value| *value.borrow_mut() = Some(handles));
}

#[test]
fn timer_teardown_nested_destroy_cannot_lookup_destroyed_source() {
    reset_lifecycle_counts();
    REENTRANT_DESTROY_COUNT.with(|c| c.set(0));
    TEARDOWN_VICTIM.with(|v| v.set(None));
    TEARDOWN_LOOKUP_TARGET.with(|value| value.set(None));
    TEARDOWN_LOOKUP_STATUS.with(|value| value.set(None));
    TEARDOWN_LOOKUP_HANDLES.with(|value| *value.borrow_mut() = None);

    let mut world = setup_world_with_lifecycle();
    DESTROY_HOOK.with(|hook| hook.set(Some(mock_destroy_despawns_victim)));
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let a = acacia_entity_create();
    let b = acacia_entity_create();
    acacia_script_attach(a, TYPE_ID, GC_HANDLE);
    acacia_script_attach(b, TYPE_ID, FfiGCHandle(0xBEEF));
    assert!(world
        .get_resource::<crate::systems::ScriptDispatchIndex>()
        .is_none());

    // A's OnDestroy will despawn B.
    TEARDOWN_VICTIM.with(|v| v.set(Some(b)));
    TEARDOWN_LOOKUP_TARGET.with(|value| value.set(Some(a)));

    assert_eq!(acacia_entity_destroy_deferred(a, 1.0), StatusCode::Ok);

    clear_world_ptr();
    world.tick_delayed_destroys(1.0);

    assert!(
        !world.is_alive(acacia_core::Entity::from(a)),
        "A despawned on timer"
    );
    assert!(
        !world.is_alive(acacia_core::Entity::from(b)),
        "B despawned by A's OnDestroy (deferred, then flushed after teardown)"
    );
    assert_eq!(
        REENTRANT_DESTROY_COUNT.with(|c| c.get()),
        2,
        "teardown must fire for A and, without being skipped, for the entity A destroyed"
    );
    assert_eq!(
        TEARDOWN_LOOKUP_HANDLES.with(|value| value.borrow().clone()),
        Some(Vec::new()),
        "B's nested teardown must not observe A's retired managed handle"
    );
    assert_eq!(TEARDOWN_LOOKUP_STATUS.with(Cell::get), Some(StatusCode::Ok));
}

#[test]
fn later_destroy_callback_cannot_lookup_retiring_sibling_handle() {
    reset_lifecycle_counts();
    REENTRANT_DESTROY_COUNT.with(|value| value.set(0));
    TEARDOWN_LOOKUP_TARGET.with(|value| value.set(None));
    TEARDOWN_LOOKUP_STATUS.with(|value| value.set(None));
    TEARDOWN_LOOKUP_HANDLES.with(|value| *value.borrow_mut() = None);

    let mut world = setup_world_with_lifecycle();
    DESTROY_HOOK.with(|hook| hook.set(Some(mock_second_destroy_looks_up_entity)));
    set_world_ptr(&mut world as *mut World);

    const TYPE_A: FfiScriptTypeId = FfiScriptTypeId(52);
    const TYPE_B: FfiScriptTypeId = FfiScriptTypeId(53);
    assert_eq!(register_named_type(TYPE_A, "RetiringA"), StatusCode::Ok);
    assert_eq!(register_named_type(TYPE_B, "RetiringB"), StatusCode::Ok);
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_A, FfiGCHandle(0xA11CE)),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_script_attach(entity, TYPE_B, FfiGCHandle(0xB0B)),
        StatusCode::Ok
    );
    assert!(world
        .get_resource::<crate::systems::ScriptDispatchIndex>()
        .is_none());
    TEARDOWN_LOOKUP_TARGET.with(|value| value.set(Some(entity)));

    assert_eq!(acacia_entity_destroy_deferred(entity, 1.0), StatusCode::Ok);
    clear_world_ptr();
    world.tick_delayed_destroys(1.0);
    assert_eq!(REENTRANT_DESTROY_COUNT.with(|value| value.get()), 2);
    assert_eq!(TEARDOWN_LOOKUP_STATUS.with(Cell::get), Some(StatusCode::Ok));
    assert_eq!(
        TEARDOWN_LOOKUP_HANDLES.with(|value| value.borrow().clone()),
        Some(Vec::new())
    );
}

#[test]
fn reentrant_same_entity_destroy_notifies_managed_once() {
    reset_lifecycle_counts();
    REENTRANT_DESTROY_COUNT.with(|count| count.set(0));
    TEARDOWN_VICTIM.with(|victim| victim.set(None));
    TEARDOWN_LOOKUP_TARGET.with(|value| value.set(None));
    TEARDOWN_LOOKUP_STATUS.with(|value| value.set(None));
    TEARDOWN_LOOKUP_HANDLES.with(|value| *value.borrow_mut() = None);

    let mut world = setup_world_with_lifecycle();
    DESTROY_HOOK.with(|hook| hook.set(Some(mock_destroy_despawns_victim)));
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let entity = acacia_entity_create();
    acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    reset_lifecycle_counts();
    TEARDOWN_VICTIM.with(|victim| victim.set(Some(entity)));

    assert_eq!(acacia_entity_destroy_deferred(entity, 1.0), StatusCode::Ok);
    clear_world_ptr();
    world.tick_delayed_destroys(1.0);

    assert_eq!(REENTRANT_DESTROY_COUNT.with(|count| count.get()), 1);
    assert_eq!(destroyed_entities(), vec![entity.0]);
    assert!(!world.is_alive(acacia_core::Entity::from(entity)));
}

// --- Entity clone re-shelling tests ---

/// A field map with a single fixed `speed: f32` field for the test script.
fn speed_field_map() -> FieldMapResource {
    speed_field_map_with_aliases(Vec::new())
}

fn speed_field_map_with_aliases(type_aliases: Vec<u64>) -> FieldMapResource {
    FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: TYPE_ID.0,
            layout_fingerprint: 0,
            type_aliases,
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                type_tag: 0,
                ecs_offset: 0,
                name: "speed".to_string(),
                aliases: vec![],
            }],
            dynamic_fields: Vec::new(),
            default_blob: 12.5f32.to_le_bytes().to_vec(),
            dynamic_defaults: Vec::new(),
        })
        .expect("seal canonical v7 field-map fixture"),
    ])
}

/// Attach a `TestScript` with the given `speed` to a fresh entity and return it.
fn attach_scripted_entity(world: &mut World, gc: FfiGCHandle, speed: &str) -> FfiEntity {
    let entity = acacia_entity_create();
    let mut pending = PendingScriptFields::default();
    pending.scripts.insert(
        "TestScript".to_string(),
        format!("speed = {speed}\n").into_bytes(),
    );
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    world.add_component(acacia_core::Entity::from(entity), pending);
    assert_eq!(acacia_script_attach(entity, TYPE_ID, gc), StatusCode::Ok);
    world.remove_component::<PendingScriptFields>(acacia_core::Entity::from(entity));
    entity
}

fn slot_gc_handle(world: &World, entity: acacia_core::Entity) -> u64 {
    script_entry(world, entity, TYPE_ID).slot().gc_handle
}

#[test]
fn clone_neutralizes_slot_and_stages_pending_fields() {
    let mut world = setup_world_with_lifecycle();
    world.insert_resource(speed_field_map());
    set_world_ptr(&mut world as *mut World);
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let source = attach_scripted_entity(&mut world, GC_HANDLE, "3.5");

    let clone = world
        .clone_entity_recursive(acacia_core::Entity::from(source), None, None)
        .expect("clone succeeds");

    // Source keeps its own live managed handle.
    assert_eq!(
        slot_gc_handle(&world, acacia_core::Entity::from(source)),
        GC_HANDLE.0,
        "source retains its managed instance"
    );

    assert_eq!(slot_gc_handle(&world, clone), 0);

    // Instead it carries a pending-attach entry holding the exact field bytes, so
    // the runtime attach pass will give it a fresh managed shell with equal data.
    let pending = world
        .get_component::<PendingScriptFields>(clone)
        .expect("clone staged for a fresh managed shell");
    let blob = pending
        .scripts
        .get("TestScript")
        .expect("pending entry for the cloned script");
    assert_eq!(blob.len(), 4, "raw fixed-field blob is staged verbatim");
    assert_eq!(f32::from_le_bytes(blob[..].try_into().unwrap()), 3.5);

    assert_eq!(
        acacia_script_attach(FfiEntity::from(clone), TYPE_ID, FfiGCHandle(0xCAFE)),
        StatusCode::Ok
    );
    let attached_blob: [u8; 4] = script_fixed_fields(&world, clone, TYPE_ID)
        .try_into()
        .unwrap();
    assert_eq!(
        f32::from_le_bytes(attached_blob),
        3.5,
        "reattaching a clone preserves its exact blob instead of reapplying defaults"
    );

    clear_world_ptr();
}

#[test]
fn despawning_clone_source_tears_down_source_only() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    world.insert_resource(speed_field_map());
    set_world_ptr(&mut world as *mut World);
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let source = attach_scripted_entity(&mut world, GC_HANDLE, "1.0");
    let clone = world
        .clone_entity_recursive(acacia_core::Entity::from(source), None, None)
        .expect("clone succeeds");
    reset_lifecycle_counts();

    // Despawning the source tears down ONLY the source's live instance; the clone
    // shares no managed handle, so it is untouched and stays alive.
    assert_eq!(acacia_entity_destroy(source), StatusCode::Ok);
    assert_eq!(
        DESTROY_COUNT.with(|c| c.get()),
        1,
        "teardown fires once, for the source's live instance only"
    );
    assert!(world.is_alive(clone), "clone survives source despawn");
    assert!(
        world.get_component::<PendingScriptFields>(clone).is_some(),
        "clone still awaits its fresh managed shell"
    );

    // Despawning the clone fires no further teardown: it never held a live handle,
    // so there is nothing to double-free.
    assert!(world.despawn(clone));
    assert_eq!(
        DESTROY_COUNT.with(|c| c.get()),
        1,
        "clone holds no managed handle -- no second OnDestroy"
    );

    clear_world_ptr();
}

#[test]
fn clone_field_values_are_independent_of_later_source_mutation() {
    let mut world = setup_world_with_lifecycle();
    world.insert_resource(speed_field_map());
    set_world_ptr(&mut world as *mut World);
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let source = attach_scripted_entity(&mut world, GC_HANDLE, "3.5");

    let clone = world
        .clone_entity_recursive(acacia_core::Entity::from(source), None, None)
        .expect("clone succeeds");

    world
        .resource_mut::<ManagedScriptStore>()
        .get_mut(
            acacia_core::Entity::from(source),
            ScriptTypeId::from(TYPE_ID),
        )
        .expect("source managed script")
        .fixed_fields_mut()
        .copy_from_slice(&9.0f32.to_le_bytes());

    // The clone's staged fields captured the value at clone time and are unaffected.
    let pending = world
        .get_component::<PendingScriptFields>(clone)
        .expect("clone staged");
    let blob = pending.scripts.get("TestScript").expect("pending entry");
    assert_eq!(
        f32::from_le_bytes(blob[..].try_into().unwrap()),
        3.5,
        "clone field data is an independent snapshot, not aliased to the source"
    );

    clear_world_ptr();
}

#[test]
fn disabled_script_clone_replaces_colliding_pending_and_preserves_unrelated() {
    let canonical_name = "Game.TestScript";
    let historical_name = "Legacy.Gameplay.TestScript";
    let mut world = setup_world_with_lifecycle();
    world.insert_resource(speed_field_map_with_aliases(vec![
        xxhash_rust::xxh64::xxh64(historical_name.as_bytes(), 0),
    ]));
    set_world_ptr(&mut world as *mut World);
    PendingScriptFields::register(&mut world);
    assert_eq!(
        register_type_with_metadata(TYPE_ID, canonical_name, TEST_LAYOUT_FINGERPRINT),
        StatusCode::Ok
    );

    let source = attach_scripted_entity(&mut world, GC_HANDLE, "2.0");
    assert_eq!(
        acacia_script_set_enabled(
            source,
            TYPE_ID,
            script_attachment_identity(&world, source, TYPE_ID),
            FfiBool::FALSE,
        ),
        StatusCode::Ok
    );
    let source_entity = acacia_core::Entity::from(source);
    let mut lingering = PendingScriptFields::default();
    lingering.insert_materialized(canonical_name.to_string(), 0.5f32.to_le_bytes().to_vec());
    lingering.insert_materialized("TestScript".to_string(), 1.0f32.to_le_bytes().to_vec());
    lingering.insert_authored(historical_name.to_string(), b"speed = 1.5\n".to_vec());
    lingering.insert_authored("OtherScript".to_string(), b"hp = 10\n".to_vec());
    world.add_component(source_entity, lingering);

    let clone = world
        .clone_entity_recursive(source_entity, None, None)
        .expect("clone succeeds");

    let cloned_entry = world
        .resource::<ManagedScriptStore>()
        .get(clone, ScriptTypeId::from(TYPE_ID))
        .expect("disabled clone keeps neutralized storage");
    assert_eq!(cloned_entry.slot().gc_handle, 0);
    assert!(!cloned_entry.slot().is_enabled());
    assert_eq!(cloned_entry.fixed_fields(), 2.0f32.to_le_bytes());
    let clone_pending = world
        .get_component::<PendingScriptFields>(clone)
        .expect("clone retains its reshell intent and unrelated pending script");
    assert_eq!(
        clone_pending.scripts.get("OtherScript").map(Vec::as_slice),
        Some(b"hp = 10\n".as_slice())
    );
    assert_eq!(
        clone_pending.scripts.get(canonical_name).map(Vec::as_slice),
        Some(2.0f32.to_le_bytes().as_slice())
    );
    assert_eq!(clone_pending.is_enabled(canonical_name), Some(false));
    assert!(!clone_pending.scripts.contains_key("TestScript"));
    assert!(!clone_pending.scripts.contains_key(historical_name));

    assert!(world
        .resource::<ManagedScriptStore>()
        .contains(source_entity, ScriptTypeId::from(TYPE_ID)));
    let source_pending = world
        .get_component::<PendingScriptFields>(source_entity)
        .expect("source pending scripts remain unchanged");
    assert!(source_pending.scripts.contains_key(canonical_name));
    assert!(source_pending.scripts.contains_key("TestScript"));
    assert!(source_pending.scripts.contains_key(historical_name));
    assert!(source_pending.scripts.contains_key("OtherScript"));

    clear_world_ptr();
}

#[test]
fn clone_during_registration_gap_preserves_store_state_and_pending_alias() {
    let historical_name = "Legacy.Gameplay.TestScript";
    let mut world = setup_world_with_lifecycle();
    world.insert_resource(speed_field_map_with_aliases(vec![
        xxhash_rust::xxh64::xxh64(historical_name.as_bytes(), 0),
    ]));
    PendingScriptFields::register(&mut world);
    set_world_ptr(&mut world as *mut World);
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let source = attach_scripted_entity(&mut world, GC_HANDLE, "3.5");
    let source_entity = acacia_core::Entity::from(source);
    world
        .resource_mut::<ManagedScriptStore>()
        .dynamic_fields_mut(source_entity)
        .expect("source dynamic storage")
        .set(
            TYPE_ID.0,
            "label".to_string(),
            acacia_scripting_core::DynamicFieldValue::binary(b"source-label".to_vec()),
        );
    let mut pending = PendingScriptFields::default();
    pending.insert_authored(historical_name.to_string(), b"speed = 1.0\n".to_vec());
    pending.insert_authored("Other.Script".to_string(), b"value = 7\n".to_vec());
    world.add_component(source_entity, pending);
    world.remove_resource::<ScriptTypeMap>();

    let clone = world
        .clone_entity_recursive(source_entity, None, None)
        .expect("clone succeeds during the registration gap");

    let store = world.resource::<ManagedScriptStore>();
    assert!(store.contains(source_entity, ScriptTypeId::from(TYPE_ID)));
    let cloned_entry = store
        .get(clone, ScriptTypeId::from(TYPE_ID))
        .expect("clone keeps neutralized managed storage");
    assert_eq!(cloned_entry.slot().gc_handle, 0);
    assert_eq!(cloned_entry.fixed_fields(), 3.5f32.to_le_bytes());
    assert_eq!(
        store
            .dynamic_fields(clone)
            .and_then(|fields| fields.get(TYPE_ID.0, "label"))
            .map(|value| value.bytes.as_slice()),
        Some(b"source-label".as_slice())
    );
    let clone_pending = world
        .get_component::<PendingScriptFields>(clone)
        .expect("pending aliases survive the registration gap");
    assert_eq!(
        clone_pending
            .scripts
            .get(historical_name)
            .map(Vec::as_slice),
        Some(b"speed = 1.0\n".as_slice())
    );
    assert_eq!(
        clone_pending.scripts.get("Other.Script").map(Vec::as_slice),
        Some(b"value = 7\n".as_slice())
    );

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    assert_eq!(
        acacia_script_attach(FfiEntity::from(clone), TYPE_ID, FfiGCHandle(0xcafe)),
        StatusCode::Ok
    );
    let adopted = script_entry(&world, clone, TYPE_ID);
    assert_eq!(adopted.slot().gc_handle, 0xcafe);
    assert_eq!(adopted.fixed_fields(), 3.5f32.to_le_bytes());
    assert_eq!(
        world
            .resource::<ManagedScriptStore>()
            .dynamic_fields(clone)
            .and_then(|fields| fields.get(TYPE_ID.0, "label"))
            .map(|value| value.bytes.as_slice()),
        Some(b"source-label".as_slice())
    );

    clear_world_ptr();
}

#[test]
fn clone_with_missing_script_type_map_preserves_neutralized_storage() {
    let mut world = setup_world_with_lifecycle();
    world.insert_resource(ManagedScriptStore::new());
    PendingScriptFields::register(&mut world);
    let source = world.spawn();
    let removed_type_name = "MissingMap.Script";
    let script_type_id = ScriptTypeId(xxhash_rust::xxh64::xxh64(removed_type_name.as_bytes(), 0));
    world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            source,
            script_type_id,
            ManagedScriptEntry::new(
                ScriptSlot::new(
                    GCHandle(0xbeef),
                    FfiEntity::from(source).0,
                    CallbackMask::NONE,
                ),
                Vec::new(),
            ),
            0,
        )
        .unwrap();
    let mut pending = PendingScriptFields::default();
    pending.insert_materialized(removed_type_name.to_string(), Vec::new());
    pending.insert_authored("Other.Script".to_string(), b"value = 9\n".to_vec());
    world.add_component(source, pending);

    let clone = world
        .clone_entity_recursive(source, None, None)
        .expect("clone succeeds without script type metadata");

    let cloned_entry = world
        .resource::<ManagedScriptStore>()
        .get(clone, script_type_id)
        .expect("neutralized storage survives without a type map");
    assert_eq!(cloned_entry.slot().gc_handle, 0);
    let clone_pending = world
        .get_component::<PendingScriptFields>(clone)
        .expect("pending scripts survive without a type map");
    assert!(clone_pending.scripts.contains_key(removed_type_name));
    assert_eq!(
        clone_pending.scripts.get("Other.Script").map(Vec::as_slice),
        Some(b"value = 9\n".as_slice())
    );
}

#[test]
fn cloning_pending_script_fields_yields_independent_maps() {
    // A `PendingScriptFields` cloned during the spawn-to-first-attach window must
    // be a deep copy: the two entities' maps must own disjoint heap storage, or
    // dropping both double-frees the aliased `Vec<u8>` blobs. No script is
    // registered here, so the reshell observer is a no-op and this exercises the
    // clone glue alone.
    let mut world = setup_world();
    PendingScriptFields::register(&mut world);

    let source = world.spawn();
    let mut pending = PendingScriptFields::default();
    pending
        .scripts
        .insert("EnemyAI".to_string(), vec![0x42, 0x00, 0x80, 0xBF]);
    world.add_component(source, pending);

    let clone = world
        .clone_entity_recursive(source, None, None)
        .expect("clone succeeds");

    // Deterministic no-alias proof: the cloned blob must live at a *different*
    // address than the source's. A raw memcpy would share the same allocation
    // (identical pointer) and double-free on drop.
    let src_ptr = world
        .get_component::<PendingScriptFields>(source)
        .and_then(|p| p.scripts.get("EnemyAI"))
        .map(|b| b.as_ptr())
        .expect("source pending present");
    let clone_ptr = world
        .get_component::<PendingScriptFields>(clone)
        .and_then(|p| p.scripts.get("EnemyAI"))
        .map(|b| b.as_ptr())
        .expect("clone pending present");
    assert_ne!(
        src_ptr, clone_ptr,
        "cloned map must own an independent allocation, not alias the source"
    );

    // Consuming/mutating the clone's map leaves the source untouched.
    {
        let clone_pending = world
            .get_component_mut::<PendingScriptFields>(clone)
            .expect("clone pending present");
        clone_pending.scripts.clear();
        clone_pending
            .scripts
            .insert("Other".to_string(), vec![1, 2, 3]);
    }
    let src_pending = world
        .get_component::<PendingScriptFields>(source)
        .expect("source pending present");
    assert_eq!(
        src_pending.scripts.get("EnemyAI"),
        Some(&vec![0x42, 0x00, 0x80, 0xBF]),
        "source map is unchanged by clone mutation"
    );
    assert!(
        !src_pending.scripts.contains_key("Other"),
        "the clone's inserted key must not leak into the source"
    );

    // Both entities despawn without a double-free (independent allocations).
    assert!(world.despawn(clone));
    assert!(world.despawn(source));
}

#[test]
fn clone_merges_slot_reshell_into_existing_pending_fields() {
    // The source carries BOTH a live managed entry (TestScript) AND unconsumed
    // PendingScriptFields for a *different* script type -- the raw FFI attach
    // path does not consume pending. The clone must end up with both: the
    // slot-derived reshell entry AND the deep-cloned authored entry (union, no
    // side dropped).
    let mut world = setup_world_with_lifecycle();
    world.insert_resource(speed_field_map());
    set_world_ptr(&mut world as *mut World);
    // Claim the type id WITH clone glue up front so the lingering pending is
    // deep-cloned (attach_scripted_entity's plain registration is then a no-op
    // -- first registration for a type id fixes its clone glue).
    PendingScriptFields::register(&mut world);
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let source = attach_scripted_entity(&mut world, GC_HANDLE, "3.5");
    let source_entity = acacia_core::Entity::from(source);

    // Model the raw-attach window: a live slot PLUS lingering authored fields for
    // a second, unrelated script type.
    let mut lingering = PendingScriptFields::default();
    lingering
        .scripts
        .insert("OtherScript".to_string(), b"hp = 10\n".to_vec());
    world.add_component(source_entity, lingering);

    let clone = world
        .clone_entity_recursive(source_entity, None, None)
        .expect("clone succeeds");

    let clone_pending = world
        .get_component::<PendingScriptFields>(clone)
        .expect("clone staged for reattach");
    assert_eq!(
        clone_pending.scripts.len(),
        2,
        "both the slot reshell and the authored pending entry survive"
    );
    let test_blob = clone_pending
        .scripts
        .get("TestScript")
        .expect("slot reshell entry present");
    assert_eq!(
        f32::from_le_bytes(test_blob[..].try_into().unwrap()),
        3.5,
        "reshell carries the live slot's field blob"
    );
    assert_eq!(
        clone_pending.scripts.get("OtherScript").map(Vec::as_slice),
        Some(b"hp = 10\n".as_slice()),
        "authored pending entry is deep-copied onto the clone"
    );

    // Source is unaffected: its lingering authored entry is intact, and the
    // reshell entry belongs to the clone only.
    let source_pending = world
        .get_component::<PendingScriptFields>(source_entity)
        .expect("source still carries its authored fields");
    assert_eq!(source_pending.scripts.len(), 1);
    assert_eq!(
        source_pending.scripts.get("OtherScript").map(Vec::as_slice),
        Some(b"hp = 10\n".as_slice())
    );
    assert!(
        !source_pending.scripts.contains_key("TestScript"),
        "the reshell entry must not appear on the source"
    );

    clear_world_ptr();
}

#[test]
fn clone_reshell_wins_over_colliding_pending_entry() {
    // The source carries a live managed entry for TestScript AND a lingering
    // PendingScriptFields entry for the SAME script type. The clone must not end
    // up with two entries for one script (which would build two managed shells);
    // the slot-derived reshell wins on collision.
    let canonical_name = "Game.TestScript";
    let historical_name = "Legacy.Gameplay.TestScript";
    let mut world = setup_world_with_lifecycle();
    world.insert_resource(speed_field_map_with_aliases(vec![
        xxhash_rust::xxh64::xxh64(historical_name.as_bytes(), 0),
    ]));
    set_world_ptr(&mut world as *mut World);
    PendingScriptFields::register(&mut world);
    assert_eq!(
        register_type_with_metadata(TYPE_ID, canonical_name, TEST_LAYOUT_FINGERPRINT),
        StatusCode::Ok
    );

    let source = attach_scripted_entity(&mut world, GC_HANDLE, "3.5");
    let source_entity = acacia_core::Entity::from(source);

    // Lingering authored entry for the SAME type, with different bytes.
    let mut lingering = PendingScriptFields::default();
    lingering.insert_authored(canonical_name.to_string(), b"speed = 0.5\n".to_vec());
    lingering.insert_authored("TestScript".to_string(), b"speed = 1.0\n".to_vec());
    lingering.insert_authored(historical_name.to_string(), b"speed = 1.5\n".to_vec());
    world.add_component(source_entity, lingering);

    let clone = world
        .clone_entity_recursive(source_entity, None, None)
        .expect("clone succeeds");

    let clone_pending = world
        .get_component::<PendingScriptFields>(clone)
        .expect("clone staged");
    assert_eq!(
        clone_pending.scripts.len(),
        1,
        "one script type yields exactly one pending entry -- no duplicate shell"
    );
    let blob = clone_pending
        .scripts
        .get(canonical_name)
        .expect("reshell entry present");
    assert!(!clone_pending.scripts.contains_key("TestScript"));
    assert!(!clone_pending.scripts.contains_key(historical_name));
    // Slot-derived reshell wins: 4 raw fixed-field blob bytes (3.5), NOT the
    // authored TOML text.
    assert_eq!(blob.len(), 4, "slot reshell blob wins over authored TOML");
    assert_eq!(f32::from_le_bytes(blob[..].try_into().unwrap()), 3.5);

    clear_world_ptr();
}

#[test]
fn clone_deep_copies_dynamic_script_fields() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let label_field = DynamicFieldEntry {
        kind: DynamicFieldKind::Scalar,
        element_tag: 0,
        key_tag: 0,
        value_tag: DYNAMIC_TAG_STRING,
        name: "label".to_string(),
        aliases: vec![],
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    let mut label_default = 7i32.to_le_bytes().to_vec();
    label_default.extend_from_slice(b"Default");
    world.insert_resource(FieldMapResource::from_entries(vec![
        acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
            type_id: TYPE_ID.0,
            layout_fingerprint: 0,
            type_aliases: vec![],
            blob_size: 0,
            blob_alignment: 1,
            fields: Vec::new(),
            dynamic_fields: vec![label_field.clone()],
            default_blob: Vec::new(),
            dynamic_defaults: vec![DynamicFieldDefault {
                name: "label".to_string(),
                bytes: label_default,
            }],
        })
        .expect("seal canonical v7 field-map fixture"),
    ]));
    crate::systems::install_script_clone_observer(&mut world);
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let entity = acacia_entity_create();
    let mut pending = PendingScriptFields::default();
    pending
        .scripts
        .insert("TestScript".to_string(), b"label = \"Spawned\"\n".to_vec());
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    world.add_component(acacia_core::Entity::from(entity), pending);
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    // Model a fully-attached prototype: the runtime consumes PendingScriptFields
    // once the managed instance exists, so a real clone never aliases it.
    world.remove_component::<PendingScriptFields>(acacia_core::Entity::from(entity));

    let clone = world
        .clone_entity_recursive(acacia_core::Entity::from(entity), None, None)
        .expect("clone succeeds");

    let clone_value = world
        .resource::<ManagedScriptStore>()
        .dynamic_fields(clone)
        .and_then(|d| d.get(TYPE_ID.0, "label"))
        .expect("clone has its own dynamic field storage")
        .bytes
        .clone();
    assert_eq!(
        dynamic_binary_to_toml(&clone_value, &label_field),
        Some(toml::Value::String("Spawned".to_string()))
    );

    assert_eq!(
        acacia_script_attach(FfiEntity::from(clone), TYPE_ID, FfiGCHandle(0xCAFE)),
        StatusCode::Ok
    );
    let attached_clone_value = world
        .resource::<ManagedScriptStore>()
        .dynamic_fields(clone)
        .and_then(|fields| fields.get(TYPE_ID.0, "label"))
        .expect("clone keeps its dynamic value through reattach")
        .bytes
        .clone();
    assert_eq!(attached_clone_value, clone_value);

    world
        .resource_mut::<ManagedScriptStore>()
        .dynamic_fields_mut(acacia_core::Entity::from(entity))
        .expect("source dynamic fields")
        .remove_script(TYPE_ID.0);
    let clone_value_after = world
        .resource::<ManagedScriptStore>()
        .dynamic_fields(clone)
        .and_then(|d| d.get(TYPE_ID.0, "label"))
        .expect("clone dynamic field survives source mutation")
        .bytes
        .clone();
    assert_eq!(clone_value_after, clone_value);

    clear_world_ptr();
}

// --- Execution order tests ---

#[test]
fn set_execution_order_success() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let status = acacia_script_set_execution_order(TYPE_ID, -50);
    assert_eq!(status, StatusCode::Ok);

    let tid = acacia_scripting_core::script_host::ScriptTypeId::from(TYPE_ID);
    let order = world
        .get_resource::<ScriptTypeMap>()
        .map(|m| m.execution_order(tid))
        .unwrap_or(0);
    assert_eq!(order, -50);

    clear_world_ptr();
}

#[test]
fn set_execution_order_no_world_returns_internal_error() {
    clear_world_ptr();
    let status = acacia_script_set_execution_order(TYPE_ID, 10);
    assert_eq!(status, StatusCode::InternalError);
}

// --- DisallowMultiple tests ---

#[test]
fn set_disallow_multiple_success() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let status = acacia_script_set_disallow_multiple(TYPE_ID, 1);
    assert_eq!(status, StatusCode::Ok);

    let tid = acacia_scripting_core::script_host::ScriptTypeId::from(TYPE_ID);
    let disallow = world
        .get_resource::<ScriptTypeMap>()
        .map(|m| m.disallow_multiple(tid))
        .unwrap_or(false);
    assert!(disallow);

    clear_world_ptr();
}

#[test]
fn set_disallow_multiple_unregistered_returns_not_found() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let status = acacia_script_set_disallow_multiple(FfiScriptTypeId(999), 1);
    assert_eq!(status, StatusCode::ScriptNotFound);

    clear_world_ptr();
}

#[test]
fn set_disallow_multiple_no_world_returns_internal_error() {
    clear_world_ptr();
    let status = acacia_script_set_disallow_multiple(TYPE_ID, 1);
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn attach_disallow_multiple_blocks_second_attach() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    acacia_script_set_disallow_multiple(TYPE_ID, 1);

    let entity = acacia_entity_create();
    let status = acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    assert_eq!(status, StatusCode::Ok);

    let status2 = acacia_script_attach(entity, TYPE_ID, FfiGCHandle(0xBEEF));
    assert_eq!(status2, StatusCode::AlreadyExists);

    clear_world_ptr();
}

#[test]
fn attach_without_disallow_multiple_rejects_same_type_reattach() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let entity = acacia_entity_create();
    let status = acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    assert_eq!(status, StatusCode::Ok);

    let status2 = acacia_script_attach(entity, TYPE_ID, FfiGCHandle(0xBEEF));
    assert_eq!(status2, StatusCode::AlreadyExists);
    assert_eq!(
        script_entry(&world, acacia_core::Entity::from(entity), TYPE_ID)
            .slot()
            .gc_handle,
        GC_HANDLE.0
    );

    clear_world_ptr();
}

// --- RequiredComponents tests ---

#[test]
fn set_required_components_success() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let ids: [u64; 2] = [100, 200];
    let status = unsafe { acacia_script_set_required_components(TYPE_ID, ids.as_ptr(), 2) };
    assert_eq!(status, StatusCode::Ok);

    let tid = acacia_scripting_core::script_host::ScriptTypeId::from(TYPE_ID);
    let required = world
        .get_resource::<ScriptTypeMap>()
        .map(|m| m.required_components(tid).to_vec())
        .unwrap_or_default();
    assert_eq!(required.len(), 2);
    assert_eq!(required[0], ScriptTypeId(100));
    assert_eq!(required[1], ScriptTypeId(200));

    clear_world_ptr();
}

#[test]
fn set_required_components_unregistered_returns_not_found() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let ids: [u64; 1] = [100];
    let status =
        unsafe { acacia_script_set_required_components(FfiScriptTypeId(999), ids.as_ptr(), 1) };
    assert_eq!(status, StatusCode::ScriptNotFound);

    clear_world_ptr();
}

#[test]
fn set_required_components_no_world_returns_internal_error() {
    clear_world_ptr();
    let ids: [u64; 1] = [100];
    let status = unsafe { acacia_script_set_required_components(TYPE_ID, ids.as_ptr(), 1) };
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn set_required_components_negative_count_returns_invalid_argument() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let status = unsafe { acacia_script_set_required_components(TYPE_ID, std::ptr::null(), -1) };
    assert_eq!(status, StatusCode::InvalidArgument);

    clear_world_ptr();
}

#[test]
fn set_required_components_zero_count_clears() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let ids: [u64; 1] = [100];
    unsafe {
        acacia_script_set_required_components(TYPE_ID, ids.as_ptr(), 1);
    }
    let status = unsafe { acacia_script_set_required_components(TYPE_ID, std::ptr::null(), 0) };
    assert_eq!(status, StatusCode::Ok);

    let tid = acacia_scripting_core::script_host::ScriptTypeId::from(TYPE_ID);
    let required = world
        .get_resource::<ScriptTypeMap>()
        .map(|m| m.required_components(tid).to_vec())
        .unwrap_or_default();
    assert!(required.is_empty());

    clear_world_ptr();
}

// --- RequireComponent validation in attach ---

#[test]
fn attach_missing_required_component_returns_error() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let dep_id = FfiScriptTypeId(43);
    register_type(dep_id);

    let ids: [u64; 1] = [dep_id.0];
    unsafe {
        acacia_script_set_required_components(TYPE_ID, ids.as_ptr(), 1);
    }

    let entity = acacia_entity_create();
    let status = acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    assert_eq!(status, StatusCode::MissingRequiredComponent);

    clear_world_ptr();
}

#[test]
fn attach_with_required_component_present_succeeds() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let dep_id = FfiScriptTypeId(43);
    register_type(dep_id);

    let ids: [u64; 1] = [dep_id.0];
    unsafe {
        acacia_script_set_required_components(TYPE_ID, ids.as_ptr(), 1);
    }

    let entity = acacia_entity_create();

    let status = acacia_script_attach(entity, dep_id, FfiGCHandle(0xABCD));
    assert_eq!(status, StatusCode::Ok);

    let status = acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    assert_eq!(status, StatusCode::Ok);

    clear_world_ptr();
}

// --- Script handle lookup (`acacia_script_collect_handles`) ---
//
// The native lookup that replaced the managed `ManagedComponentStore`: it reads
// each attached script's managed GC handle straight from `ManagedScriptStore`, so
// a script is findable the instant its slot exists. These tests pin the FFI's
// found-after-attach, dispatch ordering, clone re-shell, despawn, off-thread, and
// two-call contract behaviors that the managed `ScriptLookup` builds on.

fn register_named_type(type_id: FfiScriptTypeId, name: &str) -> StatusCode {
    unsafe {
        acacia_script_register_type(
            type_id,
            TEST_LAYOUT_FINGERPRINT,
            name.as_ptr(),
            name.len() as i32,
            0xFF,
        )
    }
}

/// Drive the two-call contract exactly as the managed `ScriptLookup` does: probe
/// the count with a null buffer, then fill an exact-sized buffer. Returns the
/// fill call's status and the handles actually written.
fn collect_handles(entity: FfiEntity) -> (StatusCode, Vec<u64>) {
    let mut count = 0i32;
    let status =
        unsafe { acacia_script_collect_handles(entity, std::ptr::null_mut(), 0, &mut count) };
    if status != StatusCode::Ok || count <= 0 {
        return (status, Vec::new());
    }
    let mut buf = vec![0u64; count as usize];
    let mut filled = 0i32;
    let fill_status = unsafe {
        acacia_script_collect_handles(entity, buf.as_mut_ptr(), buf.len() as i32, &mut filled)
    };
    buf.truncate(filled.max(0) as usize);
    (fill_status, buf)
}

#[test]
fn collect_handles_finds_script_immediately_after_attach() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let entity = acacia_entity_create();
    // The exact seam: attach has just returned, no dispatch tick has run, yet the
    // slot -- and therefore the managed handle -- is already findable.
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );

    let (status, handles) = collect_handles(entity);
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(
        handles,
        vec![GC_HANDLE.0],
        "the freshly attached script's handle is found with no dispatch in between"
    );

    clear_world_ptr();
}

#[test]
fn collect_handles_orders_multiple_scripts_by_execution_order() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    const TYPE_A: FfiScriptTypeId = FfiScriptTypeId(42);
    const TYPE_B: FfiScriptTypeId = FfiScriptTypeId(43);
    const GC_A: FfiGCHandle = FfiGCHandle(0xA11CE);
    const GC_B: FfiGCHandle = FfiGCHandle(0xB0B);

    assert_eq!(register_named_type(TYPE_A, "ScriptA"), StatusCode::Ok);
    assert_eq!(register_named_type(TYPE_B, "ScriptB"), StatusCode::Ok);
    // B runs before A; the lookup must observe them in that same dispatch order.
    assert_eq!(
        acacia_script_set_execution_order(TYPE_A, 10),
        StatusCode::Ok
    );
    assert_eq!(acacia_script_set_execution_order(TYPE_B, 5), StatusCode::Ok);

    let entity = acacia_entity_create();
    assert_eq!(acacia_script_attach(entity, TYPE_A, GC_A), StatusCode::Ok);
    assert_eq!(acacia_script_attach(entity, TYPE_B, GC_B), StatusCode::Ok);

    let (status, handles) = collect_handles(entity);
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(
        handles,
        vec![GC_B.0, GC_A.0],
        "scripts are returned in ascending execution order, matching dispatch"
    );

    clear_world_ptr();
}

#[test]
fn collect_handles_two_call_contract_reports_total_and_truncates() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    const TYPE_A: FfiScriptTypeId = FfiScriptTypeId(42);
    const TYPE_B: FfiScriptTypeId = FfiScriptTypeId(43);
    const GC_A: FfiGCHandle = FfiGCHandle(0xA11CE);
    const GC_B: FfiGCHandle = FfiGCHandle(0xB0B);

    assert_eq!(register_named_type(TYPE_A, "ScriptA"), StatusCode::Ok);
    assert_eq!(register_named_type(TYPE_B, "ScriptB"), StatusCode::Ok);
    assert_eq!(
        acacia_script_set_execution_order(TYPE_A, 10),
        StatusCode::Ok
    );
    assert_eq!(acacia_script_set_execution_order(TYPE_B, 5), StatusCode::Ok);

    let entity = acacia_entity_create();
    assert_eq!(acacia_script_attach(entity, TYPE_A, GC_A), StatusCode::Ok);
    assert_eq!(acacia_script_attach(entity, TYPE_B, GC_B), StatusCode::Ok);

    // Count-only probe: null buffer, zero capacity.
    let mut count = -1i32;
    assert_eq!(
        unsafe { acacia_script_collect_handles(entity, std::ptr::null_mut(), 0, &mut count) },
        StatusCode::Ok
    );
    assert_eq!(count, 2, "the count probe reports the true total");

    // Undersized buffer: reports the full total but writes only `capacity` handles.
    let mut buf = [0u64; 1];
    let mut filled = 0i32;
    assert_eq!(
        unsafe { acacia_script_collect_handles(entity, buf.as_mut_ptr(), 1, &mut filled) },
        StatusCode::Ok
    );
    assert_eq!(
        filled, 2,
        "out_count is the total even when capacity is smaller"
    );
    assert_eq!(
        buf[0], GC_B.0,
        "the first dispatch-order handle is the one written into the short buffer"
    );

    clear_world_ptr();
}

#[test]
fn collect_handles_after_clone_finds_only_the_fresh_shell() {
    let mut world = setup_world_with_lifecycle();
    world.insert_resource(speed_field_map());
    set_world_ptr(&mut world as *mut World);
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let source = attach_scripted_entity(&mut world, GC_HANDLE, "3.5");
    let clone = world
        .clone_entity_recursive(acacia_core::Entity::from(source), None, None)
        .expect("clone succeeds");

    // Right after cloning the clone carries a neutralized (pending) slot, not a
    // live managed handle, so it must resolve to nothing -- it never aliases the
    // source's instance.
    let (status, clone_handles) = collect_handles(FfiEntity::from(clone));
    assert_eq!(status, StatusCode::Ok);
    assert!(
        clone_handles.is_empty(),
        "a freshly cloned entity has no live managed handle until it is re-shelled"
    );
    // The source still resolves to its own untouched handle.
    let (_, src_handles) = collect_handles(source);
    assert_eq!(src_handles, vec![GC_HANDLE.0]);

    // The runtime pending-attach pass gives the clone a fresh managed shell; the
    // lookup then finds THAT handle, never the source's.
    const CLONE_GC: FfiGCHandle = FfiGCHandle(0xC10E);
    assert_eq!(
        acacia_script_attach(FfiEntity::from(clone), TYPE_ID, CLONE_GC),
        StatusCode::Ok
    );
    let (_, reshelled) = collect_handles(FfiEntity::from(clone));
    assert_eq!(
        reshelled,
        vec![CLONE_GC.0],
        "after re-shelling, the clone resolves to its own fresh handle"
    );
    let (_, src_after) = collect_handles(source);
    assert_eq!(
        src_after,
        vec![GC_HANDLE.0],
        "the source's handle is unaffected by the clone's re-shell"
    );

    clear_world_ptr();
}

#[test]
fn collect_handles_after_despawn_reports_entity_dead() {
    let mut world = setup_world_with_lifecycle();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let entity = acacia_entity_create();
    acacia_script_attach(entity, TYPE_ID, GC_HANDLE);

    // Despawn runs the real teardown observer and removes the entity's storage.
    assert_eq!(acacia_entity_destroy(entity), StatusCode::Ok);
    assert!(!world.is_alive(acacia_core::Entity::from(entity)));

    let mut count = 9i32;
    let status =
        unsafe { acacia_script_collect_handles(entity, std::ptr::null_mut(), 0, &mut count) };
    assert_eq!(status, StatusCode::EntityDead);
    assert_eq!(
        count, 0,
        "a dead entity yields no handles and a zeroed count"
    );

    clear_world_ptr();
}

#[test]
fn collect_handles_off_thread_reports_internal_error() {
    // No world pointer installed: this models a lookup from off the engine's
    // script thread. The contract is empty + non-Ok, never a crash.
    clear_world_ptr();
    let mut count = 7i32;
    let status =
        unsafe { acacia_script_collect_handles(FfiEntity(1), std::ptr::null_mut(), 0, &mut count) };
    assert_eq!(status, StatusCode::InternalError);
    assert_eq!(count, 0, "out_count is zeroed even on the no-world path");
}

#[test]
fn collect_handles_null_out_count_reports_invalid_argument() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let status = unsafe {
        acacia_script_collect_handles(FfiEntity(1), std::ptr::null_mut(), 0, std::ptr::null_mut())
    };
    assert_eq!(status, StatusCode::InvalidArgument);

    clear_world_ptr();
}

#[test]
fn collect_handles_no_script_type_map_is_empty_success() {
    // A world with no managed script runtime (no `ScriptTypeMap`) has no scripts
    // to find: an empty success, not an error.
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = acacia_entity_create();
    let mut count = 3i32;
    let status =
        unsafe { acacia_script_collect_handles(entity, std::ptr::null_mut(), 0, &mut count) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(count, 0);

    clear_world_ptr();
}

#[test]
fn collect_handles_skips_detached_script() {
    let mut world = setup_world_with_lifecycle();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let entity = acacia_entity_create();
    acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    assert_eq!(collect_handles(entity).1, vec![GC_HANDLE.0]);

    // Detaching removes the slot; the still-alive entity now resolves to nothing.
    assert_eq!(acacia_script_detach(entity, TYPE_ID), StatusCode::Ok);
    let (status, handles) = collect_handles(entity);
    assert_eq!(status, StatusCode::Ok);
    assert!(
        handles.is_empty(),
        "a detached script is no longer findable, though its entity lives on"
    );

    clear_world_ptr();
}

#[test]
fn collect_handles_skips_raw_removed_script_before_phase_refresh() {
    let mut world = setup_world_with_lifecycle();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let entity = acacia_entity_create();
    acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    crate::systems::script_update(&mut world, 0.0);
    assert_eq!(
        world
            .resource::<crate::systems::ScriptDispatchIndex>()
            .len(),
        1
    );

    assert!(world
        .resource_mut::<ManagedScriptStore>()
        .remove(acacia_core::Entity::from(entity), ScriptTypeId(TYPE_ID.0),)
        .is_some());

    let (status, handles) = collect_handles(entity);
    assert_eq!(status, StatusCode::Ok);
    assert!(handles.is_empty());

    clear_world_ptr();
}
