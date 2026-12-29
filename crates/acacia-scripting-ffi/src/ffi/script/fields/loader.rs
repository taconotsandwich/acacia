use acacia_script_fields::field_map::{FieldMapResource, reflection::replace_script_reference_fields};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use {
    acacia_script_fields::{PendingScriptFields, ScriptReferenceFieldRegistry, ScriptReferenceTable},
    acacia_scripting_core::{ManagedLifecycleRegistry, ManagedScriptStore, StatusCode},
};

use super::align_up;
use registration::{
    accepted_registrations, apply_registration_storage, drop_quarantined_registrations,
    preflight_removed_script_storage, prepare_registration_storage, record_script_quarantine,
};

mod registration;

#[cfg(test)]
#[path = "../../../tests/ffi/script/fields/loader/mod.rs"]
mod tests;

fn abort_registration_set() {
    let _ = with_world_mut(abort_registration_set_in_world);
}

fn abort_registration_set_in_world(world: &mut acacia_ecs::World) {
    crate::ffi::zone_schema::abort_script_schemas(world);
    if let Some(mut script_types) = world.get_resource_mut::<ScriptTypeMap>() {
        script_types.abort_registration_set();
    }
    if let Some(mut lifecycle) = world.get_resource_mut::<ManagedLifecycleRegistry>() {
        lifecycle.abort_registration_set();
    }
}

fn registration_error(message: impl Into<String>) -> StatusCode {
    set_last_error(&message.into());
    StatusCode::InvalidArgument
}

fn validate_and_commit_registration_set(world: &mut acacia_ecs::World, field_map: &FieldMapResource) -> StatusCode {
    let registrations = world
        .get_resource::<ScriptTypeMap>()
        .map(|types| types.registration_snapshot())
        .unwrap_or_default();

    let quarantined = match field_map.triage_runtime_registrations(
        registrations
            .iter()
            .map(|(type_id, name, fingerprint)| (name.as_str(), type_id.value(), *fingerprint)),
    ) {
        Ok(quarantined) => quarantined,
        Err(error) => {
            abort_registration_set_in_world(world);
            set_last_error(&format!(
                "staged script registrations are not one canonical set: {error}"
            ));
            return StatusCode::InternalError;
        }
    };
    let accepted = accepted_registrations(&registrations, &quarantined);

    // Storage has the layout of the registration it was made under. A script
    // whose type goes, quarantined types among them, waits with its fields by
    // name instead, so a type that comes back may have another layout.
    let removed = {
        let active = world.get_resource::<FieldMapResource>();
        preflight_removed_script_storage(world, &registrations, &accepted, active.as_deref().unwrap_or(field_map))
    };
    let removed_neutralized = match removed {
        Ok(entries) => entries,
        Err(status) => {
            abort_registration_set_in_world(world);
            return status;
        }
    };

    let storage_layouts = match prepare_registration_storage(world, &accepted, field_map) {
        Ok(layouts) => layouts,
        Err(status) => {
            abort_registration_set_in_world(world);
            return status;
        }
    };

    if let Err(error) = crate::ffi::zone_schema::commit_script_schemas(world) {
        abort_registration_set_in_world(world);
        return registration_error(error.to_string());
    }
    drop_quarantined_registrations(world, &registrations, &quarantined);
    apply_registration_storage(world, storage_layouts);
    if let Some(mut script_types) = world.get_resource_mut::<ScriptTypeMap>() {
        script_types.commit_registration_set();
    }
    if let Some(mut lifecycle) = world.get_resource_mut::<ManagedLifecycleRegistry>() {
        lifecycle.commit_registration_set();
    }
    if let Some(mut store) = world.get_resource_mut::<ManagedScriptStore>() {
        for removed in &removed_neutralized {
            store.remove(removed.entity, removed.type_id);
        }
    }
    for removed in removed_neutralized {
        acacia_scripting_core::managed_component::remove(world, removed.entity, removed.type_id);
        if let Some(record) = removed.record
            && let Some(mut pending) = world.get_component_mut::<PendingScriptFields>(removed.entity)
        {
            pending.insert_live_fields_with_enabled(
                record.type_name,
                record.fields,
                record.enabled,
                record.field_types,
            );
        }
    }
    record_script_quarantine(world, quarantined);

    StatusCode::Ok
}

pub(in crate::ffi::script) fn commit_registration_with_installed_field_map(
    world: &mut acacia_ecs::World,
) -> StatusCode {
    let Some(field_map) = world.remove_resource::<FieldMapResource>() else {
        abort_registration_set_in_world(world);
        set_last_error("no field map resource installed");
        return StatusCode::InternalError;
    };

    let status = validate_and_commit_registration_set(world, &field_map);
    world.insert_resource(field_map);
    status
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_script_field_map_load(path_ptr: *const u8, path_len: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if path_ptr.is_null() || path_len < 0 {
            abort_registration_set();
            set_last_error("invalid path pointer or length");
            return StatusCode::InvalidArgument;
        }

        // SAFETY: `# Safety` guarantees `path_ptr` points to `path_len` readable bytes for this call.
        let path_str = match unsafe { acacia_ffi_abi::utf8(path_ptr, path_len) } {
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
        let fmr =
            match acacia_script_fields::field_map::parse_named_field_map(&field_map_bytes, &behavior_manifest_bytes) {
                Ok(resource) => resource,
                Err(e) => {
                    abort_registration_set();
                    set_last_error(&format!("failed to load paired script metadata: {e}"));
                    return StatusCode::InternalError;
                }
            };

        match with_world_mut(|world| {
            let compatibility = world
                .get_resource::<FieldMapResource>()
                .map(|active_field_map| active_field_map.validate_reference_reload_compatibility(&fmr));
            if let Some(Err(error)) = compatibility {
                abort_registration_set_in_world(world);
                return registration_error(format!(
                    "paired reference metadata cannot be installed transactionally: {error}"
                ));
            }

            let mut reference_fields = world
                .get_resource::<ScriptReferenceFieldRegistry>()
                .map(|fields| fields.clone())
                .unwrap_or_default();
            let active_field_map = world.get_resource::<FieldMapResource>();
            let replace_result =
                replace_script_reference_fields(&mut reference_fields, active_field_map.as_deref(), &fmr);
            drop(active_field_map);
            if let Err(error) = replace_result {
                abort_registration_set_in_world(world);
                return registration_error(format!("paired script reference metadata cannot be installed: {error}"));
            }

            let reference_tables = match ScriptReferenceTable::after_reload(world, &fmr.reference_schema()) {
                Ok(tables) => tables,
                Err(error) => {
                    abort_registration_set_in_world(world);
                    return registration_error(format!(
                        "paired reference metadata does not hold the references in the world: {error}"
                    ));
                }
            };

            let status = validate_and_commit_registration_set(world, &fmr);
            if status != StatusCode::Ok {
                return status;
            }
            world.insert_resource(reference_fields);
            world.insert_resource(fmr);
            for (entity, table) in reference_tables {
                *world
                    .get_component_mut::<ScriptReferenceTable>(entity)
                    .expect("a registration removes no reference table") = table;
            }

            StatusCode::Ok
        }) {
            Some(s) => s,
            None => {
                abort_registration_set();
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}
