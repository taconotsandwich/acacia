use acacia_api_desc::{DescriptorId, DescriptorKey};
use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::{LocalTransform2D, LocalTransform3D, Name, World};
use acacia_editor_play::{LiveNodeEdit, PlayError};
use acacia_node::file::{decode_component_fields, try_decode_component_payload};
use acacia_node::{
    DeserializeFn, NodeComponentDescriptor, NodeComponentRegistry, NodeData, SerializeFn,
};
use glam::{Quat, Vec2, Vec3};

use super::script_application::{apply_script_application, prepare_script_application};

struct PreparedLiveComponentUpdate {
    name: String,
    type_id: ComponentTypeId,
    serialize: Option<SerializeFn>,
    deserialize: DeserializeFn,
    value: acacia_binary::Value,
    enabled: bool,
}

/// The live component an edit replaces, kept so a failed edit can put it back.
struct LiveComponentSnapshot {
    name: String,
    type_id: ComponentTypeId,
    deserialize: DeserializeFn,
    value: Option<acacia_binary::Value>,
    enabled: bool,
}

impl LiveComponentSnapshot {
    #[expect(
        clippy::disallowed_methods,
        reason = "live apply snapshots each component's enable bit to restore it"
    )]
    fn capture(
        world: &World,
        entity: Entity,
        update: &PreparedLiveComponentUpdate,
    ) -> Result<Self, PlayError> {
        let value = if world.has_component_by_id(entity, update.type_id) {
            let serialize = update.serialize.as_ref().ok_or_else(|| {
                PlayError::backend(format!(
                    "component '{}' has no authoring serializer",
                    update.name
                ))
            })?;
            Some(
                serialize(world, entity)
                    .map_err(|error| {
                        PlayError::backend(format!(
                            "failed to serialize live component '{}' before applying changes: \
                             {error}",
                            update.name
                        ))
                    })?
                    .ok_or_else(|| {
                        PlayError::backend(format!(
                            "failed to snapshot live component '{}' before applying changes",
                            update.name
                        ))
                    })?,
            )
        } else {
            None
        };
        Ok(Self {
            name: update.name.clone(),
            type_id: update.type_id,
            deserialize: update.deserialize.clone(),
            enabled: world.is_instance_enabled_by_id(entity, update.type_id, 0),
            value,
        })
    }

    fn restore(self, world: &mut World, entity: Entity) -> Result<(), String> {
        match self.value {
            Some(value) => {
                world.set_instance_enabled_by_id(entity, self.type_id, 0, self.enabled);
                (self.deserialize)(world, entity, &value).map_err(|error| {
                    format!("failed to restore component '{}': {error}", self.name)
                })
            }
            None => world
                .remove_component_by_id(entity, self.type_id)
                .map(|_| ())
                .map_err(|error| {
                    format!(
                        "failed to remove newly added component '{}': {error}",
                        self.name
                    )
                }),
        }
    }
}

/// Apply the one part of `node` that `edit` names to its live entity. Every
/// other part keeps the state the running game gave it, so a body play moved
/// stays where play put it when an unrelated field is edited.
pub(in crate::full) fn apply_to_live_world(
    world: &mut World,
    node: &NodeData,
    edit: &LiveNodeEdit,
    #[cfg(feature = "native-play")] native_registry: Option<
        &acacia_script_rs::NativeScriptRegistry,
    >,
) -> Result<(), PlayError> {
    let entity = world
        .lookup_by_id(node.id)
        .ok_or_else(|| PlayError::backend(format!("node '{}' is not loaded in play", node.id)))?;

    if node.components.contains_key("Disabled") {
        return Err(PlayError::backend(
            "component 'Disabled' is not canonical; use 'acacia.core.Disabled'",
        ));
    }

    match edit {
        LiveNodeEdit::Active => {
            world.set_active(
                entity,
                !node.components.contains_key("acacia.core.Disabled"),
            );
        }
        LiveNodeEdit::Transform => apply_transform(world, entity, node),
        LiveNodeEdit::ComponentFields(key) => apply_component_fields(world, entity, node, key)?,
        LiveNodeEdit::ComponentEnabled(key) => {
            apply_component_enabled(world, entity, node, key)?;
        }
        LiveNodeEdit::Scripts => apply_scripts(
            world,
            entity,
            node,
            #[cfg(feature = "native-play")]
            native_registry,
        )?,
        LiveNodeEdit::ComponentRemoved(key) => remove_component(world, entity, key)?,
        LiveNodeEdit::Name => {
            world.add_component(entity, Name::new(node.name.as_ref()));
        }
    }

    world.propagate_active_hierarchy();
    world.propagate_transforms_3d();
    world.propagate_transforms_2d();
    Ok(())
}

