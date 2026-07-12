use acacia_ecs::world::World;
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{
    DynamicFieldEncoding, DynamicFieldValue, DynamicScriptFields, PendingScriptFields,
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
    DynamicFieldKind, FieldBlobEntry, FieldEntry, FieldMapResource, DYNAMIC_TAG_AGGREGATE,
    DYNAMIC_TAG_BOOL, DYNAMIC_TAG_CHAR, DYNAMIC_TAG_F32, DYNAMIC_TAG_I32, DYNAMIC_TAG_STRING,
    DYNAMIC_TAG_VECTOR2, DYNAMIC_TAG_VECTOR3, FIELD_TAG_NODE_REF, VERSION,
};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiBool, FfiEntity, FfiGCHandle, FfiScriptTypeId, StatusCode};
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;

const TYPE_ID: FfiScriptTypeId = FfiScriptTypeId(42);
const GC_HANDLE: FfiGCHandle = FfiGCHandle(0xDEAD);
const FIELD_MAP_SCRIPT_NAME: &str = "TestScript";

fn field_map_script_type_id() -> FfiScriptTypeId {
    FfiScriptTypeId(xxhash_rust::xxh64::xxh64(
        FIELD_MAP_SCRIPT_NAME.as_bytes(),
        0,
    ))
}

fn setup_world() -> World {
    let mut world = World::new();
    world.insert_resource(ScriptDispatcher::new());
    world
}

fn register_type(type_id: FfiScriptTypeId) -> StatusCode {
    let name = "TestScript";
    unsafe { acacia_script_register_type(type_id, name.as_ptr(), name.len() as i32, 0xFF) }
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
    world.insert_resource(FieldMapResource::from_entries(vec![FieldBlobEntry {
        type_id: TYPE_ID.0,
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
    }]));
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
    assert!(world.get_component::<DynamicScriptFields>(entity).is_none());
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

        data.extend_from_slice(&2u32.to_le_bytes());
        data.extend_from_slice(b"{}");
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
    FieldMapResource::from_entries(vec![FieldBlobEntry {
        type_id: TYPE_ID.0,
        type_aliases: vec![],
        blob_size,
        blob_alignment,
        fields: Vec::new(),
        dynamic_fields: Vec::new(),
        default_blob: vec![0; blob_size as usize],
        dynamic_defaults: Vec::new(),
    }])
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
    let status = acacia_script_register_field_blob(TYPE_ID, 1, 16);
    assert_eq!(status, StatusCode::Ok);

    let tid = ScriptTypeId::from(TYPE_ID);
    let map = world.resource::<ScriptTypeMap>();
    let blob_id = map
        .field_blob_component_id(tid)
        .expect("field blob should be registered");
    assert_eq!(map.user_field_size(tid), 1);
    // 1 user-field byte rounded up to the 16-byte requested alignment.
    assert_eq!(map.field_blob_size(tid), 16);

    let layout = world
        .component_registry()
        .get(blob_id)
        .expect("blob component must exist")
        .layout;
    assert_eq!(layout.size(), 16);
    assert_eq!(layout.align(), 16);

    clear_world_ptr();
}

#[test]
fn register_field_blob_zero_size_registers_no_component() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let status = acacia_script_register_field_blob(TYPE_ID, 0, 16);
    assert_eq!(status, StatusCode::Ok);

    let tid = ScriptTypeId::from(TYPE_ID);
    let map = world.resource::<ScriptTypeMap>();
    assert_eq!(map.field_blob_component_id(tid), None);
    assert_eq!(map.field_blob_size(tid), 0);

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
    let blob_component_id = world
        .resource::<ScriptTypeMap>()
        .field_blob_component_id(type_id)
        .expect("field blob component");
    let fixed = 0x0123_4567_89ab_cdefu64.to_le_bytes();
    unsafe {
        let _ = world.add_component_by_id(entity, blob_component_id, fixed.as_ptr(), fixed.len());
    }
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
    assert_eq!(
        script_types.field_blob_component_id(type_id),
        Some(blob_component_id)
    );
    assert_eq!(script_types.field_blob_size(type_id), fixed.len());
    assert_eq!(world.component_registry().iter().count(), registry_len);
    let mut actual = [0u8; 8];
    assert_eq!(
        unsafe {
            world.get_component_bytes_by_id(
                entity,
                blob_component_id,
                actual.as_mut_ptr(),
                actual.len(),
            )
        },
        Some(actual.len())
    );
    assert_eq!(actual, fixed);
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
    let blob_component_id = world
        .resource::<ScriptTypeMap>()
        .field_blob_component_id(type_id)
        .expect("field blob component");
    let fixed = 0xfedc_ba98_7654_3210u64.to_le_bytes();
    unsafe {
        let _ = world.add_component_by_id(entity, blob_component_id, fixed.as_ptr(), fixed.len());
    }
    let registry_len = world.component_registry().iter().count();

    assert_eq!(
        acacia_script_register_field_blob(TYPE_ID, 16, 8),
        StatusCode::InvalidArgument
    );

    let script_types = world.resource::<ScriptTypeMap>();
    assert_eq!(
        script_types.field_blob_component_id(type_id),
        Some(blob_component_id)
    );
    assert_eq!(script_types.field_blob_size(type_id), fixed.len());
    assert_eq!(world.component_registry().iter().count(), registry_len);
    let mut actual = [0u8; 8];
    assert_eq!(
        unsafe {
            world.get_component_bytes_by_id(
                entity,
                blob_component_id,
                actual.as_mut_ptr(),
                actual.len(),
            )
        },
        Some(actual.len())
    );
    assert_eq!(actual, fixed);

    clear_world_ptr();
}

#[test]
fn register_type_null_ptr_returns_invalid_argument() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let status = unsafe { acacia_script_register_type(TYPE_ID, std::ptr::null(), 0, 0xFF) };
    assert_eq!(status, StatusCode::InvalidArgument);

    clear_world_ptr();
}

#[test]
fn register_type_negative_len_returns_invalid_argument() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let name = "x";
    let status = unsafe { acacia_script_register_type(TYPE_ID, name.as_ptr(), -1, 0xFF) };
    assert_eq!(status, StatusCode::InvalidArgument);

    clear_world_ptr();
}

#[test]
fn field_map_load_rejects_nonempty_metadata_before_script_registration() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let type_id = field_map_script_type_id();
    let entry = FieldBlobEntry {
        type_id: type_id.0,
        type_aliases: vec![],
        blob_size: 12,
        blob_alignment: 16,
        fields: Vec::new(),
        dynamic_fields: Vec::new(),
        default_blob: vec![0; 12],
        dynamic_defaults: Vec::new(),
    };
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
    assert_eq!(register_type(type_id), StatusCode::Ok);
    let tid = ScriptTypeId::from(type_id);
    assert_eq!(world.resource::<ScriptTypeMap>().user_field_size(tid), 0);

    let entry = FieldBlobEntry {
        type_id: type_id.0,
        type_aliases: vec![],
        blob_size: 32,
        blob_alignment: 32,
        fields: Vec::new(),
        dynamic_fields: Vec::new(),
        default_blob: vec![0; 32],
        dynamic_defaults: Vec::new(),
    };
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

#[test]
fn field_map_load_rejects_historical_alias_as_runtime_registration() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let stale_type_id = field_map_script_type_id();
    assert_eq!(register_type(stale_type_id), StatusCode::Ok);
    let canonical_name = "Game.RenamedScript";
    let canonical_type_id = xxhash_rust::xxh64::xxh64(canonical_name.as_bytes(), 0);
    let entry = FieldBlobEntry {
        type_id: canonical_type_id,
        type_aliases: vec![stale_type_id.0],
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: Vec::new(),
        default_blob: Vec::new(),
        dynamic_defaults: Vec::new(),
    };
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
    let entry = FieldBlobEntry {
        type_id: canonical_type_id.0,
        type_aliases: vec![alias_type_id.0],
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: Vec::new(),
        default_blob: Vec::new(),
        dynamic_defaults: Vec::new(),
    };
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

    assert_eq!(register_type(canonical_type_id), StatusCode::Ok);
    assert_eq!(register_type(alias_type_id), StatusCode::InvalidArgument);
    let script_types = world.resource::<ScriptTypeMap>();
    assert!(script_types
        .component_id(ScriptTypeId::from(canonical_type_id))
        .is_some());
    assert!(script_types
        .component_id(ScriptTypeId::from(alias_type_id))
        .is_none());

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
fn set_get_dynamic_field_round_trips_for_attached_script() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );

    let field_name = "Label";
    let payload = b"hello dynamic";
    let status = unsafe {
        acacia_script_set_dynamic_field(
            entity,
            TYPE_ID,
            field_name.as_ptr(),
            field_name.len() as i32,
            DynamicFieldEncoding::Binary as u8,
            payload.as_ptr(),
            payload.len() as i32,
        )
    };
    assert_eq!(status, StatusCode::Ok);

    let mut encoding = 0u8;
    let mut required_len = 0i32;
    let status = unsafe {
        acacia_script_get_dynamic_field(
            entity,
            TYPE_ID,
            field_name.as_ptr(),
            field_name.len() as i32,
            &mut encoding,
            std::ptr::null_mut(),
            0,
            &mut required_len,
        )
    };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(encoding, DynamicFieldEncoding::Binary as u8);
    assert_eq!(required_len, payload.len() as i32);

    let mut out = vec![0u8; required_len as usize];
    let status = unsafe {
        acacia_script_get_dynamic_field(
            entity,
            TYPE_ID,
            field_name.as_ptr(),
            field_name.len() as i32,
            &mut encoding,
            out.as_mut_ptr(),
            out.len() as i32,
            &mut required_len,
        )
    };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(out, payload);

    clear_world_ptr();
}

#[test]
fn dynamic_field_version_probe_tracks_writes_and_absence() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );

    let field_name = "Label";

    // Attached but never written: the reserved 0 stamp with Ok, which the managed
    // getter maps to a null string without a copy-out.
    let mut version = u64::MAX;
    let status = unsafe {
        acacia_script_get_dynamic_field_version(
            entity,
            TYPE_ID,
            field_name.as_ptr(),
            field_name.len() as i32,
            &mut version,
        )
    };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(version, 0, "an unwritten field reports the absent sentinel");

    // First write stamps a non-zero version.
    let payload = b"hi";
    assert_eq!(
        unsafe {
            acacia_script_set_dynamic_field(
                entity,
                TYPE_ID,
                field_name.as_ptr(),
                field_name.len() as i32,
                DynamicFieldEncoding::Binary as u8,
                payload.as_ptr(),
                payload.len() as i32,
            )
        },
        StatusCode::Ok
    );

    let mut first = 0u64;
    assert_eq!(
        unsafe {
            acacia_script_get_dynamic_field_version(
                entity,
                TYPE_ID,
                field_name.as_ptr(),
                field_name.len() as i32,
                &mut first,
            )
        },
        StatusCode::Ok
    );
    assert!(first >= 1, "a stored field must carry a non-zero stamp");

    // Re-reading without a write leaves the stamp unchanged: the managed cache
    // stays valid and returns its cached string with no re-materialisation.
    let mut again = 0u64;
    assert_eq!(
        unsafe {
            acacia_script_get_dynamic_field_version(
                entity,
                TYPE_ID,
                field_name.as_ptr(),
                field_name.len() as i32,
                &mut again,
            )
        },
        StatusCode::Ok
    );
    assert_eq!(again, first, "probing does not advance the stamp");

    // A second write advances the stamp, invalidating any managed cache.
    let payload2 = b"there";
    assert_eq!(
        unsafe {
            acacia_script_set_dynamic_field(
                entity,
                TYPE_ID,
                field_name.as_ptr(),
                field_name.len() as i32,
                DynamicFieldEncoding::Binary as u8,
                payload2.as_ptr(),
                payload2.len() as i32,
            )
        },
        StatusCode::Ok
    );
    let mut second = 0u64;
    assert_eq!(
        unsafe {
            acacia_script_get_dynamic_field_version(
                entity,
                TYPE_ID,
                field_name.as_ptr(),
                field_name.len() as i32,
                &mut second,
            )
        },
        StatusCode::Ok
    );
    assert!(second > first, "each write advances the change stamp");

    clear_world_ptr();
}

#[test]
fn dynamic_field_version_requires_attached_script() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    let field_name = "Label";

    // Not attached: a hard access failure distinct from the absent-value sentinel,
    // so the managed side raises its access exception rather than reading null.
    let mut version = 0u64;
    let status = unsafe {
        acacia_script_get_dynamic_field_version(
            entity,
            TYPE_ID,
            field_name.as_ptr(),
            field_name.len() as i32,
            &mut version,
        )
    };
    assert_eq!(status, StatusCode::ScriptNotFound);

    // A dead entity reports EntityDead, likewise a hard failure.
    acacia_entity_destroy(entity);
    let status = unsafe {
        acacia_script_get_dynamic_field_version(
            entity,
            TYPE_ID,
            field_name.as_ptr(),
            field_name.len() as i32,
            &mut version,
        )
    };
    assert_eq!(status, StatusCode::EntityDead);

    clear_world_ptr();
}

#[test]
fn dynamic_field_version_rejects_null_out_pointer() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );

    let field_name = "Label";
    let status = unsafe {
        acacia_script_get_dynamic_field_version(
            entity,
            TYPE_ID,
            field_name.as_ptr(),
            field_name.len() as i32,
            std::ptr::null_mut(),
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);

    clear_world_ptr();
}

