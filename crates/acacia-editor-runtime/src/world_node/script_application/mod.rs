use std::collections::{HashMap, HashSet};

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_editor_play::PlayError;
use acacia_node::{NodeComponentRegistry, NodeData, materialize_node_reference_table};
use acacia_script_fields::field_map::FieldMapResource;
use {
    acacia_script_fields::{PendingScriptFields, ScriptReferenceTable},
    acacia_scripting_core::{
        FfiBool, FfiEntity, FfiScriptTypeId, ManagedScriptStore, ScriptTypeId, ScriptTypeMap,
        StatusCode,
    },
};

mod desired;
#[cfg(feature = "native-play")]
mod native;

use desired::prepare_desired_scripts;

struct PreparedLiveScript {
    canonical_name: String,
    type_id: ScriptTypeId,
    fixed_fields: Vec<u8>,
    dynamic_fields: Vec<(String, Vec<u8>)>,
    field_payload: Vec<u8>,
    enabled: bool,
}

#[derive(Clone, Copy)]
struct CurrentLiveScript {
    type_id: ScriptTypeId,
    gc_handle: u64,
    attachment_identity: u64,
    enabled: bool,
    fixed_len: usize,
}

pub(super) struct PreparedScriptApplication {
    #[cfg(feature = "native-play")]
    native: Vec<native::PreparedNativeScript>,
    desired: Vec<PreparedLiveScript>,
    current: Vec<CurrentLiveScript>,
    references: Option<ScriptReferenceTable>,
    had_reference_table: bool,
    had_pending_scripts: bool,
}