fn apply_transform(world: &mut World, entity: Entity, node: &NodeData) {
    if let Some(transform) = &node.transform_3d {
        world.add_component(
            entity,
            LocalTransform3D {
                position: Vec3::from_array(transform.position),
                rotation: Quat::from_array(transform.rotation).normalize(),
                scale: Vec3::from_array(transform.scale),
            },
        );
    }
    if let Some(transform) = &node.transform_2d {
        world.add_component(
            entity,
            LocalTransform2D {
                position: Vec2::from_array(transform.position),
                rotation: transform.rotation,
                scale: Vec2::from_array(transform.scale),
            },
        );
    }
}

fn apply_component_fields(
    world: &mut World,
    entity: Entity,
    node: &NodeData,
    key: &str,
) -> Result<(), PlayError> {
    let Some(update) = prepare_component_update(world, node, key)? else {
        return Ok(());
    };
    let snapshot = LiveComponentSnapshot::capture(world, entity, &update)?;
    let added = snapshot.value.is_none();
    if let Err(error) = (update.deserialize)(world, entity, &update.value) {
        let mut message = format!("failed to apply {}: {error}", update.name);
        if let Err(rollback_error) = snapshot.restore(world, entity) {
            message.push_str("; rollback was incomplete: ");
            message.push_str(&rollback_error);
        }
        return Err(PlayError::backend(message));
    }
    // A component the edit adds starts with its authored enable bit; one the
    // game already runs keeps the bit the game gave it.
    if added {
        world.set_instance_enabled_by_id(entity, update.type_id, 0, update.enabled);
    }
    Ok(())
}

fn apply_component_enabled(
    world: &mut World,
    entity: Entity,
    node: &NodeData,
    key: &str,
) -> Result<(), PlayError> {
    let Some(update) = prepare_component_update(world, node, key)? else {
        return Ok(());
    };
    if !world.has_component_by_id(entity, update.type_id) {
        return Err(PlayError::backend(format!(
            "component '{}' is not on the live node",
            update.name
        )));
    }
    world.set_instance_enabled_by_id(entity, update.type_id, 0, update.enabled);
    Ok(())
}

/// Take the component stored under `key` off the live node. The node no
/// longer holds it, so the key alone names its type; a component play does
/// not know is not on the live node.
fn remove_component(world: &mut World, entity: Entity, key: &str) -> Result<(), PlayError> {
    let type_id = {
        let registry = world
            .get_resource::<NodeComponentRegistry>()
            .ok_or_else(|| PlayError::backend("node component registry is not registered"))?;
        let descriptor = registry
            .get_by_name(key)
            .or_else(|| {
                DescriptorKey::new(key.to_string())
                    .ok()
                    .and_then(|key| registry.get_by_descriptor_key(&key))
            })
            .or_else(|| {
                key.parse::<DescriptorId>()
                    .ok()
                    .and_then(|id| registry.get_by_descriptor_id(id))
            });
        let Some(descriptor) = descriptor else {
            return Ok(());
        };
        descriptor.type_id
    };
    world
        .remove_component_by_id(entity, type_id)
        .map(|_| ())
        .map_err(|error| PlayError::backend(format!("failed to remove component '{key}': {error}")))
}