#[test]
fn get_dynamic_field_rejects_small_output_buffer() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );

    let field_name = "Label";
    let payload = b"hello dynamic";
    let status = unsafe {
        acacia_script_set_dynamic_field(
            entity,
            TYPE_ID,
            field_name.as_ptr(),
            field_name.len() as i32,
            DynamicFieldEncoding::Binary as u8,
            payload.as_ptr(),
            payload.len() as i32,
        )
    };
    assert_eq!(status, StatusCode::Ok);

    let mut encoding = 0u8;
    let mut required_len = 0i32;
    let mut out = [0u8; 2];
    let status = unsafe {
        acacia_script_get_dynamic_field(
            entity,
            TYPE_ID,
            field_name.as_ptr(),
            field_name.len() as i32,
            &mut encoding,
            out.as_mut_ptr(),
            out.len() as i32,
            &mut required_len,
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(required_len, payload.len() as i32);

    clear_world_ptr();
}

#[test]
fn set_dynamic_field_requires_attached_script() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    let field_name = "Label";
    let payload = b"orphan";

    let status = unsafe {
        acacia_script_set_dynamic_field(
            entity,
            TYPE_ID,
            field_name.as_ptr(),
            field_name.len() as i32,
            DynamicFieldEncoding::Binary as u8,
            payload.as_ptr(),
            payload.len() as i32,
        )
    };
    assert_eq!(status, StatusCode::ScriptNotFound);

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

    let status = acacia_script_set_enabled(entity, TYPE_ID, FfiBool::FALSE);
    assert_eq!(status, StatusCode::Ok);

    clear_world_ptr();

    let e = acacia_core::Entity::from(entity);
    let tid = acacia_scripting_core::script_host::ScriptTypeId::from(TYPE_ID);
    let comp_id = world
        .get_resource::<ScriptTypeMap>()
        .and_then(|m| m.component_id(tid))
        .expect("script type must be registered");
    let enabled = unsafe {
        world
            .get_component_ptr_mut_by_id(e, comp_id)
            .map(|ptr| {
                let slot = &*(ptr as *const acacia_scripting_core::script_slot::ScriptSlot);
                slot.enabled != 0
            })
            .unwrap_or(true)
    };
    assert!(!enabled);
}

#[test]
fn set_enabled_no_script_returns_not_found() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = acacia_entity_create();
    let status = acacia_script_set_enabled(entity, TYPE_ID, FfiBool::FALSE);
    assert_eq!(status, StatusCode::ScriptNotFound);

    clear_world_ptr();
}

#[test]
fn set_enabled_dead_entity_returns_entity_dead() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let entity = acacia_entity_create();
    acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);
    let status = acacia_script_set_enabled(entity, TYPE_ID, FfiBool::FALSE);
    assert_eq!(status, StatusCode::EntityDead);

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
}

fn reset_lifecycle_counts() {
    AWAKE_COUNT.with(|c| c.set(0));
    ENABLE_COUNT.with(|c| c.set(0));
    DISABLE_COUNT.with(|c| c.set(0));
    DESTROY_COUNT.with(|c| c.set(0));
    AWAKE_BLOB_BITS.with(|c| c.set(None));
    AWAKE_DYNAMIC_FIELD.with(|c| *c.borrow_mut() = None);
    CALLBACK_ORDER.with(|c| c.borrow_mut().clear());
}

unsafe extern "C" fn mock_awake(_gc: u64, _e: u64) {
    AWAKE_COUNT.with(|c| c.set(c.get() + 1));
    CALLBACK_ORDER.with(|c| c.borrow_mut().push("awake"));
}

unsafe extern "C" fn mock_enable(_gc: u64, _e: u64) {
    ENABLE_COUNT.with(|c| c.set(c.get() + 1));
    CALLBACK_ORDER.with(|c| c.borrow_mut().push("enable"));
}

unsafe extern "C" fn mock_disable(_gc: u64, _e: u64) {
    DISABLE_COUNT.with(|c| c.set(c.get() + 1));
}

unsafe extern "C" fn mock_destroy(_gc: u64, _e: u64) {
    DESTROY_COUNT.with(|c| c.set(c.get() + 1));
}

fn capture_awake_blob(entity_bits: u64) {
    let mut view = FfiScriptBlobView {
        base: std::ptr::null_mut(),
        len: 0,
        epoch: 0,
    };
    let status = unsafe { acacia_script_get_blob_ptr(FfiEntity(entity_bits), TYPE_ID, &mut view) };
    if status == StatusCode::Ok && view.len >= 4 {
        let bits = unsafe { std::ptr::read_unaligned(view.base.cast::<u32>()) };
        AWAKE_BLOB_BITS.with(|cell| cell.set(Some(bits)));
    }
}

unsafe extern "C" fn mock_awake_reads_blob(_gc: u64, entity_bits: u64) {
    capture_awake_blob(entity_bits);
    mock_awake(_gc, entity_bits);
}

fn capture_awake_dynamic_label(entity_bits: u64) {
    let field_name = b"Label";
    let mut encoding = 0u8;
    let mut bytes = [0u8; 64];
    let mut len = 0i32;
    let status = unsafe {
        acacia_script_get_dynamic_field(
            FfiEntity(entity_bits),
            TYPE_ID,
            field_name.as_ptr(),
            field_name.len() as i32,
            &mut encoding,
            bytes.as_mut_ptr(),
            bytes.len() as i32,
            &mut len,
        )
    };
    if status == StatusCode::Ok {
        AWAKE_DYNAMIC_FIELD.with(|cell| {
            *cell.borrow_mut() = Some((encoding, bytes[..len as usize].to_vec()));
        });
    }
}

unsafe extern "C" fn mock_awake_reads_dynamic_label(_gc: u64, entity_bits: u64) {
    capture_awake_dynamic_label(entity_bits);
    mock_awake(_gc, entity_bits);
}

unsafe extern "C" fn mock_awake_reads_native_defaults(_gc: u64, entity_bits: u64) {
    capture_awake_blob(entity_bits);
    capture_awake_dynamic_label(entity_bits);
    mock_awake(_gc, entity_bits);
}

fn setup_world_with_lifecycle() -> World {
    let mut world = World::new();
    let mut dispatcher = ScriptDispatcher::new();
    dispatcher.on_awake = Some(mock_awake);
    dispatcher.on_enable = Some(mock_enable);
    dispatcher.on_disable = Some(mock_disable);
    dispatcher.on_destroy = Some(mock_destroy);
    world.insert_resource(dispatcher);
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
fn attach_installs_authored_ecs_blob_before_awake() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    world.resource_mut::<ScriptDispatcher>().on_awake = Some(mock_awake_reads_blob);
    set_world_ptr(&mut world as *mut World);

    world.insert_resource(FieldMapResource::from_entries(vec![FieldBlobEntry {
        type_id: TYPE_ID.0,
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
    }]));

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
            ["awake", "enable"],
            "Awake and OnEnable must retain lifecycle order"
        );
    });
    assert_eq!(
        AWAKE_BLOB_BITS.with(|cell| cell.get()),
        Some(3.5f32.to_bits()),
        "authored fixed storage must be installed before Awake"
    );

    let tid = ScriptTypeId::from(TYPE_ID);
    let map = world.resource::<ScriptTypeMap>();
    let blob_id = map
        .field_blob_component_id(tid)
        .expect("field blob should be registered");
    let blob_size = map.field_blob_size(tid);
    let mut blob = vec![0u8; blob_size];
    let copied = unsafe {
        world.get_component_bytes_by_id(
            acacia_core::Entity::from(entity),
            blob_id,
            blob.as_mut_ptr(),
            blob.len(),
        )
    };
    assert_eq!(copied, Some(blob_size));
    assert_eq!(f32::from_le_bytes(blob[0..4].try_into().unwrap()), 3.5);

    clear_world_ptr();
}

#[test]
fn attach_to_world_installs_native_defaults_before_awake() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    world.resource_mut::<ScriptDispatcher>().on_awake = Some(mock_awake_reads_native_defaults);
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
    world.insert_resource(FieldMapResource::from_entries(vec![FieldBlobEntry {
        type_id: TYPE_ID.0,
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
    }]));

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
    world.insert_resource(FieldMapResource::from_entries(vec![FieldBlobEntry {
        type_id: TYPE_ID.0,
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
    }]));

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

    let dynamic = world
        .get_component::<DynamicScriptFields>(acacia_core::Entity::from(entity))
        .expect("dynamic serialized fields should be attached");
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
fn attach_seeds_fixed_defaults_before_partial_toml_overlay() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let mut default_blob = Vec::new();
    default_blob.extend_from_slice(&12.5f32.to_le_bytes());
    default_blob.extend_from_slice(&42i32.to_le_bytes());
    world.insert_resource(FieldMapResource::from_entries(vec![FieldBlobEntry {
        type_id: TYPE_ID.0,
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
    }]));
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

    let tid = ScriptTypeId::from(TYPE_ID);
    let blob_id = world
        .resource::<ScriptTypeMap>()
        .field_blob_component_id(tid)
        .expect("field blob registered");
    let mut blob = [0u8; 8];
    let copied = unsafe {
        world.get_component_bytes_by_id(
            acacia_core::Entity::from(entity),
            blob_id,
            blob.as_mut_ptr(),
            blob.len(),
        )
    };
    assert_eq!(copied, Some(blob.len()));
    assert_eq!(f32::from_le_bytes(blob[0..4].try_into().unwrap()), 12.5);
    assert_eq!(i32::from_le_bytes(blob[4..8].try_into().unwrap()), 7);

    clear_world_ptr();
}

#[test]
fn attach_parses_authored_toml_even_when_its_length_matches_blob_size() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    world.insert_resource(FieldMapResource::from_entries(vec![FieldBlobEntry {
        type_id: TYPE_ID.0,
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
    }]));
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

    let blob_id = world
        .resource::<ScriptTypeMap>()
        .field_blob_component_id(ScriptTypeId::from(TYPE_ID))
        .expect("field blob registered");
    let mut blob = [0u8; 12];
    let copied = unsafe {
        world.get_component_bytes_by_id(
            acacia_core::Entity::from(entity),
            blob_id,
            blob.as_mut_ptr(),
            blob.len(),
        )
    };
    assert_eq!(copied, Some(blob.len()));
    assert_eq!(f32::from_le_bytes(blob[0..4].try_into().unwrap()), 3.5);

    clear_world_ptr();
}

#[test]
fn attach_uses_explicit_materialized_blob_origin_verbatim() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    world.insert_resource(FieldMapResource::from_entries(vec![FieldBlobEntry {
        type_id: TYPE_ID.0,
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
    }]));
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

    let blob_id = world
        .resource::<ScriptTypeMap>()
        .field_blob_component_id(ScriptTypeId::from(TYPE_ID))
        .expect("field blob registered");
    let mut blob = [0u8; 4];
    let copied = unsafe {
        world.get_component_bytes_by_id(
            acacia_core::Entity::from(entity),
            blob_id,
            blob.as_mut_ptr(),
            blob.len(),
        )
    };
    assert_eq!(copied, Some(blob.len()));
    assert_eq!(f32::from_le_bytes(blob), 3.5);

    clear_world_ptr();
}

#[test]
fn failed_materialized_attach_is_atomic_and_retry_succeeds() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);
    world.insert_resource(FieldMapResource::from_entries(vec![FieldBlobEntry {
        type_id: TYPE_ID.0,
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
    }]));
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
    let map = world.resource::<ScriptTypeMap>();
    let script_id = map
        .component_id(ScriptTypeId::from(TYPE_ID))
        .expect("script component registered");
    let blob_id = map
        .field_blob_component_id(ScriptTypeId::from(TYPE_ID))
        .expect("blob component registered");
    assert!(!world.has_component_by_id(entity_id, script_id));
    assert!(!world.has_component_by_id(entity_id, blob_id));
    assert!(world
        .get_component::<DynamicScriptFields>(entity_id)
        .is_none());

    world
        .get_component_mut::<PendingScriptFields>(entity_id)
        .expect("pending fields retained after failed attach")
        .insert_materialized("TestScript".to_string(), 3.5f32.to_le_bytes().to_vec());
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    assert!(world.has_component_by_id(entity_id, script_id));
    assert!(world.has_component_by_id(entity_id, blob_id));

    clear_world_ptr();
}

#[test]
fn invalid_authored_fixed_fields_fail_atomically_and_can_be_retried() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);
    world.insert_resource(FieldMapResource::from_entries(vec![FieldBlobEntry {
        type_id: TYPE_ID.0,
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
    }]));
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    PendingScriptFields::register(&mut world);

    let map = world.resource::<ScriptTypeMap>();
    let script_id = map
        .component_id(ScriptTypeId::from(TYPE_ID))
        .expect("script component registered");
    let blob_id = map
        .field_blob_component_id(ScriptTypeId::from(TYPE_ID))
        .expect("blob component registered");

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
        assert!(!world.has_component_by_id(entity_id, script_id));
        assert!(!world.has_component_by_id(entity_id, blob_id));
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
    let mut blob = [0u8; 4];
    let copied = unsafe {
        world.get_component_bytes_by_id(entity_id, blob_id, blob.as_mut_ptr(), blob.len())
    };
    assert_eq!(copied, Some(blob.len()));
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
    world.insert_resource(FieldMapResource::from_entries(vec![FieldBlobEntry {
        type_id: TYPE_ID.0,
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
    }]));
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

    let map = world.resource::<ScriptTypeMap>();
    let tid = ScriptTypeId::from(TYPE_ID);
    let script_id = map.component_id(tid).unwrap();
    let blob_id = map.field_blob_component_id(tid).unwrap();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::InvalidArgument
    );
    assert!(!world.has_component_by_id(entity_id, script_id));
    assert!(!world.has_component_by_id(entity_id, blob_id));
    assert!(world
        .get_component::<DynamicScriptFields>(entity_id)
        .is_none());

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
    let mut blob = [0u8; 4];
    unsafe {
        world.get_component_bytes_by_id(entity_id, blob_id, blob.as_mut_ptr(), blob.len());
    }
    assert_eq!(i32::from_le_bytes(blob), 7);
    let stored = world
        .get_component::<DynamicScriptFields>(entity_id)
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
        acacia_script_register_field_blob(TYPE_ID, 4, 4),
        StatusCode::Ok
    );

    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::InternalError
    );
    let script_id = world
        .resource::<ScriptTypeMap>()
        .component_id(ScriptTypeId::from(TYPE_ID))
        .expect("script component registered");
    assert!(!world.has_component_by_id(acacia_core::Entity::from(entity), script_id));

    clear_world_ptr();
}

