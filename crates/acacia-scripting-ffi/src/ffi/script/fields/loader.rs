use std::collections::HashSet;

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{ManagedScriptStore, PendingScriptFields, StatusCode};

use super::align_up;

fn abort_registration_set() {
    let _ = with_world_mut(|world| {
        if let Some(script_types) = world.get_resource_mut::<ScriptTypeMap>() {
            script_types.abort_registration_set();
        }
    });
}

fn registration_error(message: impl Into<String>) -> StatusCode {
    set_last_error(&message.into());
    StatusCode::InvalidArgument
}

struct RegistrationStorageLayout {
    type_id: ScriptTypeId,
    blob_size: usize,
    blob_alignment: usize,
    user_field_size: usize,
}

struct RemovedNeutralizedScript {
    entity: acacia_core::Entity,
    type_id: ScriptTypeId,
    type_name: String,
}

fn prepare_registration_storage(
    world: &acacia_ecs::World,
    registrations: &[(ScriptTypeId, String, u64)],
    field_map: &acacia_scripting_core::field_map::FieldMapResource,
) -> Result<Vec<RegistrationStorageLayout>, StatusCode> {
    let mut layouts = Vec::new();
    for (type_id, _, _) in registrations {
        let script_types = world.resource::<ScriptTypeMap>();
        let Some(info) = script_types.registration_info(*type_id) else {
            return Err(registration_error(format!(
                "registration set lost script type {:#018x}",
                type_id.0
            )));
        };
        if let Some(active) = script_types.active_info(*type_id) {
            if active.layout_fingerprint != info.layout_fingerprint {
                return Err(registration_error(format!(
                    "script type {:#018x} changed its woven layout fingerprint during live reload ({:#018x} to {:#018x})",
                    type_id.0, active.layout_fingerprint, info.layout_fingerprint
                )));
            }
        }
    }

    for (type_id, _, _) in registrations {
        let Some(entry) = field_map.get_by_id(type_id.0) else {
            return Err(registration_error(format!(
                "validated field map lost script type {:#018x}",
                type_id.0
            )));
        };
        let requested_alignment = entry.blob_alignment as usize;
        if requested_alignment == 0 || !requested_alignment.is_power_of_two() {
            return Err(registration_error(format!(
                "script type {:#018x} has invalid blob alignment {}",
                type_id.0, requested_alignment
            )));
        }
        let user_field_size = entry.blob_size as usize;
        let Some(total_blob_size) = align_up(user_field_size, requested_alignment) else {
            return Err(registration_error(format!(
                "script type {:#018x} blob layout overflows",
                type_id.0
            )));
        };
        let info = world
            .resource::<ScriptTypeMap>()
            .registration_info(*type_id)
            .expect("registration was preflighted")
            .clone();

        if info.field_blob_size != 0 || info.user_field_size != 0 {
            let matches = info.field_blob_size == total_blob_size
                && info.field_blob_alignment == requested_alignment
                && info.user_field_size == user_field_size;
            if !matches {
                return Err(registration_error(format!(
                    "script type {:#018x} changed its live native field-blob layout during reload",
                    type_id.0
                )));
            }
            continue;
        }
        if total_blob_size == 0 {
            layouts.push(RegistrationStorageLayout {
                type_id: *type_id,
                blob_size: 0,
                blob_alignment: 1,
                user_field_size: 0,
            });
            continue;
        }

        layouts.push(RegistrationStorageLayout {
            type_id: *type_id,
            blob_size: total_blob_size,
            blob_alignment: requested_alignment,
            user_field_size,
        });
    }

    Ok(layouts)
}

fn apply_registration_storage(
    world: &mut acacia_ecs::World,
    layouts: Vec<RegistrationStorageLayout>,
) {
    let script_types = world.resource_mut::<ScriptTypeMap>();
    for layout in layouts {
        if layout.blob_size == 0 {
            script_types.clear_field_blob(layout.type_id);
        } else {
            script_types.register_field_blob(
                layout.type_id,
                layout.blob_size,
                layout.blob_alignment,
                layout.user_field_size,
            );
        }
    }
}

