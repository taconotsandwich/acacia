use acacia_script_fields::field_map::{
    FieldMapResource, LiveScriptFieldTypes, SerializedTypeOwnerKind, apply_live_value_table_to_blob,
    canonicalize_authored_script_table, live_dynamic_value_to_binary, validate_dynamic_field_payload,
};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use {
    acacia_script_fields::{
        DynamicFieldValue, DynamicScriptFields, PendingScriptFieldOrigin, PendingScriptFields, ReferencePayload,
        ScriptReferenceTable,
    },
    acacia_scripting_core::ManagedScriptStore,
};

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

    let existing = world.get_resource::<ScriptTypeMap>().and_then(|script_types| {
        script_types
            .registration_info(type_id)
            .map(|info| (info.field_blob_size, info.field_blob_alignment, info.user_field_size))
    });
    if let Some((existing_blob_size, existing_alignment, existing_user_field_size)) = existing {
        let matches = existing_blob_size == total_blob_size
            && existing_user_field_size == user_field_size
            && existing_alignment == requested_alignment;
        if matches {
            return StatusCode::Ok;
        }
        if existing_blob_size == 0 && existing_user_field_size == 0 {
            // Initial registration for a type whose field layout was not known yet.
        } else {
            set_last_error("script field blob layout changed while native field storage is registered");
            return StatusCode::InvalidArgument;
        }
    }

    // Scripts with no serialized user fields need no fixed-field storage.
    if total_blob_size == 0 {
        world.resource_mut::<ScriptTypeMap>().clear_field_blob(type_id);
        return StatusCode::Ok;
    }

    world.resource_mut::<ScriptTypeMap>().register_field_blob(
        type_id,
        total_blob_size,
        requested_alignment,
        user_field_size,
    );

    StatusCode::Ok
}

pub(super) fn script_has_dynamic_fields(world: &acacia_ecs::World, type_id: ScriptTypeId) -> bool {
    world.get_resource::<FieldMapResource>().is_some_and(|fmr| {
        fmr.get_by_id(type_id.value())
            .is_some_and(|entry| !entry.dynamic_fields.is_empty())
    })
}

mod loader;
pub use loader::acacia_script_field_map_load;
pub(super) use loader::commit_registration_with_installed_field_map;