#[test]
fn attach_rejects_field_map_default_blob_layout_mismatch() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);
    world.insert_resource(FieldMapResource::from_entries(vec![FieldBlobEntry {
        type_id: TYPE_ID.0,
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
    }]));
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::InternalError
    );
    let script_id = world
        .resource::<ScriptTypeMap>()
        .component_id(ScriptTypeId::from(TYPE_ID))
        .expect("script component registered");
    assert!(!world.has_component_by_id(acacia_core::Entity::from(entity), script_id));
    clear_world_ptr();
}

#[test]
fn attach_seeds_dynamic_defaults_with_null_distinct_from_empty() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    world.resource_mut::<ScriptDispatcher>().on_awake = Some(mock_awake_reads_dynamic_label);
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
    world.insert_resource(FieldMapResource::from_entries(vec![FieldBlobEntry {
        type_id: TYPE_ID.0,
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
    }]));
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

    let fields = world
        .get_component::<DynamicScriptFields>(acacia_core::Entity::from(entity))
        .expect("dynamic fields attached");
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

    world.insert_resource(FieldMapResource::from_entries(vec![FieldBlobEntry {
        type_id: TYPE_ID.0,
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
    }]));
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    let tid = ScriptTypeId::from(TYPE_ID);
    let blob_id = world
        .resource::<ScriptTypeMap>()
        .field_blob_component_id(tid)
        .expect("fixed field blob registered");
    let mut blob = [0u8; 4];
    let copied = unsafe {
        world.get_component_bytes_by_id(
            acacia_core::Entity::from(entity),
            blob_id,
            blob.as_mut_ptr(),
            blob.len(),
        )
    };
    assert_eq!(copied, Some(blob.len()));
    assert_eq!(f32::from_le_bytes(blob), 12.5);

    let dynamic = world
        .get_component::<DynamicScriptFields>(acacia_core::Entity::from(entity))
        .expect("dynamic field storage attached");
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

    let status = acacia_script_set_enabled(entity, TYPE_ID, FfiBool::FALSE);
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
fn set_enabled_true_fires_on_enable() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let entity = acacia_entity_create();
    acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    acacia_script_set_enabled(entity, TYPE_ID, FfiBool::FALSE);
    reset_lifecycle_counts();

    let status = acacia_script_set_enabled(entity, TYPE_ID, FfiBool::TRUE);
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
fn set_enabled_same_state_no_callback() {
    reset_lifecycle_counts();
    let mut world = setup_world_with_lifecycle();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let entity = acacia_entity_create();
    acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    reset_lifecycle_counts();

    let status = acacia_script_set_enabled(entity, TYPE_ID, FfiBool::TRUE);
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
    acacia_script_set_enabled(entity, TYPE_ID, FfiBool::FALSE);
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

// --- Despawn teardown tests ---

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

    // Detach fires teardown once and removes the ScriptSlot.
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
    // Teardown found the still-attached ScriptSlot, so it necessarily ran before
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
}

thread_local! {
    static TEARDOWN_VICTIM: Cell<Option<FfiEntity>> = const { Cell::new(None) };
    static REENTRANT_DESTROY_COUNT: Cell<u32> = const { Cell::new(0) };
}

/// `on_destroy` mock that despawns another entity (a structural mutation from
/// inside teardown) exactly once, to exercise the deferred-and-flush rule.
unsafe extern "C" fn mock_destroy_despawns_victim(_gc: u64, _e: u64) {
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
    }
}

#[test]
fn timer_teardown_ondestroy_despawns_another_entity() {
    reset_lifecycle_counts();
    REENTRANT_DESTROY_COUNT.with(|c| c.set(0));
    TEARDOWN_VICTIM.with(|v| v.set(None));

    let mut world = setup_world_with_lifecycle();
    world
        .get_resource_mut::<ScriptDispatcher>()
        .expect("dispatcher resource")
        .on_destroy = Some(mock_destroy_despawns_victim);
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    let a = acacia_entity_create();
    let b = acacia_entity_create();
    acacia_script_attach(a, TYPE_ID, GC_HANDLE);
    acacia_script_attach(b, TYPE_ID, FfiGCHandle(0xBEEF));

    // A's OnDestroy will despawn B.
    TEARDOWN_VICTIM.with(|v| v.set(Some(b)));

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
}

// --- Entity clone re-shelling tests ---

/// A field map with a single fixed `speed: f32` field for the test script.
fn speed_field_map() -> FieldMapResource {
    FieldMapResource::from_entries(vec![FieldBlobEntry {
        type_id: TYPE_ID.0,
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
    }])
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
    // The runtime attach pass drops `PendingScriptFields` the moment a managed
    // instance is attached (runtime::pending_scripts::consume_pending_script_fields).
    // Mirror that here so the entity models a fully-attached prototype -- the only
    // state a runtime clone ever observes: live ScriptSlot + field blob, and no
    // lingering pending-attach staging component.
    world.remove_component::<PendingScriptFields>(acacia_core::Entity::from(entity));
    entity
}

fn script_component_ids(
    world: &World,
) -> (
    acacia_core::ComponentTypeId,
    Option<acacia_core::ComponentTypeId>,
) {
    let tid = ScriptTypeId::from(TYPE_ID);
    let map = world.resource::<ScriptTypeMap>();
    (
        map.component_id(tid).expect("script registered"),
        map.field_blob_component_id(tid),
    )
}

fn slot_gc_handle(
    world: &mut World,
    entity: acacia_core::Entity,
    comp_id: acacia_core::ComponentTypeId,
) -> u64 {
    unsafe {
        let ptr = world
            .get_component_ptr_mut_by_id(entity, comp_id)
            .expect("slot present");
        (*(ptr as *const acacia_scripting_core::script_slot::ScriptSlot)).gc_handle
    }
}

#[test]
fn clone_neutralizes_slot_and_stages_pending_fields() {
    let mut world = setup_world_with_lifecycle();
    world.insert_resource(speed_field_map());
    set_world_ptr(&mut world as *mut World);
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let source = attach_scripted_entity(&mut world, GC_HANDLE, "3.5");
    let (comp_id, _) = script_component_ids(&world);

    let clone = world
        .clone_entity_recursive(acacia_core::Entity::from(source), None, None)
        .expect("clone succeeds");

    // Source keeps its own live managed handle.
    assert_eq!(
        slot_gc_handle(&mut world, acacia_core::Entity::from(source), comp_id),
        GC_HANDLE.0,
        "source retains its managed instance"
    );

    // The clone must NOT carry a live ScriptSlot aliasing the source's handle:
    // the neutralized placeholder was converted away.
    assert!(
        !world.has_component_by_id(clone, comp_id),
        "clone must not alias the source's managed slot"
    );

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
    let (_, blob_cid) = script_component_ids(&world);
    let blob_cid = blob_cid.expect("field blob registered");
    let mut attached_blob = [0u8; 4];
    let copied = unsafe {
        world.get_component_bytes_by_id(
            clone,
            blob_cid,
            attached_blob.as_mut_ptr(),
            attached_blob.len(),
        )
    };
    assert_eq!(copied, Some(attached_blob.len()));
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
    let (_, blob_cid) = script_component_ids(&world);
    let blob_cid = blob_cid.expect("field blob registered");

    let clone = world
        .clone_entity_recursive(acacia_core::Entity::from(source), None, None)
        .expect("clone succeeds");

    // Mutate the source's field blob AFTER cloning.
    unsafe {
        let ptr = world
            .get_component_ptr_mut_by_id(acacia_core::Entity::from(source), blob_cid)
            .expect("source blob present");
        ptr.copy_from_nonoverlapping(9.0f32.to_le_bytes().as_ptr(), 4);
    }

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
fn disabled_script_clones_without_instance_or_pending() {
    let mut world = setup_world_with_lifecycle();
    world.insert_resource(speed_field_map());
    set_world_ptr(&mut world as *mut World);
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let source = attach_scripted_entity(&mut world, GC_HANDLE, "2.0");
    assert_eq!(
        acacia_script_set_enabled(source, TYPE_ID, FfiBool::FALSE),
        StatusCode::Ok
    );
    let (comp_id, blob_cid) = script_component_ids(&world);
    let blob_cid = blob_cid.expect("field blob registered");

    let clone = world
        .clone_entity_recursive(acacia_core::Entity::from(source), None, None)
        .expect("clone succeeds");

    // A disabled authored script gets no managed instance at node load; a disabled
    // clone matches that -- no live slot, no pending entry, no orphan field blob.
    assert!(
        !world.has_component_by_id(clone, comp_id),
        "disabled clone carries no live slot"
    );
    assert!(
        !world.has_component_by_id(clone, blob_cid),
        "disabled clone drops its orphaned field blob"
    );
    assert!(
        world.get_component::<PendingScriptFields>(clone).is_none(),
        "disabled clone is not staged for reattach"
    );

    // The source's disabled slot is untouched.
    assert!(world.has_component_by_id(acacia_core::Entity::from(source), comp_id));

    clear_world_ptr();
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
    // The source carries BOTH a live ScriptSlot (TestScript) AND unconsumed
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
    // The source carries a live ScriptSlot for TestScript AND a lingering
    // PendingScriptFields entry for the SAME script type. The clone must not end
    // up with two entries for one script (which would build two managed shells);
    // the slot-derived reshell wins on collision.
    let mut world = setup_world_with_lifecycle();
    world.insert_resource(speed_field_map());
    set_world_ptr(&mut world as *mut World);
    PendingScriptFields::register(&mut world);
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let source = attach_scripted_entity(&mut world, GC_HANDLE, "3.5");
    let source_entity = acacia_core::Entity::from(source);

    // Lingering authored entry for the SAME type, with different bytes.
    let mut lingering = PendingScriptFields::default();
    lingering
        .scripts
        .insert("TestScript".to_string(), b"speed = 1.0\n".to_vec());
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
        .get("TestScript")
        .expect("reshell entry present");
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
    world.insert_resource(FieldMapResource::from_entries(vec![FieldBlobEntry {
        type_id: TYPE_ID.0,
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
    }]));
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

    // The clone owns an independent deep copy of the dynamic fields.
    let clone_value = world
        .get_component::<DynamicScriptFields>(clone)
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
        .get_component::<DynamicScriptFields>(clone)
        .and_then(|fields| fields.get(TYPE_ID.0, "label"))
        .expect("clone keeps its dynamic value through reattach")
        .bytes
        .clone();
    assert_eq!(attached_clone_value, clone_value);

    // Mutating the source's dynamic fields must not touch the clone's copy.
    world
        .get_component_mut::<DynamicScriptFields>(acacia_core::Entity::from(entity))
        .expect("source dynamic fields")
        .remove_script(TYPE_ID.0);
    let clone_value_after = world
        .get_component::<DynamicScriptFields>(clone)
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
fn attach_without_disallow_multiple_allows_reattach() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    register_type(TYPE_ID);
    // disallow_multiple is false by default

    let entity = acacia_entity_create();
    let status = acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    assert_eq!(status, StatusCode::Ok);

    // Without disallow_multiple, a second attach overwrites (no error)
    let status2 = acacia_script_attach(entity, TYPE_ID, FfiGCHandle(0xBEEF));
    assert_eq!(status2, StatusCode::Ok);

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

// ---------------------------------------------------------------------------
// Blob-pointer FFI + structural epoch
// ---------------------------------------------------------------------------

fn zeroed_view() -> FfiScriptBlobView {
    FfiScriptBlobView {
        base: std::ptr::null_mut(),
        len: 0,
        epoch: 0,
    }
}

#[test]
fn world_structural_epoch_ffi_reads_world_and_is_zero_without_one() {
    clear_world_ptr();
    assert_eq!(
        acacia_world_structural_epoch(),
        0,
        "no ambient world reports epoch 0"
    );

    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let before = acacia_world_structural_epoch();
    assert_eq!(before, world.structural_epoch());
    // Spawning routes through World::spawn and must advance the epoch.
    let _e = acacia_entity_create();
    let after = acacia_world_structural_epoch();
    assert!(after > before, "a spawn advances the epoch through the FFI");
    assert_eq!(after, world.structural_epoch());

    clear_world_ptr();
}

#[test]
fn get_blob_ptr_success_returns_pointer_len_and_epoch() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    world.insert_resource(empty_blob_field_map(8, 8));
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );

    let mut view = zeroed_view();
    let status = unsafe { acacia_script_get_blob_ptr(entity, TYPE_ID, &mut view) };
    assert_eq!(status, StatusCode::Ok);
    assert!(!view.base.is_null(), "success yields a live pointer");
    assert_eq!(view.len, 8, "len is the aligned blob size");
    assert_eq!(
        view.epoch,
        world.structural_epoch(),
        "returned epoch matches the world's current epoch"
    );

    // The pointer genuinely addresses the entity's blob bytes: a write through
    // it is observable on a subsequent fetch.
    unsafe {
        let bytes = std::slice::from_raw_parts_mut(view.base, view.len as usize);
        bytes[0] = 0xAB;
        bytes[7] = 0xCD;
    }

    // With no structural op in between, a re-fetch returns the same pointer and
    // epoch and sees the written bytes -- the stability the woven accessor caches on.
    let mut view2 = zeroed_view();
    let status = unsafe { acacia_script_get_blob_ptr(entity, TYPE_ID, &mut view2) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(
        view2.base, view.base,
        "stable pointer while epoch unchanged"
    );
    assert_eq!(view2.epoch, view.epoch);
    unsafe {
        let bytes = std::slice::from_raw_parts(view2.base, view2.len as usize);
        assert_eq!(bytes[0], 0xAB);
        assert_eq!(bytes[7], 0xCD);
    }

    clear_world_ptr();
}

#[test]
fn get_blob_ptr_null_out_view_returns_invalid_argument() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let status = unsafe { acacia_script_get_blob_ptr(FfiEntity(0), TYPE_ID, std::ptr::null_mut()) };
    assert_eq!(status, StatusCode::InvalidArgument);

    clear_world_ptr();
}

