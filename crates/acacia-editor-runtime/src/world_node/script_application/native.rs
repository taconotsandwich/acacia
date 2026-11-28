use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::World;
use acacia_editor_play::PlayError;
use acacia_node::{NodeData, component_fields_without_metadata, component_table_enabled};
use acacia_script_rs::{NativeScriptRegistry, field_access::PreparedScriptFields};

pub(super) struct PreparedNativeScript {
    name: String,
    component: ComponentTypeId,
    fields: PreparedScriptFields,
    enabled: bool,
}

/// Stage every native field update before either language mutates live storage.
/// The generated binding clones the running instance, preserving private state.
pub(super) fn prepare(
    world: &World,
    entity: Entity,
    node: &NodeData,
    registry: Option<&NativeScriptRegistry>,
) -> Result<(NodeData, Vec<PreparedNativeScript>), PlayError> {
    let mut managed = node.clone();
    let mut updates = Vec::new();
    let Some(registry) = registry else {
        return Ok((managed, updates));
    };
    for entry in registry.iter() {
        let name = entry.name().as_str();
        let Some(component) = entry.component_type_id() else {
            continue;
        };
        let running = world.has_component_by_id(entity, component);
        let authored = node.scripts.get(name);
        if !running && authored.is_none() {
            continue;
        }
        if !running || authored.is_none() {
            return Err(PlayError::backend(format!(
                "native script '{name}' cannot be attached or removed by a live field update"
            )));
        }
        let table = authored.and_then(|value| value.as_table()).ok_or_else(|| {
            PlayError::backend(format!("native script '{name}' fields must be a table"))
        })?;
        acacia_node::file::validate_component_table_metadata(table).map_err(PlayError::backend)?;
        let fields = component_fields_without_metadata(table);
        let payload = acacia_binary::binary_value::encode_table(&fields).map_err(|error| {
            PlayError::backend(format!(
                "native script '{name}' fields cannot be encoded: {error}"
            ))
        })?;
        let access = entry.field_access().ok_or_else(|| {
            PlayError::backend(format!(
                "native script '{name}' has no field access bindings"
            ))
        })?;
        let fields =
            (access.prepare)(world, Some(entity), component, &payload).map_err(|error| {
                PlayError::backend(format!(
                    "failed to prepare native script '{name}' fields: {error:?}"
                ))
            })?;
        updates.push(PreparedNativeScript {
            name: name.to_owned(),
            component,
            fields,
            enabled: component_table_enabled(table),
        });
        managed.scripts.remove(name);
    }
    Ok((managed, updates))
}

pub(super) fn apply(
    world: &mut World,
    entity: Entity,
    updates: Vec<PreparedNativeScript>,
) -> Result<(), PlayError> {
    for update in updates {
        world
            .add_boxed_component_by_id(entity, update.component, update.fields)
            .map_err(|error| {
                PlayError::backend(format!(
                    "failed to apply native script '{}' fields: {error}",
                    update.name
                ))
            })?;
        world.set_instance_enabled_by_id(entity, update.component, 0, update.enabled);
    }
    Ok(())
}
