use std::alloc::Layout;

use acacia_core::ComponentTypeId;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::field_map::{validate_dynamic_field_payload, FieldMapResource};
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{
    DynamicFieldValue, DynamicScriptFields, PendingScriptFieldOrigin, PendingScriptFields,
};
use acacia_scripting_core::{FfiScriptTypeId, StatusCode};

pub(super) fn align_up(value: usize, align: usize) -> Option<usize> {
    debug_assert!(align.is_power_of_two());
    value.checked_add(align - 1).map(|v| v & !(align - 1))
}

pub(super) fn register_field_blob_layout(
    world: &mut acacia_ecs::World,
    type_id: ScriptTypeId,
    user_field_size: usize,
    requested_alignment: usize,
) -> StatusCode {
    if requested_alignment == 0 || !requested_alignment.is_power_of_two() {
        set_last_error("blob_alignment must be a non-zero power of two");
        return StatusCode::InvalidArgument;
    }

    let total_blob_size = match align_up(user_field_size, requested_alignment) {
        Some(size) => size,
        None => {
            set_last_error("blob layout overflow");
            return StatusCode::InvalidArgument;
        }
    };
    if total_blob_size > u32::MAX as usize {
        set_last_error("blob layout exceeds FFI size range");
        return StatusCode::InvalidArgument;
    }

    // Scripts with no serialized user fields need no field blob component.
    if total_blob_size == 0 {
        return StatusCode::Ok;
    }

    let layout = match Layout::from_size_align(total_blob_size, requested_alignment) {
        Ok(l) => l,
        Err(_) => {
            set_last_error("invalid blob layout");
            return StatusCode::InvalidArgument;
        }
    };

    let blob_comp_id = ComponentTypeId::next_dynamic();
    world.component_registry_mut().register_by_id(
        blob_comp_id,
        layout,
        None,
        None,
        "ScriptFieldBlob",
    );

    world.resource_mut::<ScriptTypeMap>().register_field_blob(
        type_id,
        blob_comp_id,
        total_blob_size,
        user_field_size,
    );

    StatusCode::Ok
}

pub(super) fn ensure_dynamic_script_fields(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
) {
    // Registered with clone glue: `DynamicScriptFields` owns heap storage, so
    // entity cloning must deep-copy it rather than alias the source's maps.
    world.register_clonable_component::<DynamicScriptFields>("DynamicScriptFields");
    if world.get_component::<DynamicScriptFields>(entity).is_none() {
        world.add_component(entity, DynamicScriptFields::default());
    }
}

pub(super) fn script_has_dynamic_fields(world: &acacia_ecs::World, type_id: ScriptTypeId) -> bool {
    world
        .get_resource::<FieldMapResource>()
        .and_then(|fmr| fmr.get_by_id(type_id.0))
        .is_some_and(|entry| !entry.dynamic_fields.is_empty())
}

mod array;
pub use array::{
    acacia_script_get_array_element, acacia_script_get_array_length,
    acacia_script_set_array_element,
};

mod list;
pub use list::{acacia_script_list_insert_element, acacia_script_list_remove_element};

mod dynamic;
pub use dynamic::{
    acacia_script_get_dynamic_field, acacia_script_get_dynamic_field_version,
    acacia_script_set_dynamic_field,
};

mod hash_collection;
pub use hash_collection::{
    acacia_script_dictionary_clear, acacia_script_dictionary_get_count,
    acacia_script_dictionary_get_entry, acacia_script_dictionary_remove,
    acacia_script_dictionary_try_get, acacia_script_dictionary_upsert, acacia_script_hash_set_add,
    acacia_script_hash_set_clear, acacia_script_hash_set_contains,
    acacia_script_hash_set_get_count, acacia_script_hash_set_get_element,
    acacia_script_hash_set_remove,
};

mod transaction;
pub use transaction::acacia_script_commit_aggregate_root_fields;

mod loader;
pub use loader::acacia_field_map_load;