#[test]
fn get_blob_ptr_dead_entity_returns_entity_dead() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    world.insert_resource(empty_blob_field_map(8, 8));
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    acacia_entity_destroy(entity);

    let mut view = zeroed_view();
    let status = unsafe { acacia_script_get_blob_ptr(entity, TYPE_ID, &mut view) };
    assert_eq!(status, StatusCode::EntityDead);
    assert!(view.base.is_null(), "error path leaves a null pointer");
    assert_eq!(view.len, 0);

    clear_world_ptr();
}

#[test]
fn get_blob_ptr_unregistered_type_returns_script_not_found() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    // Entity is alive but no script type has been registered at all.
    let entity = acacia_entity_create();
    let mut view = zeroed_view();
    let status = unsafe { acacia_script_get_blob_ptr(entity, TYPE_ID, &mut view) };
    assert_eq!(status, StatusCode::ScriptNotFound);
    assert!(view.base.is_null());

    clear_world_ptr();
}

#[test]
fn get_blob_ptr_type_without_field_blob_returns_component_not_found() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    // Registered script type, but it declared no fixed native fields, so there
    // is no blob component to point at.
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );

    let mut view = zeroed_view();
    let status = unsafe { acacia_script_get_blob_ptr(entity, TYPE_ID, &mut view) };
    assert_eq!(status, StatusCode::ComponentNotFound);
    assert!(view.base.is_null());

    clear_world_ptr();
}

#[test]
fn get_blob_ptr_script_not_attached_returns_component_not_found() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    // The type and its blob are registered, but the script was never attached
    // to this entity, so the blob component is absent from its archetype.
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    assert_eq!(
        acacia_script_register_field_blob(TYPE_ID, 8, 8),
        StatusCode::Ok
    );
    let entity = acacia_entity_create();

    let mut view = zeroed_view();
    let status = unsafe { acacia_script_get_blob_ptr(entity, TYPE_ID, &mut view) };
    assert_eq!(status, StatusCode::ComponentNotFound);
    assert!(view.base.is_null());

    clear_world_ptr();
}

#[test]
fn get_blob_ptr_without_world_returns_internal_error() {
    clear_world_ptr();
    let mut view = zeroed_view();
    let status = unsafe { acacia_script_get_blob_ptr(FfiEntity(1), TYPE_ID, &mut view) };
    assert_eq!(status, StatusCode::InternalError);
    assert!(
        view.base.is_null(),
        "no-world path still yields a null pointer"
    );
}

#[test]
fn blob_ptr_and_epoch_are_stable_across_a_deferred_window() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    world.insert_resource(empty_blob_field_map(8, 8));
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );

    let mut view = zeroed_view();
    assert_eq!(
        unsafe { acacia_script_get_blob_ptr(entity, TYPE_ID, &mut view) },
        StatusCode::Ok
    );
    let epoch0 = view.epoch;
    let ptr0 = view.base;
    assert!(!ptr0.is_null());

    // Open a deferred window: a structural despawn issued now is only buffered,
    // not executed, so no component storage can move under the held pointer.
    script_commands::enter_deferred();
    script_commands::push_command(script_commands::CoreCommand::Despawn(
        acacia_core::Entity::from(entity),
    ));

    // Throughout the window the epoch holds and re-fetching returns the same
    // pointer -- exactly the invariant the woven field accessor caches against.
    let mut view_mid = zeroed_view();
    assert_eq!(
        unsafe { acacia_script_get_blob_ptr(entity, TYPE_ID, &mut view_mid) },
        StatusCode::Ok
    );
    assert_eq!(
        view_mid.epoch, epoch0,
        "no structural op executed inside the deferred window"
    );
    assert_eq!(
        view_mid.base, ptr0,
        "the pointer stays put across the window"
    );

    // Close the window and flush: the buffered despawn now runs and bumps the epoch.
    script_commands::exit_deferred();
    clear_world_ptr();
    script_commands::flush_core_commands(&mut world);
    assert!(
        world.structural_epoch() > epoch0,
        "flushing the deferred despawn advances the epoch"
    );

    // The cached pointer is now stale; a fresh fetch reports the dead entity
    // instead of handing back the freed storage.
    set_world_ptr(&mut world as *mut World);
    let mut view_after = zeroed_view();
    assert_eq!(
        unsafe { acacia_script_get_blob_ptr(entity, TYPE_ID, &mut view_after) },
        StatusCode::EntityDead
    );

    clear_world_ptr();
}

// --- Script handle lookup (`acacia_script_collect_handles`) ---
//
// The native lookup that replaced the managed `ManagedComponentStore`: it reads
// each attached script's managed GC handle straight from its ECS `ScriptSlot`, so
// a script is findable the instant its slot exists. These tests pin the FFI's
// found-after-attach, dispatch ordering, clone re-shell, despawn, off-thread, and
// two-call contract behaviors that the managed `ScriptLookup` builds on.

fn register_named_type(type_id: FfiScriptTypeId, name: &str) -> StatusCode {
    unsafe { acacia_script_register_type(type_id, name.as_ptr(), name.len() as i32, 0xFF) }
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

// --- Woven single-dimension array element FFI --------------------------------

fn i32_array_payload(values: &[i32]) -> Vec<u8> {
    let mut payload = (values.len() as i32).to_le_bytes().to_vec();
    for v in values {
        payload.extend_from_slice(&v.to_le_bytes());
    }
    payload
}

fn setup_sequence_world() -> World {
    let mut world = setup_world();
    world.insert_resource(FieldMapResource::from_entries(vec![FieldBlobEntry {
        type_id: TYPE_ID.0,
        type_aliases: vec![],
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![
            DynamicFieldEntry {
                kind: DynamicFieldKind::Array,
                element_tag: DYNAMIC_TAG_I32,
                key_tag: 0,
                value_tag: 0,
                name: "Scores".to_owned(),
                aliases: vec![],
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            },
            DynamicFieldEntry {
                kind: DynamicFieldKind::List,
                element_tag: DYNAMIC_TAG_I32,
                key_tag: 0,
                value_tag: 0,
                name: "Values".to_owned(),
                aliases: vec![],
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            },
        ],
        default_blob: Vec::new(),
        dynamic_defaults: Vec::new(),
    }]));
    world
}

/// Store a raw dynamic-field payload the way the whole-array setter (or TOML
/// seeding) would, so the element accessors can operate on it.
fn seed_dynamic_payload(entity: FfiEntity, field: &str, payload: &[u8]) {
    let status = unsafe {
        acacia_script_set_dynamic_field(
            entity,
            TYPE_ID,
            field.as_ptr(),
            field.len() as i32,
            DynamicFieldEncoding::Binary as u8,
            payload.as_ptr(),
            payload.len() as i32,
        )
    };
    assert_eq!(status, StatusCode::Ok);
}

fn get_array_length(entity: FfiEntity, field: &str) -> (StatusCode, i32) {
    let mut len = i32::MIN;
    let status = unsafe {
        acacia_script_get_array_length(
            entity,
            TYPE_ID,
            field.as_ptr(),
            field.len() as i32,
            &mut len,
        )
    };
    (status, len)
}

/// Two-call get of one element's raw bytes.
fn get_array_element(
    entity: FfiEntity,
    field: &str,
    index: i32,
    element_tag: u8,
) -> (StatusCode, Vec<u8>) {
    let mut required = 0i32;
    let status = unsafe {
        acacia_script_get_array_element(
            entity,
            TYPE_ID,
            field.as_ptr(),
            field.len() as i32,
            index,
            element_tag,
            std::ptr::null_mut(),
            0,
            &mut required,
        )
    };
    if status != StatusCode::Ok {
        return (status, Vec::new());
    }
    let mut out = vec![0u8; required as usize];
    let status = unsafe {
        acacia_script_get_array_element(
            entity,
            TYPE_ID,
            field.as_ptr(),
            field.len() as i32,
            index,
            element_tag,
            out.as_mut_ptr(),
            out.len() as i32,
            &mut required,
        )
    };
    (status, out)
}

#[test]
fn array_element_get_set_length_round_trip_for_attached_script() {
    let mut world = setup_sequence_world();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );

    // Seed a three-element int[] the way a whole-array write / TOML seed would.
    seed_dynamic_payload(entity, "Scores", &i32_array_payload(&[10, 20, 30]));

    // Length reads through the native payload.
    assert_eq!(get_array_length(entity, "Scores"), (StatusCode::Ok, 3));

    // Element read returns the raw LE bytes of the element.
    let (status, bytes) = get_array_element(entity, "Scores", 1, DYNAMIC_TAG_I32);
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(bytes, 20i32.to_le_bytes().to_vec());

    // Element write replaces just that element; the count is unchanged and the
    // change stamp advances.
    let before = world
        .get_component::<DynamicScriptFields>(acacia_core::Entity::from(entity))
        .and_then(|f| f.get_version(TYPE_ID.0, "Scores"))
        .unwrap();
    let new_value = 99i32.to_le_bytes();
    let status = unsafe {
        acacia_script_set_array_element(
            entity,
            TYPE_ID,
            "Scores".as_ptr(),
            "Scores".len() as i32,
            1,
            DYNAMIC_TAG_I32,
            new_value.as_ptr(),
            new_value.len() as i32,
        )
    };
    assert_eq!(status, StatusCode::Ok);

    assert_eq!(get_array_length(entity, "Scores"), (StatusCode::Ok, 3));
    let (status, bytes) = get_array_element(entity, "Scores", 1, DYNAMIC_TAG_I32);
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(bytes, 99i32.to_le_bytes().to_vec());
    // Neighbours are untouched.
    assert_eq!(
        get_array_element(entity, "Scores", 0, DYNAMIC_TAG_I32).1,
        10i32.to_le_bytes().to_vec()
    );
    assert_eq!(
        get_array_element(entity, "Scores", 2, DYNAMIC_TAG_I32).1,
        30i32.to_le_bytes().to_vec()
    );

    let after = world
        .get_component::<DynamicScriptFields>(acacia_core::Entity::from(entity))
        .and_then(|f| f.get_version(TYPE_ID.0, "Scores"))
        .unwrap();
    assert!(after > before, "an element write must restamp the field");

    clear_world_ptr();
}

#[test]
fn array_length_is_negative_one_for_absent_or_null_array() {
    let mut world = setup_sequence_world();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );

    // Absent field: attached but never assigned -> null reference (-1 length).
    assert_eq!(get_array_length(entity, "Scores"), (StatusCode::Ok, -1));
    // Reading an element of a null array is a null reference, not an OOR.
    let (status, _) = get_array_element(entity, "Scores", 0, DYNAMIC_TAG_I32);
    assert_eq!(status, StatusCode::ComponentNotFound);

    // Explicit stored null collection (count -1) reads the same way.
    seed_dynamic_payload(entity, "Scores", &(-1i32).to_le_bytes());
    assert_eq!(get_array_length(entity, "Scores"), (StatusCode::Ok, -1));
    let (status, _) = get_array_element(entity, "Scores", 0, DYNAMIC_TAG_I32);
    assert_eq!(status, StatusCode::ComponentNotFound);

    // An empty (non-null) array is length 0 and distinct from null.
    seed_dynamic_payload(entity, "Scores", &i32_array_payload(&[]));
    assert_eq!(get_array_length(entity, "Scores"), (StatusCode::Ok, 0));

    clear_world_ptr();
}

#[test]
fn array_element_out_of_range_is_invalid_argument() {
    let mut world = setup_sequence_world();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );

    seed_dynamic_payload(entity, "Scores", &i32_array_payload(&[10, 20]));

    // Past the end -> IndexOutOfRange signal.
    assert_eq!(
        get_array_element(entity, "Scores", 2, DYNAMIC_TAG_I32).0,
        StatusCode::InvalidArgument
    );
    let new_value = 0i32.to_le_bytes();
    let status = unsafe {
        acacia_script_set_array_element(
            entity,
            TYPE_ID,
            "Scores".as_ptr(),
            "Scores".len() as i32,
            2,
            DYNAMIC_TAG_I32,
            new_value.as_ptr(),
            new_value.len() as i32,
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);

    clear_world_ptr();
}

