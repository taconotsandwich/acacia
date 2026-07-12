use std::alloc::Layout;

use acacia_core::ComponentTypeId;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::field_map::{
    canonicalize_authored_script_table, validate_dynamic_field_payload, DynamicFieldEntry,
    FieldMapResource, SerializedTypeOwnerKind,
};
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{
    DynamicFieldValue, DynamicScriptFields, PendingScriptFieldOrigin, PendingScriptFields,
    ReferencePayload, ScriptReferenceTable,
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

    let existing = world
        .get_resource::<ScriptTypeMap>()
        .and_then(|script_types| script_types.get(type_id))
        .map(|info| {
            (
                info.field_blob_component_id,
                info.field_blob_size,
                info.user_field_size,
            )
        });
    if let Some((Some(component_id), existing_blob_size, existing_user_field_size)) = existing {
        let existing_layout = world
            .component_registry()
            .get(component_id)
            .map(|info| info.layout);
        let matches = existing_blob_size == total_blob_size
            && existing_user_field_size == user_field_size
            && existing_layout.is_some_and(|layout| {
                layout.size() == total_blob_size && layout.align() == requested_alignment
            });
        if matches {
            return StatusCode::Ok;
        }
        set_last_error("script field blob layout changed while native field storage is registered");
        return StatusCode::InvalidArgument;
    }
    if let Some((None, existing_blob_size, existing_user_field_size)) = existing {
        if existing_blob_size != 0 || existing_user_field_size != 0 {
            set_last_error("registered script field metadata is internally inconsistent");
            return StatusCode::InternalError;
        }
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

pub(super) fn reject_generic_reference_write(field: &DynamicFieldEntry) -> Result<(), StatusCode> {
    if field.contains_reference_rid() {
        set_last_error(
            "serialized-reference fields must be written through the atomic reference mutation API",
        );
        return Err(StatusCode::InvalidArgument);
    }
    Ok(())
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

fn pending_script_origin(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    type_name: &str,
) -> Option<PendingScriptFieldOrigin> {
    let pending = world.get_component::<PendingScriptFields>(entity)?;
    if let Some(origin) = pending.origin(type_name) {
        return Some(origin);
    }
    pending.origin(type_name.rsplit('.').next()?)
}

pub(super) fn validate_existing_native_script_storage(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    script_type_id: ScriptTypeId,
) -> Result<(), StatusCode> {
    let Some((type_name, field_blob_component_id, field_blob_size)) = world
        .get_resource::<ScriptTypeMap>()
        .and_then(|script_types| {
            Some((
                script_types.type_name(script_type_id)?.to_owned(),
                script_types.field_blob_component_id(script_type_id),
                script_types.field_blob_size(script_type_id),
            ))
        })
    else {
        set_last_error("registered script type has incomplete native field metadata");
        return Err(StatusCode::InternalError);
    };
    if pending_script_origin(world, entity, &type_name)
        != Some(PendingScriptFieldOrigin::ExistingNativeStorage)
    {
        return Ok(());
    }

    let Some(field_entry) = world
        .get_resource::<FieldMapResource>()
        .and_then(|field_map| field_map.get_by_id(script_type_id.0))
    else {
        set_last_error("existing-native reload intent has no field-map entry");
        return Err(StatusCode::InternalError);
    };
    if field_blob_size != field_entry.blob_size as usize {
        set_last_error("existing-native reload intent has mismatched fixed field metadata");
        return Err(StatusCode::InternalError);
    }

    let fixed = if field_blob_size == 0 {
        Vec::new()
    } else {
        let Some(component_id) = field_blob_component_id else {
            set_last_error("existing-native reload intent has no fixed field component id");
            return Err(StatusCode::InternalError);
        };
        if !world.has_component_by_id(entity, component_id) {
            set_last_error("existing-native reload intent lost its fixed field component");
            return Err(StatusCode::InternalError);
        }
        let mut bytes = vec![0u8; field_blob_size];
        let copied = unsafe {
            world.get_component_bytes_by_id(entity, component_id, bytes.as_mut_ptr(), bytes.len())
        };
        if copied != Some(field_blob_size) {
            set_last_error(
                "existing-native reload intent could not read its fixed field component",
            );
            return Err(StatusCode::InternalError);
        }
        bytes
    };

    let mut dynamic = std::collections::BTreeMap::new();
    if let Some(fields) = world.get_component::<DynamicScriptFields>(entity) {
        for field in &field_entry.dynamic_fields {
            if let Some(value) = fields.get(script_type_id.0, &field.name) {
                dynamic.insert(field.name.clone(), value.bytes.clone());
            }
        }
    }

    let payload = ReferencePayload::new(fixed, dynamic);
    let schema = world
        .get_resource::<FieldMapResource>()
        .expect("field map was checked above")
        .reference_schema();
    let targets = schema
        .present_owner_reference_targets(
            SerializedTypeOwnerKind::Script,
            script_type_id.0,
            &payload,
        )
        .map_err(|error| {
            set_last_error(&format!(
                "existing-native reload intent has invalid native field storage: {error}"
            ));
            StatusCode::InternalError
        })?;
    if targets.is_empty() {
        return Ok(());
    }
    let Some(table) = world.get_component::<ScriptReferenceTable>(entity) else {
        set_last_error("existing-native reload intent lost its script reference table");
        return Err(StatusCode::InternalError);
    };
    if let Some(missing) = targets
        .into_iter()
        .find(|target| table.get(*target).is_none())
    {
        set_last_error(&format!(
            "existing-native reload intent references missing RID {}",
            missing.get()
        ));
        return Err(StatusCode::InternalError);
    }

    Ok(())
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

pub(super) struct ResolvedScriptFields {
    pub(super) fixed_blob: Option<Vec<u8>>,
    pub(super) dynamic: Option<ResolvedDynamicFields>,
}

enum PendingLayer {
    None,
    Materialized(Vec<u8>),
    Authored(toml::Table),
    ExistingNative,
}

pub(super) fn resolve_pending_script_fields(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    script_type_id: ScriptTypeId,
    fixed_blob_size: Option<usize>,
    resolve_dynamic: bool,
) -> Result<ResolvedScriptFields, StatusCode> {
    let Some(type_name) = world
        .get_resource::<ScriptTypeMap>()
        .and_then(|stm| stm.type_name(script_type_id).map(str::to_owned))
    else {
        set_last_error("registered script type has no name");
        return Err(StatusCode::InternalError);
    };

    let Some(entry) = world
        .get_resource::<FieldMapResource>()
        .and_then(|fmr| fmr.get_by_id(script_type_id.0))
    else {
        set_last_error("registered script fields have no field-map entry");
        return Err(StatusCode::InternalError);
    };

    let pending = match pending_script_payload(world, entity, &type_name) {
        None => PendingLayer::None,
        Some((bytes, PendingScriptFieldOrigin::MaterializedBlob)) => {
            PendingLayer::Materialized(bytes)
        }
        Some((_, PendingScriptFieldOrigin::ExistingNativeStorage)) => PendingLayer::ExistingNative,
        Some((toml_bytes, PendingScriptFieldOrigin::AuthoredToml)) => {
            let toml_str = String::from_utf8(toml_bytes).map_err(|_| {
                set_last_error("authored script fields are not valid UTF-8 TOML");
                StatusCode::InvalidArgument
            })?;
            let table = toml::from_str::<toml::Table>(&toml_str).map_err(|_| {
                set_last_error("authored script fields contain invalid TOML");
                StatusCode::InvalidArgument
            })?;
            let table = canonicalize_authored_script_table(&table, entry).map_err(|error| {
                set_last_error(&error);
                StatusCode::InvalidArgument
            })?;
            PendingLayer::Authored(table)
        }
    };

    let fixed_blob = if let Some(blob_size) = fixed_blob_size {
        if entry.blob_size as usize != blob_size || entry.default_blob.len() != blob_size {
            set_last_error(
                "script field-map default blob does not match the registered blob layout",
            );
            return Err(StatusCode::InternalError);
        }
        match &pending {
            PendingLayer::Materialized(blob) => {
                if blob.len() != blob_size {
                    set_last_error(
                        "materialized script field blob size does not match the registered layout",
                    );
                    return Err(StatusCode::InternalError);
                }
                Some(blob.clone())
            }
            PendingLayer::Authored(table) => {
                let mut resolved = entry.default_blob.clone();
                acacia_scripting_core::field_map::try_apply_toml_to_blob(
                    table,
                    &entry.fields,
                    &mut resolved,
                )
                .map_err(|error| {
                    set_last_error(&error);
                    StatusCode::InvalidArgument
                })?;
                Some(resolved)
            }
            PendingLayer::None => Some(entry.default_blob.clone()),
            PendingLayer::ExistingNative => {
                set_last_error("existing-native reload intent lost its fixed field component");
                return Err(StatusCode::InternalError);
            }
        }
    } else {
        None
    };

    let dynamic = if matches!(pending, PendingLayer::ExistingNative) {
        None
    } else if resolve_dynamic {
        let mut overlays = Vec::new();
        if let PendingLayer::Authored(table) = &pending {
            for dynamic_entry in &entry.dynamic_fields {
                let Some(value) = table.get(&dynamic_entry.name) else {
                    continue;
                };
                let bytes =
                    acacia_scripting_core::field_map::dynamic_toml_to_binary(value, dynamic_entry)
                        .ok_or_else(|| {
                            set_last_error("authored dynamic script field has an invalid value");
                            StatusCode::InvalidArgument
                        })?;
                overlays.push((dynamic_entry.name.clone(), bytes));
            }
        }

        let mut defaults = Vec::with_capacity(entry.dynamic_defaults.len());
        for default in &entry.dynamic_defaults {
            let Some(dynamic_entry) = entry
                .dynamic_fields
                .iter()
                .find(|dynamic_entry| dynamic_entry.name == default.name)
            else {
                set_last_error("dynamic declaration default has no field-map entry");
                return Err(StatusCode::InternalError);
            };
            if !validate_dynamic_field_payload(&default.bytes, dynamic_entry) {
                set_last_error("dynamic declaration default violates its field-map wire layout");
                return Err(StatusCode::InvalidArgument);
            }
            defaults.push((default.name.clone(), default.bytes.clone()));
        }
        Some(ResolvedDynamicFields { defaults, overlays })
    } else {
        None
    };

    Ok(ResolvedScriptFields {
        fixed_blob,
        dynamic,
    })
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
