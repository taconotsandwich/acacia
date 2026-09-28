use std::collections::HashSet;

use acacia_api_desc::{DescriptorId, DescriptorKey};
use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::{LocalTransform2D, LocalTransform3D, World};
use acacia_editor_play::PlayError;
use acacia_node::file::{decode_component_fields, try_decode_component_payload};
use acacia_node::{
    DeserializeFn, NodeComponentDescriptor, NodeComponentRegistry, NodeData, SerializeFn,
};
use glam::{Quat, Vec2, Vec3};

use super::script_application::{apply_script_application, prepare_script_application};

struct PreparedLiveComponentUpdate {
    name: String,
    type_id: ComponentTypeId,
    serialize: SerializeFn,
    deserialize: DeserializeFn,
    value: acacia_binary::Value,
    enabled: bool,
}

struct LiveComponentSnapshot {
    name: String,
    type_id: ComponentTypeId,
    deserialize: DeserializeFn,
    value: Option<acacia_binary::Value>,
    enabled: bool,
}

struct LiveNodeRollback {
    active: bool,
    transform_3d: Option<LocalTransform3D>,
    transform_2d: Option<LocalTransform2D>,
    restore_transform_3d: bool,
    transform_3d_enabled: bool,
    restore_transform_2d: bool,
    transform_2d_enabled: bool,
    components: Vec<LiveComponentSnapshot>,
}