#[test]
fn array_element_access_requires_attached_script() {
    let mut world = setup_sequence_world();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    // No attach: a hard access failure, distinct from a null array.
    assert_eq!(
        get_array_length(entity, "Scores"),
        (StatusCode::ScriptNotFound, i32::MIN)
    );

    clear_world_ptr();
}

#[test]
fn attach_hydrates_and_reads_int_array_elements() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let scores_field = DynamicFieldEntry {
        kind: DynamicFieldKind::Array,
        element_tag: DYNAMIC_TAG_I32,
        key_tag: 0,
        value_tag: 0,
        name: "Scores".to_string(),
        aliases: vec![],
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    world.insert_resource(FieldMapResource::from_entries(vec![FieldBlobEntry {
        type_id: TYPE_ID.0,
        type_aliases: vec![],
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![scores_field],
        default_blob: Vec::new(),
        dynamic_defaults: Vec::new(),
    }]));

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let entity = acacia_entity_create();
    let mut pending = PendingScriptFields::default();
    pending
        .scripts
        .insert("TestScript".to_string(), b"Scores = [4, 5, 6]\n".to_vec());
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    world.add_component(acacia_core::Entity::from(entity), pending);

    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );

    // The TOML-authored array seeds and reads back element-wise through the same
    // native path a runtime write uses.
    assert_eq!(get_array_length(entity, "Scores"), (StatusCode::Ok, 3));
    assert_eq!(
        get_array_element(entity, "Scores", 0, DYNAMIC_TAG_I32).1,
        4i32.to_le_bytes().to_vec()
    );
    assert_eq!(
        get_array_element(entity, "Scores", 2, DYNAMIC_TAG_I32).1,
        6i32.to_le_bytes().to_vec()
    );

    clear_world_ptr();
}

// --- Woven List<T> structural (grow/shrink) FFI ------------------------------

/// Insert an already-encoded `i32` element at `index` (or `-1` to append).
fn list_insert_i32(entity: FfiEntity, field: &str, index: i32, value: i32) -> StatusCode {
    let data = value.to_le_bytes();
    unsafe {
        acacia_script_list_insert_element(
            entity,
            TYPE_ID,
            field.as_ptr(),
            field.len() as i32,
            index,
            DYNAMIC_TAG_I32,
            data.as_ptr(),
            data.len() as i32,
        )
    }
}

fn list_remove(entity: FfiEntity, field: &str, index: i32) -> StatusCode {
    unsafe {
        acacia_script_list_remove_element(
            entity,
            TYPE_ID,
            field.as_ptr(),
            field.len() as i32,
            index,
            DYNAMIC_TAG_I32,
        )
    }
}

#[test]
fn list_insert_grows_and_restamps() {
    let mut world = setup_sequence_world();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );

    seed_dynamic_payload(entity, "Values", &i32_array_payload(&[10, 20, 30]));

    let before = world
        .get_component::<DynamicScriptFields>(acacia_core::Entity::from(entity))
        .and_then(|f| f.get_version(TYPE_ID.0, "Values"))
        .unwrap();

    // Insert in the middle shifts the tail and grows the count.
    assert_eq!(list_insert_i32(entity, "Values", 1, 99), StatusCode::Ok);
    assert_eq!(get_array_length(entity, "Values"), (StatusCode::Ok, 4));
    assert_eq!(
        get_array_element(entity, "Values", 1, DYNAMIC_TAG_I32).1,
        99i32.to_le_bytes().to_vec()
    );
    assert_eq!(
        get_array_element(entity, "Values", 2, DYNAMIC_TAG_I32).1,
        20i32.to_le_bytes().to_vec()
    );

    // The append sentinel (-1) adds at the end (List<T>.Add).
    assert_eq!(list_insert_i32(entity, "Values", -1, 77), StatusCode::Ok);
    assert_eq!(get_array_length(entity, "Values"), (StatusCode::Ok, 5));
    assert_eq!(
        get_array_element(entity, "Values", 4, DYNAMIC_TAG_I32).1,
        77i32.to_le_bytes().to_vec()
    );

    let after = world
        .get_component::<DynamicScriptFields>(acacia_core::Entity::from(entity))
        .and_then(|f| f.get_version(TYPE_ID.0, "Values"))
        .unwrap();
    assert!(after > before, "a structural insert must restamp the field");

    clear_world_ptr();
}

#[test]
fn list_remove_shrinks_and_restamps() {
    let mut world = setup_sequence_world();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );

    seed_dynamic_payload(entity, "Values", &i32_array_payload(&[10, 20, 30]));

    assert_eq!(list_remove(entity, "Values", 1), StatusCode::Ok);
    assert_eq!(get_array_length(entity, "Values"), (StatusCode::Ok, 2));
    assert_eq!(
        get_array_element(entity, "Values", 0, DYNAMIC_TAG_I32).1,
        10i32.to_le_bytes().to_vec()
    );
    assert_eq!(
        get_array_element(entity, "Values", 1, DYNAMIC_TAG_I32).1,
        30i32.to_le_bytes().to_vec()
    );

    // Removing to empty leaves a present (non-null) empty list.
    assert_eq!(list_remove(entity, "Values", 0), StatusCode::Ok);
    assert_eq!(list_remove(entity, "Values", 0), StatusCode::Ok);
    assert_eq!(get_array_length(entity, "Values"), (StatusCode::Ok, 0));

    clear_world_ptr();
}

#[test]
fn list_structural_ops_reject_null_and_out_of_range() {
    let mut world = setup_sequence_world();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );

    // Absent field: inserting/removing through a null list is a null reference.
    assert_eq!(
        list_insert_i32(entity, "Values", 0, 1),
        StatusCode::ComponentNotFound
    );
    assert_eq!(
        list_remove(entity, "Values", 0),
        StatusCode::ComponentNotFound
    );

    // Stored null collection reads the same way.
    seed_dynamic_payload(entity, "Values", &(-1i32).to_le_bytes());
    assert_eq!(
        list_insert_i32(entity, "Values", 0, 1),
        StatusCode::ComponentNotFound
    );

    // Present list: an index past the append boundary / count is out of range.
    seed_dynamic_payload(entity, "Values", &i32_array_payload(&[10, 20]));
    assert_eq!(
        list_insert_i32(entity, "Values", 3, 1),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        list_remove(entity, "Values", 2),
        StatusCode::InvalidArgument
    );
    // The append boundary itself (index == count) is valid.
    assert_eq!(list_insert_i32(entity, "Values", 2, 1), StatusCode::Ok);

    clear_world_ptr();
}

#[test]
fn list_structural_ops_are_per_entity_independent() {
    // Clone independence at the storage layer: each entity owns its
    // DynamicScriptFields payload, so growing one entity's list leaves another
    // entity's identically-seeded list untouched. A runtime clone is just another
    // entity with its own deep-copied DynamicScriptFields, so the same isolation
    // holds across a clone -- there is no shared managed backing list to alias.
    let mut world = setup_sequence_world();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let a = acacia_entity_create();
    let b = acacia_entity_create();
    assert_eq!(acacia_script_attach(a, TYPE_ID, GC_HANDLE), StatusCode::Ok);
    assert_eq!(
        acacia_script_attach(b, TYPE_ID, FfiGCHandle(0xBEEF)),
        StatusCode::Ok
    );

    seed_dynamic_payload(a, "Values", &i32_array_payload(&[10, 20]));
    seed_dynamic_payload(b, "Values", &i32_array_payload(&[10, 20]));

    // Grow A only.
    assert_eq!(list_insert_i32(a, "Values", -1, 30), StatusCode::Ok);
    assert_eq!(get_array_length(a, "Values"), (StatusCode::Ok, 3));

    // B is untouched: the length and contents it was seeded with.
    assert_eq!(get_array_length(b, "Values"), (StatusCode::Ok, 2));
    assert_eq!(
        get_array_element(b, "Values", 1, DYNAMIC_TAG_I32).1,
        20i32.to_le_bytes().to_vec()
    );

    // Shrinking B likewise does not touch A.
    assert_eq!(list_remove(b, "Values", 0), StatusCode::Ok);
    assert_eq!(get_array_length(b, "Values"), (StatusCode::Ok, 1));
    assert_eq!(get_array_length(a, "Values"), (StatusCode::Ok, 3));

    clear_world_ptr();
}

#[test]
fn attach_hydrates_toml_list_and_grows_it() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    // A List<int> field. The dynamic TOML->binary seed is byte-identical to an
    // array's (Array | List share one wire format), so an existing authored
    // `.node` needs no migration to drive the woven list.
    let values_field = DynamicFieldEntry {
        kind: DynamicFieldKind::List,
        element_tag: DYNAMIC_TAG_I32,
        key_tag: 0,
        value_tag: 0,
        name: "Values".to_string(),
        aliases: vec![],
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    world.insert_resource(FieldMapResource::from_entries(vec![FieldBlobEntry {
        type_id: TYPE_ID.0,
        type_aliases: vec![],
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![values_field],
        default_blob: Vec::new(),
        dynamic_defaults: Vec::new(),
    }]));

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let entity = acacia_entity_create();
    let mut pending = PendingScriptFields::default();
    pending
        .scripts
        .insert("TestScript".to_string(), b"Values = [1, 2]\n".to_vec());
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    world.add_component(acacia_core::Entity::from(entity), pending);

    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );

    // The TOML-authored list seeds present (length 2), then grows and shrinks
    // through the same native payload the element accessors read.
    assert_eq!(get_array_length(entity, "Values"), (StatusCode::Ok, 2));
    assert_eq!(list_insert_i32(entity, "Values", -1, 3), StatusCode::Ok);
    assert_eq!(get_array_length(entity, "Values"), (StatusCode::Ok, 3));
    assert_eq!(
        get_array_element(entity, "Values", 2, DYNAMIC_TAG_I32).1,
        3i32.to_le_bytes().to_vec()
    );
    assert_eq!(list_remove(entity, "Values", 0), StatusCode::Ok);
    assert_eq!(
        get_array_element(entity, "Values", 0, DYNAMIC_TAG_I32).1,
        2i32.to_le_bytes().to_vec()
    );

    clear_world_ptr();
}