/// Scripts, their fields, enable bits and references are reconciled as one,
/// because managed play attaches and binds them together.
fn apply_scripts(
    world: &mut World,
    entity: Entity,
    node: &NodeData,
    #[cfg(feature = "native-play")] native_registry: Option<
        &acacia_script_rs::NativeScriptRegistry,
    >,
) -> Result<(), PlayError> {
    let application = {
        let registry = world
            .get_resource::<NodeComponentRegistry>()
            .ok_or_else(|| PlayError::backend("node component registry is not registered"))?;
        prepare_script_application(
            world,
            entity,
            node,
            &registry,
            #[cfg(feature = "native-play")]
            native_registry,
        )?
    };
    apply_script_application(world, entity, application)
        .map_err(|error| terminate_managed_play(world, error))
}

fn terminate_managed_play(world: &mut World, error: PlayError) -> PlayError {
    let mut message = error.to_string();
    match acacia_runtime::abort_managed_play(world) {
        Ok(true) => message.push_str(
            "; managed play was terminated because script effects could not be safely replayed",
        ),
        Ok(false) => message.push_str(
            "; managed script effects could not be replayed because no hosted managed play session was loaded",
        ),
        Err(error) => {
            message.push_str(&format!("; terminating managed play also failed: {error}"));
        }
    }
    PlayError::backend(message)
}

fn prepare_component_update(
    world: &World,
    node: &NodeData,
    key: &str,
) -> Result<Option<PreparedLiveComponentUpdate>, PlayError> {
    let value = node.components.get(key).ok_or_else(|| {
        PlayError::backend(format!("node '{}' has no component '{key}'", node.id))
    })?;
    let registry = world
        .get_resource::<NodeComponentRegistry>()
        .ok_or_else(|| PlayError::backend("node component registry is not registered"))?;
    let Some((descriptor, fields)) = live_component_update(&registry, key, value)? else {
        return Ok(None);
    };
    Ok(Some(PreparedLiveComponentUpdate {
        name: descriptor.name.to_string(),
        type_id: descriptor.type_id,
        serialize: descriptor.serialize_fn.clone(),
        deserialize: descriptor.deserialize_fn.clone(),
        value: fields,
        enabled: value
            .as_table()
            .map(acacia_node::component_table_enabled)
            .unwrap_or(true),
    }))
}

fn live_component_update<'a>(
    registry: &'a NodeComponentRegistry,
    name: &str,
    value: &acacia_binary::Value,
) -> Result<Option<(&'a NodeComponentDescriptor, acacia_binary::Value)>, PlayError> {
    if let Some(descriptor) = registry.get_by_name(name).or_else(|| {
        DescriptorKey::new(name.to_string())
            .ok()
            .and_then(|key| registry.get_by_descriptor_key(&key))
    }) {
        let fields = if let Some(table) = value.as_table() {
            acacia_node::file::validate_component_table_metadata(table)
                .map_err(PlayError::backend)?;
            acacia_binary::Value::Table(acacia_node::component_fields_without_metadata(table))
        } else {
            value.clone()
        };
        return Ok(Some((descriptor, fields)));
    }
    if name.parse::<DescriptorId>().is_err() {
        return Ok(None);
    }
    let payload = try_decode_component_payload(name, value).map_err(|message| {
        PlayError::backend(format!("invalid component payload {name}: {message}"))
    })?;
    let Some(descriptor) = registry.get_by_descriptor_id(payload.descriptor_id) else {
        return Ok(None);
    };
    let fields = decode_component_fields(&descriptor.component_descriptor, &payload.fields)
        .map_err(|message| {
            PlayError::backend(format!(
                "invalid component fields for '{}': {message}",
                descriptor.name
            ))
        })?;
    Ok(Some((descriptor, acacia_binary::Value::Table(fields))))
}