impl LiveNodeRollback {
    fn capture(
        world: &World,
        entity: Entity,
        node: &NodeData,
        updates: &[PreparedLiveComponentUpdate],
    ) -> Result<Self, PlayError> {
        let mut captured_types = HashSet::new();
        let mut components = Vec::new();
        for update in updates {
            if !captured_types.insert(update.type_id) {
                continue;
            }
            let value = if world.has_component_by_id(entity, update.type_id) {
                Some(
                    (update.serialize)(world, entity)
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
            components.push(LiveComponentSnapshot {
                name: update.name.clone(),
                type_id: update.type_id,
                deserialize: update.deserialize.clone(),
                enabled: world.is_instance_enabled_by_id(entity, update.type_id, 0),
                value,
            });
        }
        Ok(Self {
            active: world
                .get_component::<acacia_ecs::Disabled>(entity)
                .is_none(),
            transform_3d: world
                .get_component::<LocalTransform3D>(entity)
                .map(|transform| *transform),
            transform_2d: world
                .get_component::<LocalTransform2D>(entity)
                .map(|transform| *transform),
            restore_transform_3d: node.transform_3d.is_some(),
            transform_3d_enabled: world.is_component_enabled::<LocalTransform3D>(entity),
            restore_transform_2d: node.transform_2d.is_some(),
            transform_2d_enabled: world.is_component_enabled::<LocalTransform2D>(entity),
            components,
        })
    }

    fn restore(self, world: &mut World, entity: Entity) -> Vec<String> {
        let mut errors = Vec::new();
        for snapshot in self.components.into_iter().rev() {
            match snapshot.value {
                Some(value) => {
                    world.set_instance_enabled_by_id(entity, snapshot.type_id, 0, snapshot.enabled);
                    if let Err(error) = (snapshot.deserialize)(world, entity, &value) {
                        errors.push(format!(
                            "failed to restore component '{}': {error}",
                            snapshot.name
                        ));
                    }
                }
                None => {
                    if let Err(error) = world.remove_component_by_id(entity, snapshot.type_id) {
                        errors.push(format!(
                            "failed to remove newly added component '{}': {error}",
                            snapshot.name
                        ));
                    }
                }
            }
        }
        if self.restore_transform_3d {
            match self.transform_3d {
                Some(transform) => {
                    world.add_component(entity, transform);
                    world.set_component_enabled::<LocalTransform3D>(
                        entity,
                        self.transform_3d_enabled,
                    );
                }
                None => {
                    world.remove_component::<LocalTransform3D>(entity);
                }
            }
        }
        if self.restore_transform_2d {
            match self.transform_2d {
                Some(transform) => {
                    world.add_component(entity, transform);
                    world.set_component_enabled::<LocalTransform2D>(
                        entity,
                        self.transform_2d_enabled,
                    );
                }
                None => {
                    world.remove_component::<LocalTransform2D>(entity);
                }
            }
        }
        world.set_active(entity, self.active);
        world.propagate_active_hierarchy();
        world.propagate_transforms_3d();
        world.propagate_transforms_2d();
        errors
    }
}

pub(in crate::full) fn apply_to_live_world(
    world: &mut World,
    node: &NodeData,
) -> Result<(), PlayError> {
    let entity = world
        .lookup_by_id(node.id)
        .ok_or_else(|| PlayError::backend(format!("node '{}' is not loaded in play", node.id)))?;

    if node.components.contains_key("Disabled") {
        return Err(PlayError::backend(
            "component 'Disabled' is not canonical; use 'acacia.core.Disabled'",
        ));
    }

    let (updates, script_application) = {
        let registry = world
            .get_resource::<NodeComponentRegistry>()
            .ok_or_else(|| PlayError::backend("node component registry is not registered"))?;
        let mut updates = Vec::new();
        for (name, value) in &node.components {
            if name == "acacia.core.Disabled" {
                continue;
            }
            if let Some((descriptor, value)) = live_component_update(&registry, name, value)? {
                updates.push(PreparedLiveComponentUpdate {
                    name: descriptor.name.to_string(),
                    type_id: descriptor.type_id,
                    serialize: descriptor.serialize_fn.clone().ok_or_else(|| {
                        PlayError::backend(format!(
                            "component '{}' has no authoring serializer",
                            descriptor.name
                        ))
                    })?,
                    deserialize: descriptor.deserialize_fn.clone(),
                    enabled: node.components[name]
                        .as_table()
                        .map(acacia_node::component_table_enabled)
                        .unwrap_or(true),
                    value,
                });
            }
        }
        let script_application = prepare_script_application(world, entity, node, &registry)?;
        (updates, script_application)
    };
    let rollback = LiveNodeRollback::capture(world, entity, node, &updates)?;

    let active = !node.components.contains_key("acacia.core.Disabled");
    world.set_active(entity, active);

    if let Some(transform) = &node.transform_3d {
        world.add_component(
            entity,
            LocalTransform3D {
                position: Vec3::from_array(transform.position),
                rotation: Quat::from_array(transform.rotation).normalize(),
                scale: Vec3::from_array(transform.scale),
            },
        );
        world.set_component_enabled::<LocalTransform3D>(entity, transform.metadata.enabled);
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
        world.set_component_enabled::<LocalTransform2D>(entity, transform.metadata.enabled);
    }

    for update in updates {
        if let Err(error) = (update.deserialize)(world, entity, &update.value) {
            let error = PlayError::backend(format!("failed to apply {}: {error}", update.name));
            return Err(rollback_live_node_error(
                world, entity, rollback, error, false,
            ));
        }
        world.set_instance_enabled_by_id(entity, update.type_id, 0, update.enabled);
    }

    if let Err(error) = apply_script_application(world, entity, script_application) {
        return Err(rollback_live_node_error(
            world, entity, rollback, error, true,
        ));
    }

    world.propagate_active_hierarchy();
    world.propagate_transforms_3d();
    world.propagate_transforms_2d();
    Ok(())
}

fn rollback_live_node_error(
    world: &mut World,
    entity: Entity,
    rollback: LiveNodeRollback,
    error: PlayError,
    script_application_failed: bool,
) -> PlayError {
    let mut message = error.to_string();
    let rollback_errors = rollback.restore(world, entity);
    if script_application_failed {
        match acacia_runtime::abort_managed_play(world) {
            Ok(true) => message.push_str(
                "; reversible node state was restored and managed play was terminated because script effects could not be safely replayed",
            ),
            Ok(false) => message.push_str(
                "; reversible node state was restored, but managed script effects could not be replayed because no hosted managed play session was loaded",
            ),
            Err(error) => message.push_str(&format!(
                "; reversible node state was restored, but terminating managed play also failed: {error}"
            )),
        }
    }
    if !rollback_errors.is_empty() {
        message.push_str("; rollback was incomplete: ");
        message.push_str(&rollback_errors.join("; "));
    }
    PlayError::backend(message)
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