#[test]
fn sequence_ffi_rejects_field_kind_and_math_element_tag_skew() {
    fn vector_payload(values: &[f32]) -> Vec<u8> {
        let mut payload = 1i32.to_le_bytes().to_vec();
        for value in values {
            payload.extend_from_slice(&value.to_le_bytes());
        }
        payload
    }

    let mut world = setup_world();
    world.insert_resource(FieldMapResource::from_entries(vec![FieldBlobEntry {
        type_id: TYPE_ID.0,
        type_aliases: vec![],
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![
            DynamicFieldEntry {
                kind: DynamicFieldKind::List,
                element_tag: DYNAMIC_TAG_VECTOR3,
                key_tag: 0,
                value_tag: 0,
                name: "Positions".to_owned(),
                aliases: vec![],
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            },
            DynamicFieldEntry {
                kind: DynamicFieldKind::Array,
                element_tag: DYNAMIC_TAG_VECTOR3,
                key_tag: 0,
                value_tag: 0,
                name: "FixedPositions".to_owned(),
                aliases: vec![],
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            },
            DynamicFieldEntry {
                kind: DynamicFieldKind::Dictionary,
                element_tag: 0,
                key_tag: DYNAMIC_TAG_VECTOR2,
                value_tag: DYNAMIC_TAG_I32,
                name: "Lookup".to_owned(),
                aliases: vec![],
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            },
        ],
        default_blob: Vec::new(),
        dynamic_defaults: Vec::new(),
    }]));
    set_world_ptr(&mut world as *mut World);

    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );

    let vector3 = vector_payload(&[1.0, 2.0, 3.0]);
    seed_dynamic_payload(entity, "Positions", &vector3);
    seed_dynamic_payload(entity, "FixedPositions", &vector3);
    assert_eq!(get_array_length(entity, "Positions"), (StatusCode::Ok, 1));

    assert_eq!(
        get_array_element(entity, "Positions", 0, DYNAMIC_TAG_VECTOR2).0,
        StatusCode::InvalidArgument
    );
    let vector2 = [9.0f32, 8.0]
        .into_iter()
        .flat_map(f32::to_le_bytes)
        .collect::<Vec<_>>();
    let status = unsafe {
        acacia_script_set_array_element(
            entity,
            TYPE_ID,
            "Positions".as_ptr(),
            "Positions".len() as i32,
            0,
            DYNAMIC_TAG_VECTOR2,
            vector2.as_ptr(),
            vector2.len() as i32,
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);

    let status = unsafe {
        acacia_script_list_insert_element(
            entity,
            TYPE_ID,
            "Positions".as_ptr(),
            "Positions".len() as i32,
            -1,
            DYNAMIC_TAG_VECTOR2,
            vector2.as_ptr(),
            vector2.len() as i32,
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);
    let status = unsafe {
        acacia_script_list_remove_element(
            entity,
            TYPE_ID,
            "Positions".as_ptr(),
            "Positions".len() as i32,
            0,
            DYNAMIC_TAG_VECTOR2,
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);

    let vector3_element = &vector3[4..];
    let status = unsafe {
        acacia_script_list_insert_element(
            entity,
            TYPE_ID,
            "FixedPositions".as_ptr(),
            "FixedPositions".len() as i32,
            -1,
            DYNAMIC_TAG_VECTOR3,
            vector3_element.as_ptr(),
            vector3_element.len() as i32,
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);
    let status = unsafe {
        acacia_script_list_remove_element(
            entity,
            TYPE_ID,
            "FixedPositions".as_ptr(),
            "FixedPositions".len() as i32,
            0,
            DYNAMIC_TAG_VECTOR3,
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(
        get_array_length(entity, "Lookup"),
        (StatusCode::InvalidArgument, i32::MIN)
    );
    assert_eq!(
        get_array_length(entity, "Missing"),
        (StatusCode::InvalidArgument, i32::MIN)
    );

    let stored = world
        .get_component::<DynamicScriptFields>(acacia_core::Entity::from(entity))
        .and_then(|fields| fields.get(TYPE_ID.0, "Positions"))
        .expect("failed skew operations must leave the list payload present");
    assert_eq!(stored.bytes, vector3);

    clear_world_ptr();
}

// --- Indexed Dictionary/HashSet FFI -----------------------------------------

fn collection_field(
    name: &str,
    kind: DynamicFieldKind,
    element_tag: u8,
    key_tag: u8,
    value_tag: u8,
) -> DynamicFieldEntry {
    DynamicFieldEntry {
        kind,
        element_tag,
        key_tag,
        value_tag,
        name: name.to_owned(),
        aliases: vec![],
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    }
}

fn install_collection_field_map(world: &mut World, fields: Vec<DynamicFieldEntry>) {
    let mut map = FieldMapResource::from_entries(vec![FieldBlobEntry {
        type_id: TYPE_ID.0,
        type_aliases: vec![],
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: fields,
        default_blob: Vec::new(),
        dynamic_defaults: Vec::new(),
    }]);
    map.register_name("TestScript".to_owned(), TYPE_ID.0);
    world.insert_resource(map);
}

fn encoded_string(value: Option<&str>) -> Vec<u8> {
    let Some(value) = value else {
        return (-1i32).to_le_bytes().to_vec();
    };
    let mut bytes = (value.len() as i32).to_le_bytes().to_vec();
    bytes.extend_from_slice(value.as_bytes());
    bytes
}

fn dictionary_i32_string_payload(values: &[(i32, Option<&str>)]) -> Vec<u8> {
    let mut payload = (values.len() as i32).to_le_bytes().to_vec();
    for (key, value) in values {
        payload.extend_from_slice(&key.to_le_bytes());
        payload.extend_from_slice(&encoded_string(*value));
    }
    payload
}

#[test]
fn attach_hydrates_canonical_dictionary_rows_and_round_trips_nested_null_marker() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);

    let names_field = collection_field(
        "Names",
        DynamicFieldKind::Dictionary,
        0,
        DYNAMIC_TAG_STRING,
        DYNAMIC_TAG_STRING,
    );
    install_collection_field_map(&mut world, vec![names_field.clone()]);
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);

    let entity = acacia_entity_create();
    let authored = br#"Names = [
    { Key = "beta", Value = "two" },
    { Key = "alpha", Value = { __acacia_null = true } },
]
"#;
    let mut pending = PendingScriptFields::default();
    pending
        .scripts
        .insert("TestScript".to_owned(), authored.to_vec());
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    world.add_component(acacia_core::Entity::from(entity), pending);

    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );

    let dynamic_fields = world
        .get_component::<DynamicScriptFields>(acacia_core::Entity::from(entity))
        .expect("dictionary hydration should attach dynamic fields");
    let stored = dynamic_fields
        .get(TYPE_ID.0, "Names")
        .expect("authored dictionary should be materialized");
    assert_eq!(stored.encoding, DynamicFieldEncoding::Binary);

    let mut expected_payload = 2i32.to_le_bytes().to_vec();
    expected_payload.extend_from_slice(&encoded_string(Some("beta")));
    expected_payload.extend_from_slice(&encoded_string(Some("two")));
    expected_payload.extend_from_slice(&encoded_string(Some("alpha")));
    expected_payload.extend_from_slice(&encoded_string(None));
    assert_eq!(stored.bytes, expected_payload);

    let row = |key: &str, value: toml::Value| {
        let mut table = toml::Table::new();
        table.insert("Key".to_owned(), toml::Value::String(key.to_owned()));
        table.insert("Value".to_owned(), value);
        toml::Value::Table(table)
    };
    let mut null_marker = toml::Table::new();
    null_marker.insert("__acacia_null".to_owned(), toml::Value::Boolean(true));
    let expected_toml = toml::Value::Array(vec![
        row("beta", toml::Value::String("two".to_owned())),
        row("alpha", toml::Value::Table(null_marker)),
    ]);
    assert_eq!(
        dynamic_binary_to_toml(&stored.bytes, &names_field),
        Some(expected_toml)
    );

    clear_world_ptr();
}

fn dictionary_count(
    entity: FfiEntity,
    field: &str,
    key_tag: u8,
    value_tag: u8,
) -> (StatusCode, i32) {
    let mut count = -99;
    let status = unsafe {
        acacia_script_dictionary_get_count(
            entity,
            TYPE_ID,
            field.as_ptr(),
            field.len() as i32,
            key_tag,
            value_tag,
            &mut count,
        )
    };
    (status, count)
}

fn dictionary_try_get(
    entity: FfiEntity,
    field: &str,
    key_tag: u8,
    value_tag: u8,
    key: &[u8],
) -> (StatusCode, bool, Vec<u8>) {
    let mut required = -1;
    let mut found = FfiBool::FALSE;
    let mut status = unsafe {
        acacia_script_dictionary_try_get(
            entity,
            TYPE_ID,
            field.as_ptr(),
            field.len() as i32,
            key_tag,
            value_tag,
            key.as_ptr(),
            key.len() as i32,
            std::ptr::null_mut(),
            0,
            &mut required,
            &mut found,
        )
    };
    if status != StatusCode::Ok || !bool::from(found) {
        return (status, bool::from(found), Vec::new());
    }

    let mut value = vec![0; required as usize];
    status = unsafe {
        acacia_script_dictionary_try_get(
            entity,
            TYPE_ID,
            field.as_ptr(),
            field.len() as i32,
            key_tag,
            value_tag,
            key.as_ptr(),
            key.len() as i32,
            value.as_mut_ptr(),
            value.len() as i32,
            &mut required,
            &mut found,
        )
    };
    (status, bool::from(found), value)
}

fn dictionary_upsert(
    entity: FfiEntity,
    field: &str,
    key_tag: u8,
    value_tag: u8,
    key: &[u8],
    value: &[u8],
    add_only: bool,
) -> (StatusCode, bool) {
    let mut inserted = FfiBool::FALSE;
    let status = unsafe {
        acacia_script_dictionary_upsert(
            entity,
            TYPE_ID,
            field.as_ptr(),
            field.len() as i32,
            key_tag,
            value_tag,
            key.as_ptr(),
            key.len() as i32,
            value.as_ptr(),
            value.len() as i32,
            FfiBool::from(add_only),
            &mut inserted,
        )
    };
    (status, bool::from(inserted))
}

fn dictionary_remove_key(
    entity: FfiEntity,
    field: &str,
    key_tag: u8,
    value_tag: u8,
    key: &[u8],
) -> (StatusCode, bool) {
    let mut removed = FfiBool::FALSE;
    let status = unsafe {
        acacia_script_dictionary_remove(
            entity,
            TYPE_ID,
            field.as_ptr(),
            field.len() as i32,
            key_tag,
            value_tag,
            key.as_ptr(),
            key.len() as i32,
            &mut removed,
        )
    };
    (status, bool::from(removed))
}

fn hash_set_membership_call(
    operation: unsafe extern "C" fn(
        FfiEntity,
        FfiScriptTypeId,
        *const u8,
        i32,
        u8,
        *const u8,
        i32,
        *mut FfiBool,
    ) -> StatusCode,
    entity: FfiEntity,
    field: &str,
    tag: u8,
    element: &[u8],
) -> (StatusCode, bool) {
    let mut result = FfiBool::FALSE;
    let status = unsafe {
        operation(
            entity,
            TYPE_ID,
            field.as_ptr(),
            field.len() as i32,
            tag,
            element.as_ptr(),
            element.len() as i32,
            &mut result,
        )
    };
    (status, bool::from(result))
}

#[test]
fn dictionary_ffi_lookup_upsert_remove_enumerate_clear_and_restamp() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);
    install_collection_field_map(
        &mut world,
        vec![collection_field(
            "Names",
            DynamicFieldKind::Dictionary,
            0,
            DYNAMIC_TAG_I32,
            DYNAMIC_TAG_STRING,
        )],
    );
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    seed_dynamic_payload(
        entity,
        "Names",
        &dictionary_i32_string_payload(&[(1, Some("one")), (2, None)]),
    );

    assert_eq!(
        dictionary_count(entity, "Names", DYNAMIC_TAG_I32, DYNAMIC_TAG_STRING),
        (StatusCode::Ok, 2)
    );
    let (status, found, value) = dictionary_try_get(
        entity,
        "Names",
        DYNAMIC_TAG_I32,
        DYNAMIC_TAG_STRING,
        &1i32.to_le_bytes(),
    );
    assert_eq!(status, StatusCode::Ok);
    assert!(found);
    assert_eq!(value, encoded_string(Some("one")));
    assert!(
        !dictionary_try_get(
            entity,
            "Names",
            DYNAMIC_TAG_I32,
            DYNAMIC_TAG_STRING,
            &99i32.to_le_bytes(),
        )
        .1
    );

    let e = acacia_core::Entity::from(entity);
    let before = world
        .get_component::<DynamicScriptFields>(e)
        .unwrap()
        .get_version(TYPE_ID.0, "Names")
        .unwrap();
    assert_eq!(
        dictionary_upsert(
            entity,
            "Names",
            DYNAMIC_TAG_I32,
            DYNAMIC_TAG_STRING,
            &1i32.to_le_bytes(),
            &encoded_string(Some("uno")),
            false,
        ),
        (StatusCode::Ok, false)
    );
    let replaced = world
        .get_component::<DynamicScriptFields>(e)
        .unwrap()
        .get_version(TYPE_ID.0, "Names")
        .unwrap();
    assert!(replaced > before);
    assert_eq!(
        dictionary_upsert(
            entity,
            "Names",
            DYNAMIC_TAG_I32,
            DYNAMIC_TAG_STRING,
            &1i32.to_le_bytes(),
            &encoded_string(Some("ignored")),
            true,
        ),
        (StatusCode::AlreadyExists, false)
    );
    assert_eq!(
        world
            .get_component::<DynamicScriptFields>(e)
            .unwrap()
            .get_version(TYPE_ID.0, "Names"),
        Some(replaced),
        "duplicate Add must not restamp"
    );

    assert_eq!(
        dictionary_upsert(
            entity,
            "Names",
            DYNAMIC_TAG_I32,
            DYNAMIC_TAG_STRING,
            &3i32.to_le_bytes(),
            &encoded_string(Some("three")),
            true,
        ),
        (StatusCode::Ok, true)
    );
    assert_eq!(
        dictionary_count(entity, "Names", DYNAMIC_TAG_I32, DYNAMIC_TAG_STRING).1,
        3
    );

    let mut key_len = 0;
    let mut value_len = 0;
    assert_eq!(
        unsafe {
            acacia_script_dictionary_get_entry(
                entity,
                TYPE_ID,
                b"Names".as_ptr(),
                5,
                DYNAMIC_TAG_I32,
                DYNAMIC_TAG_STRING,
                0,
                std::ptr::null_mut(),
                0,
                &mut key_len,
                std::ptr::null_mut(),
                0,
                &mut value_len,
            )
        },
        StatusCode::Ok
    );
    let mut key = vec![0; key_len as usize];
    let mut value = vec![0; value_len as usize];
    assert_eq!(
        unsafe {
            acacia_script_dictionary_get_entry(
                entity,
                TYPE_ID,
                b"Names".as_ptr(),
                5,
                DYNAMIC_TAG_I32,
                DYNAMIC_TAG_STRING,
                0,
                key.as_mut_ptr(),
                key.len() as i32,
                &mut key_len,
                value.as_mut_ptr(),
                value.len() as i32,
                &mut value_len,
            )
        },
        StatusCode::Ok
    );
    assert_eq!(key, 1i32.to_le_bytes());
    assert_eq!(value, encoded_string(Some("uno")));

    let version = world
        .get_component::<DynamicScriptFields>(e)
        .unwrap()
        .get_version(TYPE_ID.0, "Names")
        .unwrap();
    assert_eq!(
        dictionary_remove_key(
            entity,
            "Names",
            DYNAMIC_TAG_I32,
            DYNAMIC_TAG_STRING,
            &99i32.to_le_bytes(),
        ),
        (StatusCode::Ok, false)
    );
    assert_eq!(
        world
            .get_component::<DynamicScriptFields>(e)
            .unwrap()
            .get_version(TYPE_ID.0, "Names"),
        Some(version),
        "missing remove must not restamp"
    );
    assert!(
        dictionary_remove_key(
            entity,
            "Names",
            DYNAMIC_TAG_I32,
            DYNAMIC_TAG_STRING,
            &2i32.to_le_bytes(),
        )
        .1
    );

    assert_eq!(
        unsafe {
            acacia_script_dictionary_clear(
                entity,
                TYPE_ID,
                b"Names".as_ptr(),
                5,
                DYNAMIC_TAG_I32,
                DYNAMIC_TAG_STRING,
            )
        },
        StatusCode::Ok
    );
    assert_eq!(
        dictionary_count(entity, "Names", DYNAMIC_TAG_I32, DYNAMIC_TAG_STRING).1,
        0
    );
    let empty_version = world
        .get_component::<DynamicScriptFields>(e)
        .unwrap()
        .get_version(TYPE_ID.0, "Names")
        .unwrap();
    assert_eq!(
        unsafe {
            acacia_script_dictionary_clear(
                entity,
                TYPE_ID,
                b"Names".as_ptr(),
                5,
                DYNAMIC_TAG_I32,
                DYNAMIC_TAG_STRING,
            )
        },
        StatusCode::Ok
    );
    assert_eq!(
        world
            .get_component::<DynamicScriptFields>(e)
            .unwrap()
            .get_version(TYPE_ID.0, "Names"),
        Some(empty_version),
        "empty Clear must not restamp"
    );

    clear_world_ptr();
}