fn preflight_removed_script_storage(
    world: &acacia_ecs::World,
    registrations: &[(ScriptTypeId, String, u64)],
) -> Result<Vec<RemovedNeutralizedScript>, StatusCode> {
    let staged_types = registrations
        .iter()
        .map(|(type_id, _, _)| *type_id)
        .collect::<HashSet<_>>();
    let Some(script_types) = world.get_resource::<ScriptTypeMap>() else {
        return Ok(Vec::new());
    };
    let removed_types = script_types
        .iter_script_types()
        .copied()
        .filter(|type_id| !staged_types.contains(type_id))
        .collect::<HashSet<_>>();
    if removed_types.is_empty() {
        return Ok(Vec::new());
    }

    let Some(store) = world.get_resource::<ManagedScriptStore>() else {
        return Ok(Vec::new());
    };
    let mut neutralized = Vec::new();
    for (entity, script_type_id, entry) in store.iter() {
        if !removed_types.contains(&script_type_id) {
            continue;
        }
        if entry.slot().gc_handle != 0 {
            let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
            return Err(registration_error(format!(
                "cannot remove script type {:#018x} while a live instance remains attached to entity {entity_bits:#018x}",
                script_type_id.0
            )));
        }
        let Some(type_name) = script_types.type_name(script_type_id) else {
            return Err(registration_error(format!(
                "removed script type {:#018x} has no canonical name",
                script_type_id.0
            )));
        };
        neutralized.push(RemovedNeutralizedScript {
            entity,
            type_id: script_type_id,
            type_name: type_name.to_owned(),
        });
    }
    Ok(neutralized)
}