/// Register a field blob `ComponentTypeId` for a script type's ECS-backed
/// serialized fields.
///
/// Called during engine init after `field_map.bin` is loaded. Allocates a new
/// dynamic `ComponentTypeId` for the blob and registers it with both the ECS
/// `ComponentRegistry` and `ScriptTypeMap`. `blob_size` is the user serialized
/// field size; the registered blob is that size rounded up to `blob_alignment`.
/// A `blob_size` of zero registers no component.
#[no_mangle]
pub extern "C" fn acacia_script_register_field_blob(
    type_id: FfiScriptTypeId,
    blob_size: u32,
    blob_alignment: u32,
) -> StatusCode {
    tracing::trace!(
        "acacia_script_register_field_blob called type_id={:?} blob_size={} blob_alignment={}",
        type_id,
        blob_size,
        blob_alignment
    );

    let user_field_size = blob_size as usize;
    let requested_alignment = blob_alignment as usize;

    match with_world_mut(|world| {
        let tid = ScriptTypeId::from(type_id);

        if world
            .get_resource::<ScriptTypeMap>()
            .and_then(|m| m.component_id(tid))
            .is_none()
        {
            set_last_error("script type not registered");
            return StatusCode::ScriptNotFound;
        }

        register_field_blob_layout(world, tid, user_field_size, requested_alignment)
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Try to resolve a field blob from `PendingScriptFields` on the entity.
///
/// If the entity has pending script field data (from scene load) and a
/// `FieldMapResource` is available, converts the TOML field values into a
/// blob. Otherwise returns the declaration-default blob.
pub(super) fn resolve_pending_blob(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    script_type_id: ScriptTypeId,
    blob_size: usize,
) -> Result<Vec<u8>, StatusCode> {
    let Some(entry) = world
        .get_resource::<FieldMapResource>()
        .and_then(|fmr| fmr.get_by_id(script_type_id.0))
    else {
        set_last_error("registered script field blob has no field-map entry");
        return Err(StatusCode::InternalError);
    };
    if entry.blob_size as usize != blob_size || entry.default_blob.len() != blob_size {
        set_last_error("script field-map default blob does not match the registered blob layout");
        return Err(StatusCode::InternalError);
    }
    let field_entries = entry.fields.clone();
    let mut resolved = entry.default_blob.clone();

    let Some(type_name) = world
        .get_resource::<ScriptTypeMap>()
        .and_then(|stm| stm.type_name(script_type_id).map(|s| s.to_owned()))
    else {
        return Ok(resolved);
    };

    let Some((blob, origin)) = pending_script_payload(world, entity, &type_name) else {
        return Ok(resolved);
    };

    if origin == PendingScriptFieldOrigin::MaterializedBlob {
        if blob.len() != blob_size {
            set_last_error(
                "materialized script field blob size does not match the registered layout",
            );
            return Err(StatusCode::InternalError);
        }
        return Ok(blob);
    }

    let toml_str = String::from_utf8(blob).map_err(|_| {
        set_last_error("authored script fields are not valid UTF-8 TOML");
        StatusCode::InvalidArgument
    })?;
    let table = toml::from_str::<toml::Table>(&toml_str).map_err(|_| {
        set_last_error("authored script fields contain invalid TOML");
        StatusCode::InvalidArgument
    })?;
    acacia_scripting_core::field_map::try_apply_toml_to_blob(&table, &field_entries, &mut resolved)
        .map_err(|error| {
            set_last_error(&error);
            StatusCode::InvalidArgument
        })?;
    Ok(resolved)
}

fn pending_script_payload(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    type_name: &str,
) -> Option<(Vec<u8>, PendingScriptFieldOrigin)> {
    let pending = world.get_component::<PendingScriptFields>(entity)?;
    if let Some(blob) = pending.scripts.get(type_name) {
        return Some((blob.clone(), pending.origin(type_name)?));
    }
    let simple_name = type_name.rsplit('.').next()?;
    Some((
        pending.scripts.get(simple_name)?.clone(),
        pending.origin(simple_name)?,
    ))
}

#[cfg(test)]
pub(super) fn pending_script_blob(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    type_name: &str,
) -> Option<Vec<u8>> {
    pending_script_payload(world, entity, type_name).map(|(blob, _)| blob)
}

pub(super) struct ResolvedDynamicFields {
    defaults: Vec<(String, Vec<u8>)>,
    overlays: Vec<(String, Vec<u8>)>,
}

pub(super) fn resolve_pending_dynamic_fields(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    script_type_id: ScriptTypeId,
) -> Result<ResolvedDynamicFields, StatusCode> {
    let Some(type_name) = world
        .get_resource::<ScriptTypeMap>()
        .and_then(|stm| stm.type_name(script_type_id).map(str::to_owned))
    else {
        set_last_error("registered script type has no name");
        return Err(StatusCode::InternalError);
    };

    let (dynamic_entries, dynamic_defaults) = world
        .get_resource::<FieldMapResource>()
        .and_then(|fmr| fmr.get_by_id(script_type_id.0))
        .map(|entry| (entry.dynamic_fields.clone(), entry.dynamic_defaults.clone()))
        .unwrap_or_default();

    if dynamic_entries.is_empty() {
        return Ok(ResolvedDynamicFields {
            defaults: Vec::new(),
            overlays: Vec::new(),
        });
    }

    let pending_table = match pending_script_payload(world, entity, &type_name) {
        Some((_, PendingScriptFieldOrigin::MaterializedBlob)) | None => None,
        Some((toml_bytes, PendingScriptFieldOrigin::AuthoredToml)) => {
            let toml_str = String::from_utf8(toml_bytes).map_err(|_| {
                set_last_error("authored script fields are not valid UTF-8 TOML");
                StatusCode::InvalidArgument
            })?;
            Some(toml::from_str::<toml::Table>(&toml_str).map_err(|_| {
                set_last_error("authored script fields contain invalid TOML");
                StatusCode::InvalidArgument
            })?)
        }
    };

    let mut overlays = Vec::new();
    if let Some(table) = pending_table {
        for entry in &dynamic_entries {
            let Some(value) = script_field_value(&table, &entry.name) else {
                continue;
            };
            let bytes = acacia_scripting_core::field_map::dynamic_toml_to_binary(value, entry)
                .ok_or_else(|| {
                    set_last_error("authored dynamic script field has an invalid value");
                    StatusCode::InvalidArgument
                })?;
            overlays.push((entry.name.clone(), bytes));
        }
    }

    let mut defaults = Vec::with_capacity(dynamic_defaults.len());
    for default in dynamic_defaults {
        let Some(entry) = dynamic_entries
            .iter()
            .find(|entry| entry.name == default.name)
        else {
            set_last_error("dynamic declaration default has no field-map entry");
            return Err(StatusCode::InternalError);
        };
        if !validate_dynamic_field_payload(&default.bytes, entry) {
            set_last_error("dynamic declaration default violates its field-map wire layout");
            return Err(StatusCode::InvalidArgument);
        }
        defaults.push((default.name, default.bytes));
    }

    Ok(ResolvedDynamicFields { defaults, overlays })
}

fn script_field_value<'a>(table: &'a toml::Table, path: &str) -> Option<&'a toml::Value> {
    if table.contains_key(path) {
        return table.get(path);
    }
    let (head, tail) = path.split_once('.')?;
    script_field_value(table.get(head)?.as_table()?, tail)
}

pub(super) fn hydrate_resolved_dynamic_fields(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    script_type_id: ScriptTypeId,
    resolved: ResolvedDynamicFields,
) {
    ensure_dynamic_script_fields(world, entity);
    let Some(fields) = world.get_component_mut::<DynamicScriptFields>(entity) else {
        return;
    };

    for (name, bytes) in resolved.defaults {
        if fields.get(script_type_id.0, &name).is_none() {
            fields.set(script_type_id.0, name, DynamicFieldValue::binary(bytes));
        }
    }

    for (name, bytes) in resolved.overlays {
        fields.set(script_type_id.0, name, DynamicFieldValue::binary(bytes));
    }
}

#[cfg(test)]
mod source_tests {
    #[test]
    fn collection_hot_paths_borrow_metadata_names_and_read_payloads() {
        let array = include_str!("fields/array.rs");
        let list = include_str!("fields/list.rs");
        let hash = include_str!("fields/hash_collection.rs");
        let transaction = include_str!("fields/transaction.rs");

        assert!(array.contains("Result<&'a DynamicFieldEntry, StatusCode>"));
        assert!(array.contains("Result<&'a str, StatusCode>"));
        assert!(array.contains("array_get_element_slice"));
        assert!(!array.contains("Ok(field.clone())"));
        assert!(!array.contains("value.bytes.clone()"));
        assert!(!list.contains("value.bytes.clone()"));
        assert!(hash.contains("Result<&'a DynamicFieldEntry, StatusCode>"));
        assert!(hash.contains("with_dictionary_value"));
        assert!(hash.contains("with_dictionary_entry"));
        assert!(hash.contains("with_hash_set_element"));
        assert!(!hash.contains("Ok(field.clone())"));
        assert!(transaction.contains("set_batch"));
        assert!(!transaction.contains("fields.clone()"));
    }
}