#[test]
fn hash_set_ffi_uses_managed_float_equality_and_mutation_stamps() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);
    install_collection_field_map(
        &mut world,
        vec![collection_field(
            "Weights",
            DynamicFieldKind::Set,
            DYNAMIC_TAG_F32,
            0,
            0,
        )],
    );
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );

    let nan = f32::from_bits(0x7fc0_0001);
    let mut payload = 2i32.to_le_bytes().to_vec();
    payload.extend_from_slice(&0.0f32.to_le_bytes());
    payload.extend_from_slice(&nan.to_le_bytes());
    seed_dynamic_payload(entity, "Weights", &payload);

    let contains = |value: f32| {
        hash_set_membership_call(
            acacia_script_hash_set_contains,
            entity,
            "Weights",
            DYNAMIC_TAG_F32,
            &value.to_le_bytes(),
        )
    };
    assert_eq!(contains(-0.0), (StatusCode::Ok, true));
    assert_eq!(
        contains(f32::from_bits(0x7fa0_1234)),
        (StatusCode::Ok, true),
        "all NaN bit patterns compare equal under Single.Equals"
    );

    let e = acacia_core::Entity::from(entity);
    let before = world
        .get_component::<DynamicScriptFields>(e)
        .unwrap()
        .get_version(TYPE_ID.0, "Weights")
        .unwrap();
    assert_eq!(
        hash_set_membership_call(
            acacia_script_hash_set_add,
            entity,
            "Weights",
            DYNAMIC_TAG_F32,
            &(-0.0f32).to_le_bytes(),
        ),
        (StatusCode::Ok, false)
    );
    assert_eq!(
        world
            .get_component::<DynamicScriptFields>(e)
            .unwrap()
            .get_version(TYPE_ID.0, "Weights"),
        Some(before)
    );
    assert_eq!(
        hash_set_membership_call(
            acacia_script_hash_set_add,
            entity,
            "Weights",
            DYNAMIC_TAG_F32,
            &1.5f32.to_le_bytes(),
        ),
        (StatusCode::Ok, true)
    );
    let added = world
        .get_component::<DynamicScriptFields>(e)
        .unwrap()
        .get_version(TYPE_ID.0, "Weights")
        .unwrap();
    assert!(added > before);
    assert_eq!(
        hash_set_membership_call(
            acacia_script_hash_set_remove,
            entity,
            "Weights",
            DYNAMIC_TAG_F32,
            &7.0f32.to_le_bytes(),
        ),
        (StatusCode::Ok, false)
    );
    assert_eq!(
        world
            .get_component::<DynamicScriptFields>(e)
            .unwrap()
            .get_version(TYPE_ID.0, "Weights"),
        Some(added)
    );

    let mut count = -1;
    assert_eq!(
        unsafe {
            acacia_script_hash_set_get_count(
                entity,
                TYPE_ID,
                b"Weights".as_ptr(),
                7,
                DYNAMIC_TAG_F32,
                &mut count,
            )
        },
        StatusCode::Ok
    );
    assert_eq!(count, 3);
    let mut element_len = 0;
    assert_eq!(
        unsafe {
            acacia_script_hash_set_get_element(
                entity,
                TYPE_ID,
                b"Weights".as_ptr(),
                7,
                DYNAMIC_TAG_F32,
                2,
                std::ptr::null_mut(),
                0,
                &mut element_len,
            )
        },
        StatusCode::Ok
    );
    let mut element = vec![0; element_len as usize];
    assert_eq!(
        unsafe {
            acacia_script_hash_set_get_element(
                entity,
                TYPE_ID,
                b"Weights".as_ptr(),
                7,
                DYNAMIC_TAG_F32,
                2,
                element.as_mut_ptr(),
                element.len() as i32,
                &mut element_len,
            )
        },
        StatusCode::Ok
    );
    assert_eq!(element, 1.5f32.to_le_bytes());
    assert_eq!(
        unsafe {
            acacia_script_hash_set_clear(entity, TYPE_ID, b"Weights".as_ptr(), 7, DYNAMIC_TAG_F32)
        },
        StatusCode::Ok
    );

    clear_world_ptr();
}

#[test]
fn collection_ffi_hydrates_string_and_reference_toml_and_rejects_bad_shapes() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);
    install_collection_field_map(
        &mut world,
        vec![
            collection_field(
                "Aliases",
                DynamicFieldKind::Dictionary,
                0,
                DYNAMIC_TAG_STRING,
                FIELD_TAG_NODE_REF,
            ),
            collection_field("Targets", DynamicFieldKind::Set, FIELD_TAG_NODE_REF, 0, 0),
            collection_field(
                "Broken",
                DynamicFieldKind::Dictionary,
                0,
                DYNAMIC_TAG_I32,
                DYNAMIC_TAG_I32,
            ),
        ],
    );
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    let target = uuid::Uuid::parse_str("01234567-89ab-cdef-0123-456789abcdef").unwrap();
    let mut pending = PendingScriptFields::default();
    pending.scripts.insert(
        "TestScript".to_owned(),
        format!(
            "Aliases = [{{ Key = \"boss\", Value = \"{target}\" }}]\nTargets = [\"{target}\", \"\"]\n"
        )
        .into_bytes(),
    );
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    world.add_component(acacia_core::Entity::from(entity), pending);
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );

    let (status, found, value) = dictionary_try_get(
        entity,
        "Aliases",
        DYNAMIC_TAG_STRING,
        FIELD_TAG_NODE_REF,
        &encoded_string(Some("boss")),
    );
    assert_eq!(status, StatusCode::Ok);
    assert!(found);
    assert_eq!(value, target.as_bytes());
    assert_eq!(
        hash_set_membership_call(
            acacia_script_hash_set_contains,
            entity,
            "Targets",
            FIELD_TAG_NODE_REF,
            target.as_bytes(),
        ),
        (StatusCode::Ok, true)
    );
    assert_eq!(
        hash_set_membership_call(
            acacia_script_hash_set_contains,
            entity,
            "Targets",
            FIELD_TAG_NODE_REF,
            &[0; 16],
        ),
        (StatusCode::Ok, true)
    );

    // A wrong caller tag is rejected against the field map before walking bytes.
    assert_eq!(
        dictionary_count(entity, "Aliases", DYNAMIC_TAG_I32, FIELD_TAG_NODE_REF).0,
        StatusCode::InvalidArgument
    );

    seed_dynamic_payload(entity, "Broken", &[1, 0, 0, 0, 1]);
    assert_eq!(
        dictionary_count(entity, "Broken", DYNAMIC_TAG_I32, DYNAMIC_TAG_I32).0,
        StatusCode::InvalidArgument
    );
    seed_dynamic_payload(entity, "Broken", &(-1i32).to_le_bytes());
    assert_eq!(
        dictionary_count(entity, "Broken", DYNAMIC_TAG_I32, DYNAMIC_TAG_I32).0,
        StatusCode::ComponentNotFound
    );

    for invalid_toml in [
        "Targets = [\"not-a-uuid\"]\n",
        "Aliases = [{ Key = \"boss\", Value = \"not-a-uuid\" }]\n",
    ] {
        let invalid_entity = acacia_entity_create();
        let mut pending = PendingScriptFields::default();
        pending
            .scripts
            .insert("TestScript".to_owned(), invalid_toml.as_bytes().to_vec());
        world.add_component(acacia_core::Entity::from(invalid_entity), pending);
        assert_eq!(
            acacia_script_attach(invalid_entity, TYPE_ID, GC_HANDLE),
            StatusCode::InvalidArgument,
            "invalid collection references must fail strict authored TOML hydration"
        );
    }

    clear_world_ptr();
}

fn aggregate_test_layout() -> Vec<AggregateLeaf> {
    vec![
        AggregateLeaf {
            path: "Weight".to_owned(),
            tag: DYNAMIC_TAG_F32,
            aliases: vec![],
        },
        AggregateLeaf {
            path: "Enabled".to_owned(),
            tag: DYNAMIC_TAG_BOOL,
            aliases: vec![],
        },
        AggregateLeaf {
            path: "Label".to_owned(),
            tag: DYNAMIC_TAG_STRING,
            aliases: vec![],
        },
    ]
}

fn aggregate_test_payload(float_bits: u32, enabled: u8, string_len: i32, text: &[u8]) -> Vec<u8> {
    let mut body = float_bits.to_le_bytes().to_vec();
    body.push(enabled);
    body.extend_from_slice(&string_len.to_le_bytes());
    body.extend_from_slice(text);
    let mut payload = (body.len() as i32).to_le_bytes().to_vec();
    payload.extend_from_slice(&body);
    payload
}

fn set_dynamic_payload_ffi(entity: FfiEntity, field: &str, bytes: &[u8]) -> StatusCode {
    unsafe {
        acacia_script_set_dynamic_field(
            entity,
            TYPE_ID,
            field.as_ptr(),
            field.len() as i32,
            DynamicFieldEncoding::Binary as u8,
            bytes.as_ptr(),
            bytes.len() as i32,
        )
    }
}

#[test]
fn aggregate_ffi_rejects_corrupt_role_bodies_at_every_mutation_boundary() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);
    let layout = aggregate_test_layout();
    let mut array = collection_field(
        "ArrayValues",
        DynamicFieldKind::Array,
        DYNAMIC_TAG_AGGREGATE,
        0,
        0,
    );
    array.element_layout = layout.clone();
    let mut list = collection_field(
        "ListValues",
        DynamicFieldKind::List,
        DYNAMIC_TAG_AGGREGATE,
        0,
        0,
    );
    list.element_layout = layout.clone();
    let mut set = collection_field(
        "SetValues",
        DynamicFieldKind::Set,
        DYNAMIC_TAG_AGGREGATE,
        0,
        0,
    );
    set.element_layout = layout.clone();
    let mut value_map = collection_field(
        "ValueMap",
        DynamicFieldKind::Dictionary,
        0,
        DYNAMIC_TAG_I32,
        DYNAMIC_TAG_AGGREGATE,
    );
    value_map.value_layout = layout.clone();
    let mut key_map = collection_field(
        "KeyMap",
        DynamicFieldKind::Dictionary,
        0,
        DYNAMIC_TAG_AGGREGATE,
        DYNAMIC_TAG_I32,
    );
    key_map.key_layout = layout;
    install_collection_field_map(&mut world, vec![array, list, set, value_map, key_map]);
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );

    let canonical = aggregate_test_payload(0, 1, 2, b"ok");
    let mut one = 1i32.to_le_bytes().to_vec();
    one.extend_from_slice(&canonical);
    assert_eq!(
        set_dynamic_payload_ffi(entity, "ArrayValues", &one),
        StatusCode::Ok
    );
    for field in ["ListValues", "SetValues", "ValueMap", "KeyMap"] {
        assert_eq!(
            set_dynamic_payload_ffi(entity, field, &0i32.to_le_bytes()),
            StatusCode::Ok
        );
    }

    let noncanonical_zero = aggregate_test_payload((-0.0f32).to_bits(), 1, 2, b"ok");
    let mut corrupt_whole = 1i32.to_le_bytes().to_vec();
    corrupt_whole.extend_from_slice(&noncanonical_zero);
    assert_eq!(
        set_dynamic_payload_ffi(entity, "ArrayValues", &corrupt_whole),
        StatusCode::InvalidArgument
    );

    let invalid_bool = aggregate_test_payload(0, 2, 2, b"ok");
    assert_eq!(
        unsafe {
            acacia_script_set_array_element(
                entity,
                TYPE_ID,
                "ArrayValues".as_ptr(),
                "ArrayValues".len() as i32,
                0,
                DYNAMIC_TAG_AGGREGATE,
                invalid_bool.as_ptr(),
                invalid_bool.len() as i32,
            )
        },
        StatusCode::InvalidArgument
    );

    let invalid_utf8 = aggregate_test_payload(0, 1, 2, &[0xc3, 0x28]);
    assert_eq!(
        unsafe {
            acacia_script_list_insert_element(
                entity,
                TYPE_ID,
                "ListValues".as_ptr(),
                "ListValues".len() as i32,
                -1,
                DYNAMIC_TAG_AGGREGATE,
                invalid_utf8.as_ptr(),
                invalid_utf8.len() as i32,
            )
        },
        StatusCode::InvalidArgument
    );

    let invalid_null = aggregate_test_payload(0, 1, -2, b"");
    assert_eq!(
        hash_set_membership_call(
            acacia_script_hash_set_add,
            entity,
            "SetValues",
            DYNAMIC_TAG_AGGREGATE,
            &invalid_null,
        ),
        (StatusCode::InvalidArgument, false)
    );
    assert_eq!(
        dictionary_upsert(
            entity,
            "ValueMap",
            DYNAMIC_TAG_I32,
            DYNAMIC_TAG_AGGREGATE,
            &1i32.to_le_bytes(),
            &invalid_utf8,
            false,
        ),
        (StatusCode::InvalidArgument, false)
    );
    assert_eq!(
        dictionary_upsert(
            entity,
            "KeyMap",
            DYNAMIC_TAG_AGGREGATE,
            DYNAMIC_TAG_I32,
            &invalid_bool,
            &1i32.to_le_bytes(),
            false,
        ),
        (StatusCode::InvalidArgument, false)
    );

    assert_eq!(
        hash_set_membership_call(
            acacia_script_hash_set_add,
            entity,
            "SetValues",
            DYNAMIC_TAG_AGGREGATE,
            &canonical,
        ),
        (StatusCode::Ok, true)
    );
    clear_world_ptr();
}