/// Load the strict `field_map.bin` + `behavior_manifest.json` pair and store it
/// as a `FieldMapResource`.
///
/// Called during engine init before scripts are attached. The resource is
/// used by `acacia_script_attach` to convert pending TOML field data from
/// scene load into field blobs.
///
/// # Safety
///
/// `path_ptr` must point to valid UTF-8 bytes of length `path_len`.
#[no_mangle]
pub unsafe extern "C" fn acacia_field_map_load(path_ptr: *const u8, path_len: i32) -> StatusCode {
    if path_ptr.is_null() || path_len < 0 {
        abort_registration_set();
        set_last_error("invalid path pointer or length");
        return StatusCode::InvalidArgument;
    }

    let path_str = match std::str::from_utf8(unsafe {
        std::slice::from_raw_parts(path_ptr, path_len as usize)
    }) {
        Ok(s) => s,
        Err(_) => {
            abort_registration_set();
            set_last_error("path is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };

    let path = std::path::Path::new(path_str);
    let Some(scripts_dir) = path.parent() else {
        abort_registration_set();
        set_last_error("field_map path has no parent directory");
        return StatusCode::InvalidArgument;
    };
    let field_map_bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) => {
            abort_registration_set();
            set_last_error(&format!("failed to load field_map: {e}"));
            return StatusCode::InternalError;
        }
    };
    let behavior_manifest_path = scripts_dir.join("behavior_manifest.json");
    let behavior_manifest_bytes = match std::fs::read(&behavior_manifest_path) {
        Ok(bytes) => bytes,
        Err(e) => {
            abort_registration_set();
            set_last_error(&format!(
                "failed to load paired behavior manifest {}: {e}",
                behavior_manifest_path.display()
            ));
            return StatusCode::InternalError;
        }
    };
    let fmr = match acacia_scripting_core::field_map::parse_named_field_map(
        &field_map_bytes,
        &behavior_manifest_bytes,
    ) {
        Ok(resource) => resource,
        Err(e) => {
            abort_registration_set();
            set_last_error(&format!("failed to load paired script metadata: {e}"));
            return StatusCode::InternalError;
        }
    };

    match with_world_mut(|world| {
        if let Some(active_field_map) =
            world.get_resource::<acacia_scripting_core::field_map::FieldMapResource>()
        {
            if let Err(error) = active_field_map.validate_reference_reload_compatibility(&fmr) {
                if let Some(script_types) = world.get_resource_mut::<ScriptTypeMap>() {
                    script_types.abort_registration_set();
                }
                return registration_error(format!(
                    "paired reference metadata cannot be installed transactionally: {error}"
                ));
            }
        }

        let registrations = world
            .get_resource::<ScriptTypeMap>()
            .map(ScriptTypeMap::registration_snapshot)
            .unwrap_or_default();

        if let Err(error) = fmr.validate_runtime_registrations(
            registrations
                .iter()
                .map(|(type_id, name, fingerprint)| (name.as_str(), type_id.0, *fingerprint)),
        ) {
            if let Some(script_types) = world.get_resource_mut::<ScriptTypeMap>() {
                script_types.abort_registration_set();
            }
            set_last_error(&format!(
                "registered scripts do not match paired script metadata: {error}"
            ));
            return StatusCode::InternalError;
        }

        let removed_neutralized = match preflight_removed_script_storage(world, &registrations) {
            Ok(entries) => entries,
            Err(status) => {
                if let Some(script_types) = world.get_resource_mut::<ScriptTypeMap>() {
                    script_types.abort_registration_set();
                }
                return status;
            }
        };

        let storage_layouts = match prepare_registration_storage(world, &registrations, &fmr) {
            Ok(layouts) => layouts,
            Err(status) => {
                if let Some(script_types) = world.get_resource_mut::<ScriptTypeMap>() {
                    script_types.abort_registration_set();
                }
                return status;
            }
        };

        apply_registration_storage(world, storage_layouts);
        if let Some(script_types) = world.get_resource_mut::<ScriptTypeMap>() {
            script_types.commit_registration_set();
        }
        if let Some(store) = world.get_resource_mut::<ManagedScriptStore>() {
            for removed in &removed_neutralized {
                store.remove(removed.entity, removed.type_id);
            }
        }
        let mut touched_pending_entities = HashSet::new();
        for removed in removed_neutralized {
            if let Some(pending) = world.get_component_mut::<PendingScriptFields>(removed.entity) {
                pending.remove(&removed.type_name);
                touched_pending_entities.insert(removed.entity);
            }
        }
        for entity in touched_pending_entities {
            let remove_component = world
                .get_component::<PendingScriptFields>(entity)
                .is_some_and(PendingScriptFields::is_empty);
            if remove_component {
                world.remove_component::<PendingScriptFields>(entity);
            }
        }
        world.insert_resource(fmr);

        StatusCode::Ok
    }) {
        Some(s) => s,
        None => {
            abort_registration_set();
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[cfg(test)]
mod tests {
    use acacia_scripting_core::field_map::{
        seal_script_layout_fingerprint, FieldBlobEntry, FieldEntry, FieldMapResource,
        DYNAMIC_TAG_I32,
    };
    use acacia_scripting_core::CallbackMask;

    use super::*;

    fn fixed_i32_entry(type_id: u64, field_name: &str) -> FieldBlobEntry {
        seal_script_layout_fingerprint(FieldBlobEntry {
            type_id,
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
        .unwrap()
    }

    #[test]
    fn failed_storage_preflight_does_not_mutate_active_metadata() {
        let first = fixed_i32_entry(1, "First");
        let second = fixed_i32_entry(2, "Second");
        let mut script_types = ScriptTypeMap::new();
        script_types.register(
            ScriptTypeId(first.type_id),
            "Game.First".to_owned(),
            first.layout_fingerprint,
            CallbackMask::NONE,
        );
        script_types.register(
            ScriptTypeId(second.type_id),
            "Game.Second".to_owned(),
            second.layout_fingerprint,
            CallbackMask::NONE,
        );
        script_types.register_field_blob(ScriptTypeId(second.type_id), 8, 8, 8);

        let registrations = vec![
            (
                ScriptTypeId(first.type_id),
                "Game.First".to_owned(),
                first.layout_fingerprint,
            ),
            (
                ScriptTypeId(second.type_id),
                "Game.Second".to_owned(),
                second.layout_fingerprint,
            ),
        ];
        let field_map = FieldMapResource::from_entries(vec![first, second]);
        let mut world = acacia_ecs::World::new();
        world.insert_resource(script_types);

        assert!(prepare_registration_storage(&world, &registrations, &field_map).is_err());
        let script_types = world.resource::<ScriptTypeMap>();
        assert_eq!(script_types.field_blob_size(ScriptTypeId(1)), 0);
        assert_eq!(script_types.field_blob_alignment(ScriptTypeId(1)), 1);
        assert_eq!(script_types.user_field_size(ScriptTypeId(1)), 0);
        assert_eq!(script_types.field_blob_size(ScriptTypeId(2)), 8);
        assert_eq!(script_types.field_blob_alignment(ScriptTypeId(2)), 8);
        assert_eq!(script_types.user_field_size(ScriptTypeId(2)), 8);
    }
}
