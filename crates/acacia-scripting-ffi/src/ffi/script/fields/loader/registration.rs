use std::collections::HashSet;

use acacia_scripting_core::managed_lifecycle::ManagedLifecycleRegistry;
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{ManagedScriptStore, StatusCode};
use {acacia_script_fields::field_map::QuarantinedScript, acacia_scripting_core::script_quarantine::ScriptQuarantine};

use super::{align_up, registration_error};

/// Diagnostic code of the once-per-script warning a quarantine reports.
const QUARANTINED_SCRIPT_DIAGNOSTIC: &str = "ACACIA_SCRIPT_QUARANTINED_TYPE";

pub(super) struct RegistrationStorageLayout {
    type_id: ScriptTypeId,
    blob_size: usize,
    blob_alignment: usize,
    user_field_size: usize,
}

pub(super) struct RemovedNeutralizedScript {
    pub(super) entity: acacia_core::Entity,
    pub(super) type_id: ScriptTypeId,
    pub(super) type_name: String,
}

fn quarantined_names(quarantined: &[QuarantinedScript]) -> HashSet<&str> {
    quarantined.iter().map(|script| script.name.as_str()).collect()
}

/// Keep the staged registrations paired metadata accepted.
pub(super) fn accepted_registrations(
    registrations: &[(ScriptTypeId, String, u64)],
    quarantined: &[QuarantinedScript],
) -> Vec<(ScriptTypeId, String, u64)> {
    if quarantined.is_empty() {
        return registrations.to_vec();
    }
    let refused = quarantined_names(quarantined);
    registrations
        .iter()
        .filter(|(_, name, _)| !refused.contains(name.as_str()))
        .cloned()
        .collect()
}

/// Erase the refused types from the staged registration set so the commit
/// publishes only the subset the world can dispatch.
pub(super) fn drop_quarantined_registrations(
    world: &mut acacia_ecs::World,
    registrations: &[(ScriptTypeId, String, u64)],
    quarantined: &[QuarantinedScript],
) {
    if quarantined.is_empty() {
        return;
    }
    let refused = quarantined_names(quarantined);
    let refused_types = registrations
        .iter()
        .filter(|(_, name, _)| refused.contains(name.as_str()))
        .map(|(type_id, _, _)| *type_id)
        .collect::<Vec<_>>();
    for type_id in refused_types {
        if let Some(mut script_types) = world.get_resource_mut::<ScriptTypeMap>() {
            script_types.quarantine_staged_type(type_id);
        }
        if let Some(mut lifecycle) = world.get_resource_mut::<ManagedLifecycleRegistry>() {
            lifecycle.quarantine_staged_type(type_id);
        }
    }
}

/// Record the committed quarantine on the world and warn once per script.
pub(super) fn record_script_quarantine(world: &mut acacia_ecs::World, quarantined: Vec<QuarantinedScript>) {
    let mut quarantine = world.remove_resource::<ScriptQuarantine>().unwrap_or_default();
    quarantine.replace(quarantined);
    for script in quarantine.take_unreported() {
        tracing::warn!(
            diagnostic_code = QUARANTINED_SCRIPT_DIAGNOSTIC,
            script = %script.name,
            reason = %script.reason,
            "managed script type was quarantined and left unregistered"
        );
    }
    if !quarantine.is_empty() {
        world.insert_resource(quarantine);
    }
}

pub(super) fn prepare_registration_storage(
    world: &acacia_ecs::World,
    registrations: &[(ScriptTypeId, String, u64)],
    field_map: &acacia_script_fields::field_map::FieldMapResource,
) -> Result<Vec<RegistrationStorageLayout>, StatusCode> {
    let mut layouts = Vec::new();
    for (type_id, _, _) in registrations {
        let script_types = world.resource::<ScriptTypeMap>();
        let Some(info) = script_types.registration_info(*type_id) else {
            return Err(registration_error(format!(
                "registration set lost script type {:#018x}",
                type_id.value()
            )));
        };
        if let Some(active) = script_types.active_info(*type_id)
            && active.layout_fingerprint != info.layout_fingerprint
        {
            return Err(registration_error(format!(
                "script type {:#018x} changed its woven layout fingerprint during live reload ({:#018x} to {:#018x})",
                type_id.value(),
                active.layout_fingerprint,
                info.layout_fingerprint
            )));
        }
    }

    for (type_id, _, _) in registrations {
        let Some(entry) = field_map.get_by_id(type_id.value()) else {
            return Err(registration_error(format!(
                "validated field map lost script type {:#018x}",
                type_id.value()
            )));
        };
        let requested_alignment = entry.blob_alignment as usize;
        if requested_alignment == 0 || !requested_alignment.is_power_of_two() {
            return Err(registration_error(format!(
                "script type {:#018x} has invalid blob alignment {}",
                type_id.value(),
                requested_alignment
            )));
        }
        let user_field_size = entry.blob_size as usize;
        let Some(total_blob_size) = align_up(user_field_size, requested_alignment) else {
            return Err(registration_error(format!(
                "script type {:#018x} blob layout overflows",
                type_id.value()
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
                    type_id.value()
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

pub(super) fn apply_registration_storage(world: &mut acacia_ecs::World, layouts: Vec<RegistrationStorageLayout>) {
    let mut script_types = world.resource_mut::<ScriptTypeMap>();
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

pub(super) fn preflight_removed_script_storage(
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
                script_type_id.value()
            )));
        }
        let Some(type_name) = script_types.type_name(script_type_id) else {
            return Err(registration_error(format!(
                "removed script type {:#018x} has no canonical name",
                script_type_id.value()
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