#[test]
fn attach_rejects_corrupt_aggregate_defaults_and_reads_nested_dynamic_paths() {
    let mut world = setup_world();
    set_world_ptr(&mut world as *mut World);
    let mut aggregate = collection_field(
        "Stats.Values",
        DynamicFieldKind::List,
        DYNAMIC_TAG_AGGREGATE,
        0,
        0,
    );
    aggregate.element_layout = aggregate_test_layout();
    let corrupt = {
        let mut bytes = 1i32.to_le_bytes().to_vec();
        bytes.extend_from_slice(&aggregate_test_payload(0, 2, 2, b"ok"));
        bytes
    };
    let mut map = FieldMapResource::from_entries(vec![FieldBlobEntry {
        type_id: TYPE_ID.0,
        type_aliases: vec![],
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![aggregate.clone()],
        default_blob: Vec::new(),
        dynamic_defaults: vec![DynamicFieldDefault {
            name: aggregate.name.clone(),
            bytes: corrupt,
        }],
    }]);
    map.register_name("TestScript".to_owned(), TYPE_ID.0);
    world.insert_resource(map);
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    let corrupt_entity = acacia_entity_create();
    assert_eq!(
        acacia_script_attach(corrupt_entity, TYPE_ID, GC_HANDLE),
        StatusCode::InvalidArgument
    );

    let canonical = aggregate_test_payload(0, 1, 2, b"ok");
    let mut map = FieldMapResource::from_entries(vec![FieldBlobEntry {
        type_id: TYPE_ID.0,
        type_aliases: vec![],
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: vec![aggregate.clone()],
        default_blob: Vec::new(),
        dynamic_defaults: Vec::new(),
    }]);
    map.register_name("TestScript".to_owned(), TYPE_ID.0);
    world.insert_resource(map);
    let authored_entity = acacia_entity_create();
    let mut pending = PendingScriptFields::default();
    pending.scripts.insert(
        "TestScript".to_owned(),
        b"[Stats]\nValues = [{ Weight = 0.0, Enabled = true, Label = \"ok\" }]\n".to_vec(),
    );
    world.register_component::<PendingScriptFields>("PendingScriptFields");
    world.add_component(acacia_core::Entity::from(authored_entity), pending);
    assert_eq!(
        acacia_script_attach(authored_entity, TYPE_ID, GC_HANDLE),
        StatusCode::Ok
    );
    let stored = world
        .get_component::<DynamicScriptFields>(acacia_core::Entity::from(authored_entity))
        .and_then(|fields| fields.get(TYPE_ID.0, "Stats.Values"))
        .expect("nested authored path should hydrate its canonical dotted storage name");
    let mut expected = 1i32.to_le_bytes().to_vec();
    expected.extend_from_slice(&canonical);
    assert_eq!(stored.bytes, expected);
    clear_world_ptr();
}

struct RootTransactionEntry<'a> {
    storage: u8,
    kind: u8,
    element_or_fixed_tag: u8,
    key_tag: u8,
    value_tag: u8,
    expected_offset: u16,
    name: &'a str,
    payload: &'a [u8],
}

fn root_transaction(entries: &[RootTransactionEntry<'_>]) -> Vec<u8> {
    let mut bytes = b"ACRW".to_vec();
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&0u16.to_le_bytes());
    bytes.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for entry in entries {
        bytes.extend_from_slice(&[
            entry.storage,
            entry.kind,
            entry.element_or_fixed_tag,
            entry.key_tag,
            entry.value_tag,
            0,
        ]);
        bytes.extend_from_slice(&entry.expected_offset.to_le_bytes());
        bytes.extend_from_slice(&(entry.name.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&(entry.payload.len() as u32).to_le_bytes());
        bytes.extend_from_slice(entry.name.as_bytes());
        bytes.extend_from_slice(entry.payload);
    }
    bytes
}

fn aggregate_root_field_map() -> FieldMapResource {
    FieldMapResource::from_entries(vec![FieldBlobEntry {
        type_id: TYPE_ID.0,
        type_aliases: vec![],
        blob_size: 8,
        blob_alignment: 4,
        fields: vec![
            FieldEntry {
                type_tag: DYNAMIC_TAG_I32,
                ecs_offset: 0,
                name: "Stats.Count".to_owned(),
                aliases: vec![],
            },
            FieldEntry {
                type_tag: DYNAMIC_TAG_I32,
                ecs_offset: 4,
                name: "Unrelated".to_owned(),
                aliases: vec![],
            },
        ],
        dynamic_fields: vec![
            DynamicFieldEntry {
                kind: DynamicFieldKind::Scalar,
                element_tag: 0,
                key_tag: 0,
                value_tag: DYNAMIC_TAG_STRING,
                name: "Stats.Name".to_owned(),
                aliases: vec![],
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            },
            DynamicFieldEntry {
                kind: DynamicFieldKind::Array,
                element_tag: DYNAMIC_TAG_I32,
                key_tag: 0,
                value_tag: 0,
                name: "Stats.Values".to_owned(),
                aliases: vec![],
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            },
            DynamicFieldEntry {
                kind: DynamicFieldKind::Dictionary,
                element_tag: 0,
                key_tag: DYNAMIC_TAG_I32,
                value_tag: DYNAMIC_TAG_I32,
                name: "Stats.Lookup".to_owned(),
                aliases: vec![],
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            },
        ],
        default_blob: [5i32.to_le_bytes(), 777i32.to_le_bytes()].concat(),
        dynamic_defaults: vec![
            DynamicFieldDefault {
                name: "Stats.Name".to_owned(),
                bytes: encoded_string(Some("old")),
            },
            DynamicFieldDefault {
                name: "Stats.Values".to_owned(),
                bytes: i32_array_payload(&[1]),
            },
            DynamicFieldDefault {
                name: "Stats.Lookup".to_owned(),
                bytes: 0i32.to_le_bytes().to_vec(),
            },
        ],
    }])
}

fn read_test_blob(world: &World, entity: FfiEntity) -> Vec<u8> {
    let type_id = ScriptTypeId::from(TYPE_ID);
    let blob_id = world
        .resource::<ScriptTypeMap>()
        .field_blob_component_id(type_id)
        .unwrap();
    let mut bytes = vec![0; 8];
    assert_eq!(
        unsafe {
            world.get_component_bytes_by_id(
                acacia_core::Entity::from(entity),
                blob_id,
                bytes.as_mut_ptr(),
                bytes.len(),
            )
        },
        Some(bytes.len())
    );
    bytes
}

#[test]
fn aggregate_root_transaction_commits_fixed_and_dynamic_fields_together() {
    let mut world = setup_world();
    world.insert_resource(aggregate_root_field_map());
    set_world_ptr(&mut world as *mut World);
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    assert_eq!(
        acacia_script_register_field_blob(TYPE_ID, 8, 4),
        StatusCode::Ok
    );
    let entity = acacia_entity_create();
    let attach_status = acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    assert_eq!(
        attach_status,
        StatusCode::Ok,
        "{}",
        acacia_scripting_core::error_buffer::peek_last_error()
    );
    let (unrelated_ptr, unrelated_version) = {
        let fields = world
            .get_component_mut::<DynamicScriptFields>(entity.into())
            .unwrap();
        fields.set(
            999,
            "LargeUnrelated".to_owned(),
            DynamicFieldValue::binary(vec![7; 16 * 1024]),
        );
        let value = fields.get(999, "LargeUnrelated").unwrap();
        (value.bytes.as_ptr(), value.version)
    };

    let count = 42i32.to_le_bytes();
    let name = encoded_string(Some("new"));
    let values = i32_array_payload(&[2, 3]);
    let transaction = root_transaction(&[
        RootTransactionEntry {
            storage: 0,
            kind: u8::MAX,
            element_or_fixed_tag: DYNAMIC_TAG_I32,
            key_tag: 0,
            value_tag: 0,
            expected_offset: 0,
            name: "Stats.Count",
            payload: &count,
        },
        RootTransactionEntry {
            storage: 1,
            kind: DynamicFieldKind::Scalar as u8,
            element_or_fixed_tag: 0,
            key_tag: 0,
            value_tag: DYNAMIC_TAG_STRING,
            expected_offset: 0,
            name: "Stats.Name",
            payload: &name,
        },
        RootTransactionEntry {
            storage: 1,
            kind: DynamicFieldKind::Array as u8,
            element_or_fixed_tag: DYNAMIC_TAG_I32,
            key_tag: 0,
            value_tag: 0,
            expected_offset: 0,
            name: "Stats.Values",
            payload: &values,
        },
    ]);
    let before_name_version = world
        .get_component::<DynamicScriptFields>(entity.into())
        .unwrap()
        .get_version(TYPE_ID.0, "Stats.Name")
        .unwrap();

    assert_eq!(
        unsafe {
            acacia_script_commit_aggregate_root_fields(
                entity,
                TYPE_ID,
                transaction.as_ptr(),
                transaction.len() as i32,
            )
        },
        StatusCode::Ok
    );

    let blob = read_test_blob(&world, entity);
    assert_eq!(i32::from_le_bytes(blob[0..4].try_into().unwrap()), 42);
    assert_eq!(i32::from_le_bytes(blob[4..8].try_into().unwrap()), 777);
    let fields = world
        .get_component::<DynamicScriptFields>(entity.into())
        .unwrap();
    assert_eq!(fields.get(TYPE_ID.0, "Stats.Name").unwrap().bytes, name);
    assert_eq!(fields.get(TYPE_ID.0, "Stats.Values").unwrap().bytes, values);
    assert!(fields.get_version(TYPE_ID.0, "Stats.Name").unwrap() > before_name_version);
    let unrelated = fields.get(999, "LargeUnrelated").unwrap();
    assert_eq!(unrelated.bytes.as_ptr(), unrelated_ptr);
    assert_eq!(unrelated.version, unrelated_version);
    clear_world_ptr();
}

#[test]
fn aggregate_root_transaction_failure_preserves_every_byte_and_version() {
    let mut world = setup_world();
    world.insert_resource(aggregate_root_field_map());
    set_world_ptr(&mut world as *mut World);
    assert_eq!(register_type(TYPE_ID), StatusCode::Ok);
    assert_eq!(
        acacia_script_register_field_blob(TYPE_ID, 8, 4),
        StatusCode::Ok
    );
    let entity = acacia_entity_create();
    let attach_status = acacia_script_attach(entity, TYPE_ID, GC_HANDLE);
    assert_eq!(
        attach_status,
        StatusCode::Ok,
        "{}",
        acacia_scripting_core::error_buffer::peek_last_error()
    );

    let before_blob = read_test_blob(&world, entity);
    let before_fields = world
        .get_component::<DynamicScriptFields>(entity.into())
        .unwrap()
        .clone();
    let count = 99i32.to_le_bytes();
    let name = encoded_string(Some("should-not-commit"));
    let malformed_dictionary = 1i32.to_le_bytes();
    let transaction = root_transaction(&[
        RootTransactionEntry {
            storage: 0,
            kind: u8::MAX,
            element_or_fixed_tag: DYNAMIC_TAG_I32,
            key_tag: 0,
            value_tag: 0,
            expected_offset: 0,
            name: "Stats.Count",
            payload: &count,
        },
        RootTransactionEntry {
            storage: 1,
            kind: DynamicFieldKind::Scalar as u8,
            element_or_fixed_tag: 0,
            key_tag: 0,
            value_tag: DYNAMIC_TAG_STRING,
            expected_offset: 0,
            name: "Stats.Name",
            payload: &name,
        },
        RootTransactionEntry {
            storage: 1,
            kind: DynamicFieldKind::Dictionary as u8,
            element_or_fixed_tag: 0,
            key_tag: DYNAMIC_TAG_I32,
            value_tag: DYNAMIC_TAG_I32,
            expected_offset: 0,
            name: "Stats.Lookup",
            payload: &malformed_dictionary,
        },
    ]);

    assert_eq!(
        unsafe {
            acacia_script_commit_aggregate_root_fields(
                entity,
                TYPE_ID,
                transaction.as_ptr(),
                transaction.len() as i32,
            )
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(read_test_blob(&world, entity), before_blob);
    let after_fields = world
        .get_component::<DynamicScriptFields>(entity.into())
        .unwrap();
    for field in ["Stats.Name", "Stats.Values", "Stats.Lookup"] {
        assert_eq!(
            after_fields.get(TYPE_ID.0, field),
            before_fields.get(TYPE_ID.0, field)
        );
        assert_eq!(
            after_fields.get_version(TYPE_ID.0, field),
            before_fields.get_version(TYPE_ID.0, field)
        );
    }

    let mut invalid_utf8 = root_transaction(&[RootTransactionEntry {
        storage: 1,
        kind: DynamicFieldKind::Scalar as u8,
        element_or_fixed_tag: 0,
        key_tag: 0,
        value_tag: DYNAMIC_TAG_STRING,
        expected_offset: 0,
        name: "Stats.Name",
        payload: &name,
    }]);
    invalid_utf8[28] = 0xff;
    assert_eq!(
        unsafe {
            acacia_script_commit_aggregate_root_fields(
                entity,
                TYPE_ID,
                invalid_utf8.as_ptr(),
                invalid_utf8.len() as i32,
            )
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(read_test_blob(&world, entity), before_blob);
    clear_world_ptr();
}
