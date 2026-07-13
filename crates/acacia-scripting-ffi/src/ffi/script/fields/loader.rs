use std::alloc::Layout;

use acacia_core::ComponentTypeId;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::StatusCode;

use super::align_up;

struct RegistrationComponentPlan {
    script_slots: Vec<ComponentTypeId>,
    field_blobs: Vec<(ComponentTypeId, Layout)>,
}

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

fn prepare_registration_components(
    world: &mut acacia_ecs::World,
    registrations: &[(ScriptTypeId, String, u64)],
    field_map: &acacia_scripting_core::field_map::FieldMapResource,
) -> Result<RegistrationComponentPlan, StatusCode> {
    let mut script_slots = Vec::new();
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
        match world.component_registry().get(info.component_id) {
            Some(component) if component.layout == Layout::new::<ScriptSlot>() => {}
            Some(_) => {
                return Err(registration_error(format!(
                    "script type {:#018x} reuses a component ID with an incompatible layout",
                    type_id.0
                )))
            }
            None => script_slots.push(info.component_id),
        }
    }

    let mut field_blobs = Vec::new();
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

        if let Some(component_id) = info.field_blob_component_id {
            let matches = info.field_blob_size == total_blob_size
                && info.user_field_size == user_field_size
                && world
                    .component_registry()
                    .get(component_id)
                    .is_some_and(|component| {
                        component.layout.size() == total_blob_size
                            && component.layout.align() == requested_alignment
                    });
            if !matches {
                return Err(registration_error(format!(
                    "script type {:#018x} changed its live native field-blob layout during reload",
                    type_id.0
                )));
            }
            continue;
        }
        if info.field_blob_size != 0 || info.user_field_size != 0 {
            return Err(registration_error(format!(
                "script type {:#018x} has inconsistent staged field-blob metadata",
                type_id.0
            )));
        }
        if total_blob_size == 0 {
            world
                .resource_mut::<ScriptTypeMap>()
                .clear_field_blob(*type_id);
            continue;
        }

        let layout =
            Layout::from_size_align(total_blob_size, requested_alignment).map_err(|_| {
                registration_error(format!(
                    "script type {:#018x} has invalid field-blob geometry",
                    type_id.0
                ))
            })?;
        let component_id = ComponentTypeId::next_dynamic();
        world.resource_mut::<ScriptTypeMap>().register_field_blob(
            *type_id,
            component_id,
            total_blob_size,
            user_field_size,
        );
        field_blobs.push((component_id, layout));
    }

    Ok(RegistrationComponentPlan {
        script_slots,
        field_blobs,
    })
}

fn install_registration_components(world: &mut acacia_ecs::World, plan: RegistrationComponentPlan) {
    for component_id in plan.script_slots {
        world.component_registry_mut().register_by_id(
            component_id,
            Layout::new::<ScriptSlot>(),
            None,
            Some(ScriptSlot::clone_into_ptr),
            "ScriptSlot",
        );
    }
    for (component_id, layout) in plan.field_blobs {
        world.component_registry_mut().register_by_id(
            component_id,
            layout,
            None,
            None,
            "ScriptFieldBlob",
        );
    }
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

        let component_plan = match prepare_registration_components(world, &registrations, &fmr) {
            Ok(plan) => plan,
            Err(status) => {
                if let Some(script_types) = world.get_resource_mut::<ScriptTypeMap>() {
                    script_types.abort_registration_set();
                }
                return status;
            }
        };

        install_registration_components(world, component_plan);
        if let Some(script_types) = world.get_resource_mut::<ScriptTypeMap>() {
            script_types.commit_registration_set();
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