pub(super) fn prepare_script_application(
    world: &World,
    entity: Entity,
    node: &NodeData,
    registry: &NodeComponentRegistry,
    #[cfg(feature = "native-play")] native_registry: Option<
        &acacia_script_rs::NativeScriptRegistry,
    >,
) -> Result<PreparedScriptApplication, PlayError> {
    #[cfg(feature = "native-play")]
    let (managed_node, native) = native::prepare(world, entity, node, native_registry)?;
    #[cfg(feature = "native-play")]
    let node = &managed_node;
    let current = world
        .get_resource::<ManagedScriptStore>()
        .map(|store| {
            store
                .scripts_for_entity(entity)
                .map(|(type_id, entry)| CurrentLiveScript {
                    type_id,
                    gc_handle: entry.slot().gc_handle,
                    attachment_identity: entry.attachment_identity(),
                    enabled: acacia_scripting_core::managed_component::is_enabled(
                        world, entity, type_id,
                    ),
                    fixed_len: entry.fixed_fields().len(),
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let had_reference_table = world
        .get_component::<ScriptReferenceTable>(entity)
        .is_some();
    let had_pending_scripts = world.get_component::<PendingScriptFields>(entity).is_some();
    let needs_field_map = !node.scripts.is_empty()
        || !node.refs.is_empty()
        || !current.is_empty()
        || had_reference_table
        || had_pending_scripts;
    let field_map = world.get_resource::<FieldMapResource>();
    if needs_field_map && field_map.is_none() {
        return Err(PlayError::backend(
            "managed script live apply requires the authoritative field map",
        ));
    }

    let desired = match field_map.as_deref() {
        Some(field_map) => prepare_desired_scripts(world, node, field_map)?,
        None => Vec::new(),
    };
    let desired_by_type = desired
        .iter()
        .map(|script| (script.type_id, script))
        .collect::<HashMap<_, _>>();
    let script_types = world.get_resource::<ScriptTypeMap>();
    for existing in &current {
        if existing.gc_handle != 0
            && desired_by_type.contains_key(&existing.type_id)
            && !script_types
                .as_ref()
                .is_some_and(|types| types.is_registered(existing.type_id))
        {
            return Err(PlayError::backend(format!(
                "live script type {:#018x} is no longer registered",
                existing.type_id.0
            )));
        }
        if let Some(desired) = desired_by_type.get(&existing.type_id) {
            if existing.fixed_len != desired.fixed_fields.len() {
                return Err(PlayError::backend(format!(
                    "live script '{}' fixed storage has {} bytes; its authoritative layout requires {}",
                    desired.canonical_name,
                    existing.fixed_len,
                    desired.fixed_fields.len()
                )));
            }
            if existing.gc_handle != 0 && existing.attachment_identity == 0 {
                return Err(PlayError::backend(format!(
                    "live script '{}' has no attachment identity",
                    desired.canonical_name
                )));
            }
        }
    }

    let references = match field_map.as_deref() {
        Some(field_map) => materialize_node_reference_table(node, field_map, registry)
            .map_err(|error| PlayError::backend(format!("invalid script references: {error}")))?,
        None => None,
    };
    if let Some(table) = world.get_component::<ScriptReferenceTable>(entity) {
        let retirements = table
            .iter()
            .filter(|(_, entry)| entry.gc_handle().0 != 0)
            .count();
        if retirements != 0
            && !acacia_scripting_core::managed_dispatch::has_managed_dispatch_callback(world)
        {
            return Err(PlayError::backend(
                "live script references cannot be replaced without a managed retirement dispatcher",
            ));
        }
    }

    Ok(PreparedScriptApplication {
        #[cfg(feature = "native-play")]
        native,
        desired,
        current,
        references,
        had_reference_table,
        had_pending_scripts,
    })
}

pub(super) fn apply_script_application(
    world: &mut World,
    entity: Entity,
    mut application: PreparedScriptApplication,
) -> Result<(), PlayError> {
    validate_script_application_state(world, entity, &application)?;
    let has_desired_reference_table = application.references.is_some();
    let desired_types = application
        .desired
        .iter()
        .map(|script| script.type_id)
        .collect::<HashSet<_>>();
    let removals = application
        .current
        .iter()
        .copied()
        .filter(|script| !desired_types.contains(&script.type_id))
        .collect::<Vec<_>>();

    if removals.iter().any(|script| script.gc_handle != 0) {
        acacia_scripting_core::ffi::world_ptr::enter_world(world, |_| {
            for script in removals.iter().filter(|script| script.gc_handle != 0) {
                let status = acacia_scripting_ffi::ffi::script::acacia_script_detach(
                    FfiEntity::from(entity),
                    FfiScriptTypeId(script.type_id.0),
                );
                require_script_status(status, "detach", script.type_id)?;
            }
            Ok(())
        })
        .ok_or_else(|| {
            PlayError::backend("could not enter the managed world while detaching scripts")
        })??;
    }
    for script in removals.iter().filter(|script| script.gc_handle == 0) {
        let status = acacia_scripting_ffi::ffi::script::acacia_script_remove_placeholder_from_world(
            world,
            FfiEntity::from(entity),
            FfiScriptTypeId(script.type_id.0),
        );
        require_script_status(status, "remove placeholder", script.type_id)?;
    }

    if application.had_reference_table {
        acacia_scripting_core::script_teardown::fire_entity_reference_teardown(world, entity)
            .map_err(|error| {
                PlayError::backend(format!("failed to retire live script references: {error}"))
            })?;
    }
    if let Some(mut references) = application.references.take() {
        references.bind_entity(entity).map_err(|error| {
            PlayError::backend(format!("failed to bind live script references: {error}"))
        })?;
        ScriptReferenceTable::register(world);
        world.add_component(entity, references);
    }

    let mut pending = PendingScriptFields::default();
    let mut enable_updates = Vec::new();
    for desired in &application.desired {
        let existing = application
            .current
            .iter()
            .find(|current| current.type_id == desired.type_id);
        if let Some(existing) = existing {
            let store = world
                .get_resource_mut::<ManagedScriptStore>()
                .expect("preflighted managed script store disappeared");
            let fixed_fields = store
                .fixed_fields_mut(entity, desired.type_id)
                .expect("preflighted managed script entry disappeared");
            fixed_fields.copy_from_slice(&desired.fixed_fields);
            store
                .dynamic_fields_mut(entity)
                .expect("managed script entity owns dynamic fields")
                .remove_script(desired.type_id.0);
            let dynamic = store
                .dynamic_fields_mut(entity)
                .expect("managed script entity owns dynamic fields");
            for (name, bytes) in &desired.dynamic_fields {
                dynamic.set(
                    desired.type_id.0,
                    name.clone(),
                    acacia_script_fields::DynamicFieldValue::binary(bytes.clone()),
                );
            }
            if existing.gc_handle == 0 {
                acacia_scripting_core::managed_component::set_enabled(
                    world,
                    entity,
                    desired.type_id,
                    desired.enabled,
                )
                .expect("managed script placeholder remains present");
                pending.insert_existing_native(desired.canonical_name.clone());
                pending.set_enabled(&desired.canonical_name, desired.enabled);
            } else if existing.enabled != desired.enabled {
                enable_updates.push((
                    desired.type_id,
                    existing.attachment_identity,
                    desired.enabled,
                ));
            }
        } else {
            pending.insert_authored_fields_with_enabled(
                desired.canonical_name.clone(),
                desired.field_payload.clone(),
                desired.enabled,
            );
        }
    }

    if pending.is_empty() {
        if application.had_pending_scripts {
            world.remove_component::<PendingScriptFields>(entity);
        }
    } else {
        PendingScriptFields::register(world);
        world.add_component(entity, pending);
    }

    let touched = application.had_reference_table
        || has_desired_reference_table
        || application.had_pending_scripts
        || !application.current.is_empty()
        || !application.desired.is_empty();
    if touched {
        acacia_scripting_ffi::ffi::script::reset_script_packet_storage(world).map_err(|error| {
            PlayError::backend(format!("failed to invalidate live script storage: {error}"))
        })?;
    }
    if !enable_updates.is_empty() {
        acacia_scripting_core::ffi::world_ptr::enter_world(world, |_| {
            for (type_id, attachment_identity, enabled) in enable_updates {
                let status = acacia_scripting_ffi::ffi::script::acacia_script_set_enabled(
                    FfiEntity::from(entity),
                    FfiScriptTypeId(type_id.0),
                    attachment_identity,
                    FfiBool::from(enabled),
                );
                require_script_status(status, "set enabled state for", type_id)?;
            }
            Ok(())
        })
        .ok_or_else(|| {
            PlayError::backend("could not enter the managed world while enabling scripts")
        })??;
    }
    #[cfg(feature = "native-play")]
    native::apply(world, entity, application.native)?;
    Ok(())
}

fn validate_script_application_state(
    world: &World,
    entity: Entity,
    application: &PreparedScriptApplication,
) -> Result<(), PlayError> {
    let current = world.get_resource::<ManagedScriptStore>();
    for expected in &application.current {
        let entry = current
            .as_ref()
            .and_then(|store| store.get(entity, expected.type_id))
            .ok_or_else(|| {
                PlayError::backend(format!(
                    "script type {:#018x} changed while applying the live node",
                    expected.type_id.0
                ))
            })?;
        if entry.slot().gc_handle != expected.gc_handle
            || entry.attachment_identity() != expected.attachment_identity
            || acacia_scripting_core::managed_component::is_enabled(world, entity, expected.type_id)
                != expected.enabled
            || entry.fixed_fields().len() != expected.fixed_len
        {
            return Err(PlayError::backend(format!(
                "script type {:#018x} changed while applying the live node",
                expected.type_id.0
            )));
        }
    }
    let actual_count = current
        .as_ref()
        .map(|store| store.scripts_for_entity(entity).count())
        .unwrap_or(0);
    if actual_count != application.current.len() {
        return Err(PlayError::backend(
            "script topology changed while applying the live node",
        ));
    }
    Ok(())
}

fn require_script_status(
    status: StatusCode,
    operation: &str,
    type_id: ScriptTypeId,
) -> Result<(), PlayError> {
    if status == StatusCode::Ok {
        return Ok(());
    }
    Err(PlayError::backend(format!(
        "failed to {operation} script type {:#018x}: {status:?}",
        type_id.0
    )))
}
