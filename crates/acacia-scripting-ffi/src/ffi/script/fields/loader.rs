use std::collections::HashSet;

use acacia_script_fields::field_map::{FieldMapResource, reflection::replace_script_reference_fields};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use {
    acacia_script_fields::{PendingScriptFields, ScriptReferenceFieldRegistry},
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
    if let Some(script_types) = world.get_resource_mut::<ScriptTypeMap>() {
        script_types.abort_registration_set();
    }
    if let Some(lifecycle) = world.get_resource_mut::<ManagedLifecycleRegistry>() {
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
            .map(|(type_id, name, fingerprint)| (name.as_str(), type_id.0, *fingerprint)),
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

    // A quarantined type is still declared by the managed assembly, so the
    // whole staged set -- not just the accepted subset -- decides what a reload
    // removed. That keeps a quarantined script's native storage and pending
    // records in place for the reload that repairs it.
    let removed_neutralized = match preflight_removed_script_storage(world, &registrations) {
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
    if let Some(script_types) = world.get_resource_mut::<ScriptTypeMap>() {
        script_types.commit_registration_set();
    }
    if let Some(lifecycle) = world.get_resource_mut::<ManagedLifecycleRegistry>() {
        lifecycle.commit_registration_set();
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
            .is_some_and(|pending| pending.is_empty());
        if remove_component {
            world.remove_component::<PendingScriptFields>(entity);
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
    acacia_scripting_core::abi::guard(|| {
        if path_ptr.is_null() || path_len < 0 {
            abort_registration_set();
            set_last_error("invalid path pointer or length");
            return StatusCode::InvalidArgument;
        }

        // SAFETY: `path_ptr` was checked non-null and `path_len` non-negative just above, and the
        // `# Safety` contract says `path_ptr` points to `path_len` readable bytes the host keeps alive
        // for this call. u8 needs no alignment, the non-negative i32 converts to usize losslessly, and
        // the borrowed slice and the `&str`/`Path` views of it are only used inside this call; the
        // loaded resource owns its own data.
        let path_str = match std::str::from_utf8(unsafe { std::slice::from_raw_parts(path_ptr, path_len as usize) }) {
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

            let status = validate_and_commit_registration_set(world, &fmr);
            if status != StatusCode::Ok {
                return status;
            }
            world.insert_resource(reference_fields);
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
    })
}