fn pending_script_record(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    type_name: &str,
) -> Option<(Vec<u8>, PendingScriptFieldOrigin, Option<LiveScriptFieldTypes>)> {
    let pending = world.get_component::<PendingScriptFields>(entity)?;
    let key = if pending.scripts.contains_key(type_name) {
        type_name
    } else {
        let simple_name = type_name.rsplit('.').next()?;
        if pending.scripts.contains_key(simple_name) {
            simple_name
        } else {
            return None;
        }
    };
    Some((
        pending.scripts.get(key)?.clone(),
        pending.origin(key)?,
        pending.live_field_types(key).cloned(),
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

pub(super) fn pending_script_enabled(world: &acacia_ecs::World, entity: acacia_core::Entity, type_name: &str) -> bool {
    let Some(pending) = world.get_component::<PendingScriptFields>(entity) else {
        return true;
    };
    pending
        .is_enabled(type_name)
        .or_else(|| {
            type_name
                .rsplit('.')
                .next()
                .and_then(|simple_name| pending.is_enabled(simple_name))
        })
        .unwrap_or(true)
}

pub(super) fn validate_existing_native_script_storage(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
    script_type_id: ScriptTypeId,
) -> Result<(), StatusCode> {
    let Some((type_name, field_blob_size)) = world.get_resource::<ScriptTypeMap>().and_then(|script_types| {
        Some((
            script_types.type_name(script_type_id)?.to_owned(),
            script_types.field_blob_size(script_type_id),
        ))
    }) else {
        set_last_error("registered script type has incomplete native field metadata");
        return Err(StatusCode::InternalError);
    };
    if pending_script_origin(world, entity, &type_name) != Some(PendingScriptFieldOrigin::ExistingNativeStorage) {
        return Ok(());
    }

    let field_map = world.get_resource::<FieldMapResource>();
    let Some(field_entry) = field_map
        .as_deref()
        .and_then(|field_map| field_map.get_by_id(script_type_id.value()))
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
        let store = world.get_resource::<ManagedScriptStore>();
        let Some(entry) = store.as_deref().and_then(|store| store.get(entity, script_type_id)) else {
            set_last_error("existing-native reload intent lost its managed script storage");
            return Err(StatusCode::InternalError);
        };
        if entry.fixed_fields().len() != field_blob_size {
            set_last_error("existing-native reload intent has mismatched fixed field storage");
            return Err(StatusCode::InternalError);
        }
        entry.fixed_fields().to_vec()
    };

    let mut dynamic = std::collections::BTreeMap::new();
    let store = world.get_resource::<ManagedScriptStore>();
    if let Some(fields) = store.as_deref().and_then(|store| store.dynamic_fields(entity)) {
        for field in &field_entry.dynamic_fields {
            if let Some(value) = fields.get(script_type_id.value(), &field.name) {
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
        .present_owner_reference_targets(SerializedTypeOwnerKind::Script, script_type_id.value(), &payload)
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
    if let Some(missing) = targets.into_iter().find(|target| table.get(*target).is_none()) {
        set_last_error(&format!(
            "existing-native reload intent references missing RID {}",
            missing.value()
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
    pending_script_record(world, entity, type_name).map(|(blob, _, _)| blob)
}

/// Diagnostic code of the once-per-script-and-field warning a live reload
/// reports when a retyped or out-of-range value falls back to its initializer.
const SCRIPT_FIELD_RELOAD_FALLBACK_DIAGNOSTIC: &str = "ACACIA_SCRIPT_FIELD_RELOAD_FALLBACK";

pub(super) struct ScriptFieldReloadFallback {
    pub(super) script: String,
    pub(super) field: String,
    pub(super) from_type: String,
    pub(super) to_type: String,
}

pub(super) fn report_field_reload_fallbacks(fallbacks: Vec<ScriptFieldReloadFallback>) {
    if fallbacks.is_empty() {
        return;
    }
    let mut unique = std::collections::BTreeMap::<(String, String), (String, String)>::new();
    for fallback in fallbacks {
        unique
            .entry((fallback.script, fallback.field))
            .or_insert((fallback.from_type, fallback.to_type));
    }
    for ((script, field), (from_type, to_type)) in unique {
        let diagnostic = format!(
            "script '{script}' field '{field}' changed from {from_type} to {to_type}; \
             value could not convert and took its initializer"
        );
        tracing::warn!(
            diagnostic_code = SCRIPT_FIELD_RELOAD_FALLBACK_DIAGNOSTIC,
            diagnostic = %diagnostic,
            script = %script,
            field = %field,
            from_type = %from_type,
            to_type = %to_type,
            "reloaded script field could not convert and took its initializer"
        );
    }
}

pub(super) struct ResolvedDynamicFields {
    defaults: Vec<(String, Vec<u8>)>,
    overlays: Vec<(String, Vec<u8>)>,
}

pub(super) struct ResolvedScriptFields {
    pub(super) fixed_blob: Option<Vec<u8>>,
    pub(super) dynamic: Option<ResolvedDynamicFields>,
    pub(super) fallbacks: Vec<ScriptFieldReloadFallback>,
}

enum PendingLayer {
    None,
    Materialized(Vec<u8>),
    Authored {
        fields: acacia_binary::Table,
        live_types: Option<LiveScriptFieldTypes>,
    },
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

    let Some(field_map) = world.get_resource::<FieldMapResource>() else {
        set_last_error("registered script fields have no field-map entry");
        return Err(StatusCode::InternalError);
    };
    let Some(entry) = field_map.get_by_id(script_type_id.value()) else {
        set_last_error("registered script fields have no field-map entry");
        return Err(StatusCode::InternalError);
    };
    let reference_table = world.get_component::<ScriptReferenceTable>(entity);

    let pending = match pending_script_record(world, entity, &type_name) {
        None => PendingLayer::None,
        Some((bytes, PendingScriptFieldOrigin::MaterializedBlob, _)) => PendingLayer::Materialized(bytes),
        Some((_, PendingScriptFieldOrigin::ExistingNativeStorage, _)) => PendingLayer::ExistingNative,
        Some((field_payload, PendingScriptFieldOrigin::AuthoredFields, live_types)) => {
            let table = acacia_binary::binary_value::decode_table(&field_payload).map_err(|error| {
                set_last_error(&format!(
                    "authored script fields contain an invalid binary payload: {error}"
                ));
                StatusCode::InvalidArgument
            })?;
            let table = canonicalize_authored_script_table(&table, entry).map_err(|error| {
                set_last_error(&error.to_string());
                StatusCode::InvalidArgument
            })?;
            PendingLayer::Authored {
                fields: table,
                live_types,
            }
        }
    };

    let mut fallbacks = Vec::new();
    let fixed_blob = if let Some(blob_size) = fixed_blob_size {
        if entry.blob_size as usize != blob_size || entry.default_blob.len() != blob_size {
            set_last_error("script field-map default blob does not match the registered blob layout");
            return Err(StatusCode::InternalError);
        }
        match &pending {
            PendingLayer::Materialized(blob) => {
                if blob.len() != blob_size {
                    set_last_error("materialized script field blob size does not match the registered layout");
                    return Err(StatusCode::InternalError);
                }
                Some(blob.clone())
            }
            PendingLayer::Authored { fields, live_types } => {
                let mut resolved = entry.default_blob.clone();
                if let Some(old_types) = live_types {
                    let skipped = apply_live_value_table_to_blob(
                        fields,
                        entry,
                        &field_map,
                        old_types,
                        reference_table.as_deref(),
                        &mut resolved,
                    )
                    .map_err(|error| {
                        set_last_error(&error.to_string());
                        StatusCode::InvalidArgument
                    })?;
                    fallbacks.extend(skipped.into_iter().map(|fallback| ScriptFieldReloadFallback {
                        script: type_name.clone(),
                        field: fallback.field,
                        from_type: fallback.from_type,
                        to_type: fallback.to_type,
                    }));
                } else {
                    acacia_script_fields::field_map::try_apply_value_table_to_blob(
                        fields,
                        &entry.fields,
                        &mut resolved,
                    )
                    .map_err(|error| {
                        set_last_error(&error.to_string());
                        StatusCode::InvalidArgument
                    })?;
                }
                Some(resolved)
            }
            PendingLayer::None => Some(entry.default_blob.clone()),
            PendingLayer::ExistingNative => None,
        }
    } else {
        None
    };

    let dynamic = if matches!(pending, PendingLayer::ExistingNative) {
        None
    } else if resolve_dynamic {
        let mut overlays = Vec::new();
        if let PendingLayer::Authored {
            fields: table,
            live_types,
        } = &pending
        {
            for dynamic_entry in &entry.dynamic_fields {
                let Some(value) = table.get(&dynamic_entry.name) else {
                    continue;
                };
                if let Some(old_types) = live_types {
                    match live_dynamic_value_to_binary(
                        value,
                        dynamic_entry,
                        &field_map,
                        entry.type_id,
                        old_types,
                        reference_table.as_deref(),
                    ) {
                        Ok(bytes) => overlays.push((dynamic_entry.name.clone(), bytes)),
                        Err(fallback) => fallbacks.push(ScriptFieldReloadFallback {
                            script: type_name.clone(),
                            field: fallback.field,
                            from_type: fallback.from_type,
                            to_type: fallback.to_type,
                        }),
                    }
                } else {
                    let bytes = acacia_script_fields::field_map::dynamic_value_to_binary(value, dynamic_entry)
                        .ok_or_else(|| {
                            set_last_error("authored dynamic script field has an invalid value");
                            StatusCode::InvalidArgument
                        })?;
                    overlays.push((dynamic_entry.name.clone(), bytes));
                }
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
        fallbacks,
    })
}

pub(super) fn hydrate_resolved_dynamic_fields_value(
    fields: &mut DynamicScriptFields,
    script_type_id: ScriptTypeId,
    resolved: ResolvedDynamicFields,
) {
    for (name, bytes) in resolved.defaults {
        if fields.get(script_type_id.value(), &name).is_none() {
            fields.set(script_type_id.value(), name, DynamicFieldValue::binary(bytes));
        }
    }

    for (name, bytes) in resolved.overlays {
        fields.set(script_type_id.value(), name, DynamicFieldValue::binary(bytes));
    }
}
