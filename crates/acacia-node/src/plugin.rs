use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_app::{App, Plugin};
use acacia_console::{CommandRegistry, CommandResult};
use acacia_core::{AssetId, ComponentTypeId, Entity};
use acacia_ecs::disable::{Disabled, DisabledByParent};
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::tags::{GameTag, Layers, Name};
use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
use acacia_ecs::transform3d::{GlobalTransform3D, LocalTransform3D};
use acacia_ecs::{DynamicComponents, Phase, Res, Resource, World};
use acacia_loader::{AssetServer, GroupHandle};
use uuid::Uuid;

use crate::error::NodeError;
use crate::file::{try_decode_component_payload, NodeFile, COMPONENT_FIELDS_FIELD};
use crate::instance::{NodeAssetLoader, NodeInstance, NodeInstanceSource};
use crate::load::{
    instantiate_node_file, instantiate_node_file_with_sources, load_node, NodeInstantiationResult,
    NodeLoadResult,
};
use crate::operation::{NodeLoadOpState, NodeLoadOperation};
use crate::registry::{NodeComponentDescriptor, NodeComponentRegistry};
use crate::save::save_node;

/// Runtime-only marker for entities that are valid user-facing Nodes.
/// Not serialized -- raw ECS entities intentionally lack this component.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeMarker;

/// Runtime-only component that tags an entity with the loaded node it belongs to.
/// Not serialized -- purely a runtime ownership marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoadedNodeOwner(pub Uuid);

/// Metadata for a loaded node.
#[derive(Debug, Clone)]
pub struct LoadedNode {
    pub node_id: Uuid,
    pub name: String,
    pub path: String,
    pub root_entities: Vec<Entity>,
}

/// Resource that tracks loaded nodes, active async operations, and pending unloads.
pub struct LoadedNodeRegistry {
    loaded_nodes: HashMap<Uuid, LoadedNode>,
    operations: Vec<NodeLoadOperation>,
    pending_unloads: Vec<Uuid>,
}

impl Resource for LoadedNodeRegistry {}

impl LoadedNodeRegistry {
    pub fn new() -> Self {
        LoadedNodeRegistry {
            loaded_nodes: HashMap::new(),
            operations: Vec::new(),
            pending_unloads: Vec::new(),
        }
    }

    /// Queue a new node load operation for tracking.
    pub fn push_operation(&mut self, op: NodeLoadOperation) {
        self.operations.push(op);
    }

    /// Get all active operations.
    pub fn operations(&self) -> &[NodeLoadOperation] {
        &self.operations
    }

    /// Get all loaded nodes.
    pub fn loaded_nodes(&self) -> &HashMap<Uuid, LoadedNode> {
        &self.loaded_nodes
    }

    /// Get a specific loaded node by ID.
    pub fn get_node(&self, id: Uuid) -> Option<&LoadedNode> {
        self.loaded_nodes.get(&id)
    }

    /// Check if a node is currently loaded.
    pub fn is_loaded(&self, id: Uuid) -> bool {
        self.loaded_nodes.contains_key(&id)
    }

    /// Check if a node unload has already been requested.
    pub fn is_unload_pending(&self, id: Uuid) -> bool {
        self.pending_unloads.contains(&id)
    }

    /// Register a newly loaded node.
    pub fn register_node(&mut self, node: LoadedNode) {
        self.loaded_nodes.insert(node.node_id, node);
    }

    /// Remove a node's metadata. Returns the removed node if found.
    pub fn remove_node(&mut self, id: Uuid) -> Option<LoadedNode> {
        self.loaded_nodes.remove(&id)
    }

    /// Request unloading a node by ID. Processed at end of frame.
    pub fn request_unload(&mut self, node_id: Uuid) -> bool {
        if !self.loaded_nodes.contains_key(&node_id) || self.is_unload_pending(node_id) {
            return false;
        }

        self.pending_unloads.push(node_id);
        true
    }
}

impl Default for LoadedNodeRegistry {
    fn default() -> Self {
        Self::new()
    }
}

pub fn register_node_runtime_components(world: &mut World) {
    world.register_component::<NodeMarker>("NodeMarker");
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<acacia_ecs::transform2d::LocalTransform2D>("LocalTransform2D");
    world.register_component::<acacia_ecs::transform2d::GlobalTransform2D>("GlobalTransform2D");
    world.register_component::<Layers>("Layers");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.register_component::<Name>("Name");
    world.register_component::<GameTag>("GameTag");
    world.register_component::<Disabled>("Disabled");
    world.register_component::<DisabledByParent>("DisabledByParent");
    world.register_component::<NodeInstance>("NodeInstance");
    world.register_component::<NodeInstanceSource>("NodeInstanceSource");
}

pub fn ensure_node_runtime(world: &mut World) {
    register_node_runtime_components(world);
    world.register_component::<LoadedNodeOwner>("LoadedNodeOwner");
    world.register_component::<DynamicComponents>("DynamicComponents");

    let mut registry = world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap_or_default();
    if registry.get_by_name("LocalTransform3D").is_none() {
        registry.register_runtime::<LocalTransform3D>("LocalTransform3D");
    }
    if registry.get_by_name("GlobalTransform3D").is_none() {
        registry.register_runtime::<GlobalTransform3D>("GlobalTransform3D");
    }
    if registry.get_by_name("LocalTransform2D").is_none() {
        registry.register_runtime::<LocalTransform2D>("LocalTransform2D");
    }
    if registry.get_by_name("GlobalTransform2D").is_none() {
        registry.register_runtime::<GlobalTransform2D>("GlobalTransform2D");
    }
    register_layers_node_descriptor(&mut registry);
    world.insert_resource(registry);

    if world.get_resource::<AssetServer>().is_none() {
        world.insert_resource(AssetServer::new());
    }
    world
        .resource_mut::<AssetServer>()
        .register_loader(NodeAssetLoader);

    if world.get_resource::<LoadedNodeRegistry>().is_none() {
        world.insert_resource(LoadedNodeRegistry::new());
    }
}

pub fn create_node(world: &mut World) -> Entity {
    register_node_runtime_components(world);
    let entity = world.spawn();
    world.add_component(entity, NodeMarker);
    world.add_component(entity, LocalTransform3D::identity());
    world.add_component(entity, GlobalTransform3D::identity());
    world.add_component(entity, Layers::default());
    entity
}

pub fn mark_node_entity(world: &mut World, entity: Entity) {
    if !world.is_alive(entity) {
        return;
    }
    world.register_component::<NodeMarker>("NodeMarker");
    world.add_component(entity, NodeMarker);
}

pub fn mark_node_entities(world: &mut World, entities: &[Entity]) {
    world.register_component::<NodeMarker>("NodeMarker");
    for &entity in entities {
        if world.is_alive(entity) {
            world.add_component(entity, NodeMarker);
        }
    }
}

pub fn mark_node_subtree(world: &mut World, root: Entity) {
    let mut stack = vec![root];
    while let Some(entity) = stack.pop() {
        if !world.is_alive(entity) {
            continue;
        }

        let children = world
            .get_component::<Children>(entity)
            .map(|children| children.0.iter().copied().collect::<Vec<_>>())
            .unwrap_or_default();
        mark_node_entity(world, entity);
        stack.extend(children);
    }
}

pub fn remove_loaded_node_owner_subtree(world: &mut World, root: Entity) {
    let mut stack = vec![root];
    while let Some(entity) = stack.pop() {
        if !world.is_alive(entity) {
            continue;
        }

        let children = world
            .get_component::<Children>(entity)
            .map(|children| children.0.iter().copied().collect::<Vec<_>>())
            .unwrap_or_default();
        world.remove_component::<LoadedNodeOwner>(entity);
        stack.extend(children);
    }
}

pub fn is_node_entity(world: &World, entity: Entity) -> bool {
    world.is_alive(entity) && world.get_component::<NodeMarker>(entity).is_some()
}

pub fn loaded_node_id_for_root(world: &World, entity: Entity) -> Option<Uuid> {
    if !is_node_entity(world, entity) {
        return None;
    }

    let owner = world.get_component::<LoadedNodeOwner>(entity)?;
    let manager = world.get_resource::<LoadedNodeRegistry>()?;
    let loaded = manager.get_node(owner.0)?;
    loaded
        .root_entities
        .contains(&entity)
        .then_some(loaded.node_id)
}

fn with_removed_node_component_registry<T>(
    world: &mut World,
    f: impl FnOnce(&mut World, &NodeComponentRegistry) -> Result<T, NodeError>,
) -> Result<T, NodeError> {
    let registry = world
        .remove_resource::<NodeComponentRegistry>()
        .ok_or_else(|| {
            NodeError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "NodeComponentRegistry missing",
            ))
        })?;
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(world, &registry)));
    world.insert_resource(registry);

    match result {
        Ok(result) => result,
        Err(payload) => std::panic::resume_unwind(payload),
    }
}

/// System that ticks all active node load operations each frame, advancing state
/// based on asset loading progress. Runs in `Phase::EarlyUpdate`.
fn node_load_operation_tick_system(queue: Res<LoadedNodeRegistry>) {
    for op in queue.operations() {
        op.tick();
    }
}

/// Exclusive system that processes pending unloads and queued node loads
/// additively. Runs in `Phase::PostRender`.
fn loaded_node_system(world: &mut World) {
    let mut manager = match world.remove_resource::<LoadedNodeRegistry>() {
        Some(q) => q,
        None => return,
    };

    // 1. Process pending unloads: despawn entities owned by each loaded node.
    for node_id in manager.pending_unloads.drain(..) {
        // Collect entities that belong to this loaded node.
        let to_despawn: Vec<Entity> = world
            .all_entities()
            .filter(|&entity| {
                world
                    .get_component::<LoadedNodeOwner>(entity)
                    .is_some_and(|owner| owner.0 == node_id)
            })
            .collect();

        for entity in to_despawn {
            if world.is_alive(entity) {
                world.despawn(entity);
            }
        }

        manager.loaded_nodes.remove(&node_id);
    }

    // 2. Process ALL queued operations additively (not last-one-wins).
    let queued_indices: Vec<usize> = manager
        .operations
        .iter()
        .enumerate()
        .filter(|(_, op)| op.state() == NodeLoadOpState::Queued)
        .map(|(i, _)| i)
        .collect();

    for idx in queued_indices {
        let node_path = manager.operations[idx].node_path().to_string();

        let result = (|| -> Result<NodeLoadResult, NodeError> {
            let toml_str = crate::load::read_node_file(std::path::Path::new(&node_path))?;

            // Parse header to get node_id for duplicate check.
            let node_id = crate::load::parse_node_file(&toml_str)?.header.id;

            if manager.is_loaded(node_id) {
                return Err(NodeError::DuplicateNodeId(node_id));
            }

            with_removed_node_component_registry(world, |world, registry| {
                load_node(world, registry, &toml_str)
            })
        })();

        match result {
            Ok(load_result) => {
                // Attach LoadedNodeOwner to all spawned entities.
                mark_node_entities(world, &load_result.all_entities);
                world.register_component::<LoadedNodeOwner>("LoadedNodeOwner");
                for &entity in &load_result.all_entities {
                    world.add_component(entity, LoadedNodeOwner(load_result.node_id));
                }

                manager.operations[idx].set_node_id(load_result.node_id);

                manager.register_node(LoadedNode {
                    node_id: load_result.node_id,
                    name: load_result.node_name,
                    path: node_path,
                    root_entities: load_result.root_entities,
                });

                manager.operations[idx].mark_complete();
            }
            Err(_e) => {
                manager.operations[idx].mark_failed();
            }
        }
    }

    // 3. Clean up completed/cancelled/failed operations.
    manager.operations.retain(|op| {
        matches!(
            op.state(),
            NodeLoadOpState::Loading | NodeLoadOpState::Ready
        )
    });

    world.insert_resource(manager);
}

fn collect_node_asset_refs(
    registry: &NodeComponentRegistry,
    node_file: &NodeFile,
) -> Result<Vec<AssetId>, NodeError> {
    let mut refs = Vec::new();
    let mut seen = HashSet::new();

    for node in &node_file.nodes {
        for (component_key, value) in &node.components {
            let payload =
                try_decode_component_payload(component_key, value).map_err(|message| {
                    NodeError::ComponentDeserialize {
                        component: component_key.clone(),
                        message,
                    }
                })?;
            let descriptor = registry
                .get_by_descriptor_id(payload.descriptor_id)
                .ok_or_else(|| NodeError::UnknownComponent(payload.descriptor_id.to_string()))?;
            if let Some(collector) = &descriptor.asset_dependency_fn {
                for id in collector(&payload.fields)? {
                    if id != AssetId::NIL && seen.insert(id) {
                        refs.push(id);
                    }
                }
                continue;
            }
            let stable_fields =
                payload
                    .fields
                    .as_table()
                    .ok_or_else(|| NodeError::ComponentDeserialize {
                        component: descriptor.name.to_string(),
                        message: format!("{COMPONENT_FIELDS_FIELD} must be a table"),
                    })?;
            collect_asset_refs_from_fields(
                &descriptor.component_descriptor.key,
                &descriptor.component_descriptor.fields,
                Vec::new(),
                stable_fields,
                &mut refs,
                &mut seen,
            )?;
        }
    }

    Ok(refs)
}

fn collect_asset_refs_from_fields(
    component_key: &desc::DescriptorKey,
    fields: &[desc::FieldDescriptor],
    prefix: Vec<String>,
    stable_fields: &toml::Table,
    refs: &mut Vec<AssetId>,
    seen: &mut HashSet<AssetId>,
) -> Result<(), NodeError> {
    for field in fields {
        if !field.visibility.serializable {
            continue;
        }

        let mut path = prefix.clone();
        path.push(field.name.clone());

        if let desc::FieldType::Table { fields } = &field.ty {
            collect_asset_refs_from_fields(component_key, fields, path, stable_fields, refs, seen)?;
            continue;
        }

        let field_id = desc::FieldId::from_component_field(component_key, &path.join("."));
        if let Some(value) = stable_fields.get(&field_id.to_string()) {
            collect_asset_refs_from_value(&field.ty, value, refs, seen).map_err(|message| {
                NodeError::ComponentDeserialize {
                    component: component_key.to_string(),
                    message,
                }
            })?;
        }
    }
    Ok(())
}

fn collect_asset_refs_from_value(
    field_type: &desc::FieldType,
    value: &toml::Value,
    refs: &mut Vec<AssetId>,
    seen: &mut HashSet<AssetId>,
) -> Result<(), String> {
    match field_type {
        desc::FieldType::AssetRef { .. } => {
            let Some(text) = value.as_str() else {
                return Err("asset reference field must be an asset id string".to_string());
            };
            if text.is_empty() {
                return Ok(());
            }
            let id = text
                .parse::<AssetId>()
                .map_err(|err| format!("asset reference must be a valid asset id: {err}"))?;
            if id != AssetId::NIL && seen.insert(id) {
                refs.push(id);
            }
            Ok(())
        }
        desc::FieldType::Array { element } => {
            let Some(items) = value.as_array() else {
                return Err("asset reference array field must be an array".to_string());
            };
            for item in items {
                collect_asset_refs_from_value(element, item, refs, seen)?;
            }
            Ok(())
        }
        desc::FieldType::Table { fields } => {
            let Some(table) = value.as_table() else {
                return Err("asset reference table field must be a table".to_string());
            };
            for field in fields {
                if let Some(child) = table.get(&field.name) {
                    collect_asset_refs_from_value(&field.ty, child, refs, seen)?;
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn node_dependency_group(world: &mut World, node_path: &str) -> Result<GroupHandle, NodeError> {
    let toml_str = crate::load::read_node_file(std::path::Path::new(node_path))?;
    let node_file = crate::load::parse_node_file(&toml_str)?;
    let asset_refs = {
        let registry = world.resource::<NodeComponentRegistry>();
        collect_node_asset_refs(registry, &node_file)?
    };

    let server = world.resource_mut::<AssetServer>();
    let mut handles = Vec::with_capacity(asset_refs.len());
    for id in asset_refs {
        let handle = server.load_by_id_untyped(id).map_err(|err| {
            NodeError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                err.to_string(),
            ))
        })?;
        handles.push((id, handle));
    }
    Ok(GroupHandle::new(handles))
}

/// Start an async node load. Returns a `NodeLoadOperation` that tracks progress.
///
/// The node's assets are loaded in the background. Once ready, call
/// `op.allow_activation()` to queue node activation for end-of-frame.
pub fn load_node_async(world: &mut World, node_path: &str) -> NodeLoadOperation {
    let (group, failed) = match node_dependency_group(world, node_path) {
        Ok(group) => (group, false),
        Err(_) => (GroupHandle::new(vec![]), true),
    };
    let op = NodeLoadOperation::new(group, node_path.to_string());
    if failed {
        op.mark_failed();
    }

    let manager = world.resource_mut::<LoadedNodeRegistry>();
    manager.push_operation(op.clone());

    op
}

/// Request unloading a loaded node by ID.
/// The actual despawn happens at end-of-frame in the loaded-node system.
pub fn unload_node(world: &mut World, node_id: Uuid) -> bool {
    let manager = world.resource_mut::<LoadedNodeRegistry>();
    manager.request_unload(node_id)
}

pub fn register_node_console_commands(registry: &mut CommandRegistry) {
    registry.register_world_command(
        "node.load",
        "Load a node file into the world",
        |args, world| {
            if args.is_empty() {
                return CommandResult::Error("usage: node.load <path>".to_string());
            }

            match load_node_file_from_console(world, args[0]) {
                Ok(message) => CommandResult::Ok(Some(message)),
                Err(err) => CommandResult::Error(err.to_string()),
            }
        },
    );
}

fn load_node_file_from_console(world: &mut World, node_path: &str) -> Result<String, NodeError> {
    ensure_node_runtime(world);

    let toml_str = crate::load::read_node_file(std::path::Path::new(node_path))?;
    let node_id = crate::load::parse_node_file(&toml_str)?.header.id;

    if world.resource::<LoadedNodeRegistry>().is_loaded(node_id) {
        return Err(NodeError::DuplicateNodeId(node_id));
    }

    let load_result = load_node_into_world(world, &toml_str)?;
    world.register_component::<LoadedNodeOwner>("LoadedNodeOwner");
    for &entity in &load_result.all_entities {
        world.add_component(entity, LoadedNodeOwner(load_result.node_id));
    }

    let root_count = load_result.root_entities.len();
    let entity_count = load_result.all_entities.len();
    let node_name = load_result.node_name.clone();
    world
        .resource_mut::<LoadedNodeRegistry>()
        .register_node(LoadedNode {
            node_id: load_result.node_id,
            name: load_result.node_name,
            path: node_path.to_string(),
            root_entities: load_result.root_entities,
        });

    Ok(format!(
        "Loaded node '{node_name}' ({}) from {node_path}: {root_count} root(s), {entity_count} entities",
        load_result.node_id
    ))
}

/// Plugin that registers the node component registry and built-in serializable components.
pub struct NodePlugin;

pub fn register_layers_node_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name("Layers").is_some() {
        return;
    }

    let serialize_fn: crate::registry::SerializeFn = Arc::new(|world, entity| {
        let layers = world.get_component::<Layers>(entity)?;
        let mut table = toml::Table::new();
        table.insert("mask".to_string(), toml::Value::Integer(layers.0 as i64));
        Some(toml::Value::Table(table))
    });

    let deserialize_fn: crate::registry::DeserializeFn = Arc::new(|world, entity, value| {
        let table = value
            .as_table()
            .ok_or_else(|| NodeError::ComponentDeserialize {
                component: "Layers".to_string(),
                message: "expected TOML table".to_string(),
            })?;
        let mask = table
            .get("mask")
            .and_then(toml::Value::as_integer)
            .ok_or_else(|| NodeError::ComponentDeserialize {
                component: "Layers".to_string(),
                message: "field 'mask' must be an integer".to_string(),
            })?;
        if !(0..=u32::MAX as i64).contains(&mask) {
            return Err(NodeError::ComponentDeserialize {
                component: "Layers".to_string(),
                message: "field 'mask' must fit in u32".to_string(),
            });
        }
        world.add_component(entity, Layers(mask as u32));
        Ok(())
    });

    let mut component_descriptor = desc::ComponentDescriptor::new(
        desc::DescriptorKey::new("acacia.core.Layers").unwrap(),
        "Layers",
        "Layers",
        desc::ComponentCategory::Core,
        desc::ComponentClassification::authoring(),
    );
    component_descriptor.fields.push(desc::FieldDescriptor::new(
        "mask",
        "Mask",
        desc::FieldType::U32,
    ));

    registry.register_custom(NodeComponentDescriptor::with_component_descriptor(
        "Layers",
        component_descriptor,
        ComponentTypeId::of::<Layers>(),
        serialize_fn,
        deserialize_fn,
        None,
        Vec::new(),
    ));
}

fn propagate_transforms_system(world: &mut World) {
    world.propagate_transforms_3d();
    world.propagate_transforms_2d();
}

impl Plugin for NodePlugin {
    fn build(&self, app: &mut App) {
        ensure_node_runtime(&mut app.world);
        app.add_system(Phase::EarlyUpdate, node_load_operation_tick_system);
        app.add_exclusive_system_to_set(
            Phase::PreRender,
            "PropagateTransforms",
            propagate_transforms_system,
        );
        app.add_exclusive_system(Phase::PostRender, loaded_node_system);
    }
}

/// Convenience: save entities to a NodeFile, pulling registry from world resources.
pub fn save_world_node(
    world: &World,
    node_id: Uuid,
    name: &str,
    entities: &[Entity],
) -> Result<NodeFile, NodeError> {
    let registry = world.resource::<NodeComponentRegistry>();
    save_node(world, registry, node_id, name, entities)
}

/// Convenience: load a node into a world, pulling registry from world resources.
///
/// Does NOT attach `LoadedNodeOwner` -- caller is responsible for tagging
/// entities if they should belong to a specific loaded node.
pub fn load_node_into_world(
    world: &mut World,
    toml_str: &str,
) -> Result<NodeLoadResult, NodeError> {
    let result = with_removed_node_component_registry(world, |world, registry| {
        load_node(world, registry, toml_str)
    })?;
    mark_node_entities(world, &result.all_entities);
    Ok(result)
}

/// Convenience: load a parsed NodeFile into a world, pulling registry from
/// world resources.
///
/// Does NOT attach `LoadedNodeOwner` -- caller is responsible for tagging
/// entities if they should belong to a specific loaded node.
pub fn load_node_file_into_world(
    world: &mut World,
    node_file: &NodeFile,
) -> Result<NodeLoadResult, NodeError> {
    let result = with_removed_node_component_registry(world, |world, registry| {
        instantiate_node_file(world, registry, node_file, None)
    })?;
    mark_node_entities(world, &result.all_entities);
    Ok(result)
}

/// Like [`load_node_file_into_world`] but also returns the `source node UUID ->
/// spawned Entity` map (`NodeInstantiationResult::source_entities`).
///
/// The plain loader discards that map; the editor viewport needs it to map a
/// picked entity back to the authoring node id for selection. Behavior is
/// otherwise identical to `load_node_file_into_world` (no instance source path,
/// so no `NodeInstanceSource` components are attached).
pub fn load_node_file_into_world_with_sources(
    world: &mut World,
    node_file: &NodeFile,
) -> Result<NodeInstantiationResult, NodeError> {
    let result = with_removed_node_component_registry(world, |world, registry| {
        instantiate_node_file_with_sources(world, registry, node_file, None, None)
    })?;
    mark_node_entities(world, &result.load.all_entities);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::{component_storage_key, encode_component_payload, NodeData, NodeHeader};
    use crate::operation::NodeLoadOpState;
    use crate::save::{to_toml_string, write_node_file};
    use acacia_api_desc::{FieldDescriptor, FieldType};
    use acacia_app::App;
    use acacia_ecs::hierarchy::{Children, Parent};
    use acacia_ecs::transform3d::LocalTransform3D;
    use acacia_loader::AssetLoaderPlugin;
    use glam::{Quat, Vec3};
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
    struct CustomComponent {
        value: f32,
    }

    #[test]
    fn node_plugin_full_round_trip() {
        let mut app = App::new();
        app.add_plugin(NodePlugin);

        app.world.register_component::<Parent>("Parent");
        app.world.register_component::<Children>("Children");

        {
            let registry = app.world.resource_mut::<NodeComponentRegistry>();
            registry.register_with_fields::<CustomComponent>(
                "CustomComponent",
                vec![FieldDescriptor::new("value", "Value", FieldType::F32)],
            );
        }
        app.world
            .register_component::<CustomComponent>("CustomComponent");

        let root = app.world.spawn();
        app.world.assign_id(root);
        app.world.add_component(
            root,
            LocalTransform3D {
                position: Vec3::new(1.0, 2.0, 3.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        app.world
            .add_component(root, CustomComponent { value: 42.0 });

        let child = app.world.spawn();
        app.world.assign_id(child);
        app.world.add_component(
            child,
            LocalTransform3D {
                position: Vec3::new(4.0, 5.0, 6.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        app.world.set_parent(child, root);

        let node_file_id = Uuid::new_v4();
        let tree =
            save_world_node(&app.world, node_file_id, "Plugin Test", &[root, child]).unwrap();
        let toml_str = to_toml_string(&tree).unwrap();

        let mut app2 = App::new();
        app2.add_plugin(NodePlugin);
        app2.world.register_component::<Parent>("Parent");
        app2.world.register_component::<Children>("Children");
        {
            let registry = app2.world.resource_mut::<NodeComponentRegistry>();
            registry.register_with_fields::<CustomComponent>(
                "CustomComponent",
                vec![FieldDescriptor::new("value", "Value", FieldType::F32)],
            );
        }
        app2.world
            .register_component::<CustomComponent>("CustomComponent");

        let result = load_node_into_world(&mut app2.world, &toml_str).unwrap();

        assert_eq!(result.all_entities.len(), 2);
        assert_eq!(result.node_name, "Plugin Test");

        let root_uuid = app.world.get_entity_id(root).unwrap();
        let loaded_root = app2.world.lookup_by_id(root_uuid).unwrap();
        let custom = app2
            .world
            .get_component::<CustomComponent>(loaded_root)
            .unwrap();
        assert_eq!(custom.value, 42.0);
    }

    #[test]
    fn node_plugin_registers_node_asset_loader() {
        let mut app = App::new();
        app.add_plugin(NodePlugin);

        let id = acacia_core::AssetId::new();
        let node_file_id = Uuid::new_v4();
        let node_id = Uuid::new_v4();
        let toml = format!(
            r#"[node_file]
id = "{node_file_id}"
name = "Plugin Asset"
format_version = 1

[[node]]
id = "{node_id}"
name = "Root"
"#
        );

        let handle = app
            .world
            .resource::<AssetServer>()
            .load_from_bytes::<crate::NodeAsset>(id, toml.as_bytes());

        assert_eq!(handle.state(), acacia_loader::HandleState::Loaded);
        assert_eq!(handle.get().unwrap().0.header.name, "Plugin Asset");
    }

    #[test]
    fn loaded_node_registry_default() {
        let manager = LoadedNodeRegistry::new();
        assert!(manager.operations().is_empty());
        assert!(manager.loaded_nodes().is_empty());
    }

    fn temp_node_path(name: &str) -> std::path::PathBuf {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "acacia_node_test_{}_{}.acacia",
            name,
            Uuid::new_v4()
        ));
        path
    }

    fn minimal_node_file(name: &str) -> NodeFile {
        NodeFile {
            header: NodeHeader {
                id: Uuid::new_v4(),
                name: name.to_string(),
                format_version: 1,
                settings: Default::default(),
            },
            nodes: vec![NodeData {
                id: Uuid::new_v4(),
                name: "Root".to_string(),
                order: 0,
                parent: None,
                transform_3d: Default::default(),
                transform_2d: None,
                components: toml::Table::new(),
                scripts: toml::Table::new(),
                instance: None,
                overrides: None,
            }],
        }
    }

    #[test]
    fn load_node_async_returns_operation() {
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_plugin(NodePlugin);

        let path = temp_node_path("async_returns_operation");
        let tree = minimal_node_file("Async Test");
        write_node_file(&path, &tree).unwrap();

        let op = load_node_async(&mut app.world, path.to_str().unwrap());
        assert_eq!(op.state(), NodeLoadOpState::Loading);

        let manager = app.world.resource::<LoadedNodeRegistry>();
        assert_eq!(manager.operations().len(), 1);

        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn node_load_operation_tick_advances_state() {
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_plugin(NodePlugin);

        let path = temp_node_path("async_tick_ready");
        let tree = minimal_node_file("Async Ready");
        write_node_file(&path, &tree).unwrap();

        let op = load_node_async(&mut app.world, path.to_str().unwrap());

        app.update();

        assert_eq!(op.state(), NodeLoadOpState::Ready);
        assert!(op.is_ready());

        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn load_with_sources_maps_each_node_to_its_entity() {
        let mut app = App::new();
        app.add_plugin(NodePlugin);

        let tree = minimal_node_file("Pickable");
        let root_id = tree.nodes[0].id;

        let result = load_node_file_into_world_with_sources(&mut app.world, &tree).unwrap();

        // The map the editor viewport uses to resolve a picked entity back to its
        // authoring node id must cover every spawned node.
        assert_eq!(result.source_entities.len(), tree.nodes.len());
        let entity = result.source_entities[&root_id];
        assert!(result.load.all_entities.contains(&entity));
    }

    #[test]
    fn node_asset_refs_are_collected_from_stable_component_fields() {
        let mut registry = NodeComponentRegistry::new();
        registry.register_with_fields::<CustomComponent>(
            "CustomAssetComponent",
            vec![FieldDescriptor::new(
                "asset",
                "Asset",
                FieldType::AssetRef { asset_type: None },
            )],
        );

        let descriptor = registry.get_by_name("CustomAssetComponent").unwrap();
        let asset = AssetId::new();
        let mut fields = toml::Table::new();
        fields.insert("asset".to_string(), toml::Value::String(asset.to_string()));
        let payload =
            encode_component_payload(&descriptor.component_descriptor, toml::Value::Table(fields))
                .unwrap();

        let mut source = minimal_node_file("Asset Refs");
        let mut node = source.nodes.remove(0);
        node.components
            .insert(component_storage_key(descriptor.descriptor.id), payload);
        let node_file = NodeFile {
            header: NodeHeader {
                id: Uuid::new_v4(),
                name: "Asset Refs".to_string(),
                format_version: 1,
                settings: Default::default(),
            },
            nodes: vec![node],
        };

        let refs = collect_node_asset_refs(&registry, &node_file).unwrap();
        assert_eq!(refs, vec![asset]);
    }

    #[test]
    fn node_asset_refs_can_use_component_owned_collector() {
        let mut registry = NodeComponentRegistry::new();
        registry.register_with_fields::<CustomComponent>("CustomCollectorComponent", Vec::new());

        let asset = AssetId::new();
        let mut descriptor = registry
            .get_by_name("CustomCollectorComponent")
            .unwrap()
            .component_descriptor
            .clone();
        descriptor.display_name = "CustomCollectorComponent".to_string();

        let serialize_fn: crate::registry::SerializeFn =
            Arc::new(|_world, _entity| Some(toml::Value::Table(toml::Table::new())));
        let deserialize_fn: crate::registry::DeserializeFn =
            Arc::new(|_world, _entity, _value| Ok(()));
        let collected_asset = asset;
        registry.register_custom(
            NodeComponentDescriptor::with_component_descriptor(
                "CustomCollectorComponent",
                descriptor,
                ComponentTypeId::of::<CustomComponent>(),
                serialize_fn,
                deserialize_fn,
                None,
                Vec::new(),
            )
            .with_asset_dependency_collector(Arc::new(move |_| Ok(vec![collected_asset]))),
        );

        let descriptor = registry.get_by_name("CustomCollectorComponent").unwrap();
        let payload = encode_component_payload(
            &descriptor.component_descriptor,
            toml::Value::Table(Default::default()),
        )
        .unwrap();

        let mut source = minimal_node_file("Custom Asset Refs");
        let mut node = source.nodes.remove(0);
        node.components
            .insert(component_storage_key(descriptor.descriptor.id), payload);
        let node_file = NodeFile {
            header: NodeHeader {
                id: Uuid::new_v4(),
                name: "Custom Asset Refs".to_string(),
                format_version: 1,
                settings: Default::default(),
            },
            nodes: vec![node],
        };

        let refs = collect_node_asset_refs(&registry, &node_file).unwrap();
        assert_eq!(refs, vec![asset]);
    }

    #[test]
    fn load_node_async_missing_node_file_fails_operation() {
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_plugin(NodePlugin);

        let path = temp_node_path("missing");
        let op = load_node_async(&mut app.world, path.to_str().unwrap());

        assert_eq!(op.state(), NodeLoadOpState::Failed);
    }

    #[test]
    fn node_load_console_command_loads_node_immediately() {
        let path = temp_node_path("console_load");
        let tree = minimal_node_file("Console Load");
        write_node_file(&path, &tree).unwrap();

        let mut registry = CommandRegistry::new();
        register_node_console_commands(&mut registry);

        let mut world = World::new();
        let result =
            registry.execute_with_world(&format!("node.load {}", path.display()), Some(&mut world));

        match result {
            CommandResult::Ok(Some(text)) => {
                assert!(text.contains("Loaded node 'Console Load'"));
                assert_eq!(world.alive_count(), 1);
                assert_eq!(
                    world.resource::<LoadedNodeRegistry>().loaded_nodes().len(),
                    1
                );
            }
            other => panic!("expected successful node.load, got {other:?}"),
        }

        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn additive_load_two_nodes() {
        let mut world = World::new();
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        world.register_component::<Parent>("Parent");
        world.register_component::<Children>("Children");
        world.register_component::<LoadedNodeOwner>("LoadedNodeOwner");

        let mut registry = NodeComponentRegistry::new();
        registry.register_runtime::<LocalTransform3D>("LocalTransform3D");
        world.insert_resource(registry);
        world.insert_resource(LoadedNodeRegistry::new());

        let tree1_id = Uuid::new_v4();
        let tree1_toml = format!(
            r#"[node_file]
id = "{tree1_id}"
name = "Tree1"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000001"
name = "Node1"
order = 0

[node.transform_3d]
position = [1.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
        );

        let result1 = load_node_into_world(&mut world, &tree1_toml).unwrap();
        for &entity in &result1.all_entities {
            world.add_component(entity, LoadedNodeOwner(result1.node_id));
        }

        let mut manager = world.remove_resource::<LoadedNodeRegistry>().unwrap();
        manager.register_node(LoadedNode {
            node_id: result1.node_id,
            name: result1.node_name.clone(),
            path: "tree1.acacia".to_string(),
            root_entities: result1.root_entities.clone(),
        });
        world.insert_resource(manager);

        let tree2_id = Uuid::new_v4();
        let tree2_toml = format!(
            r#"[node_file]
id = "{tree2_id}"
name = "Tree2"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000002"
name = "Node2"
order = 0

[node.transform_3d]
position = [2.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
        );

        let result2 = load_node_into_world(&mut world, &tree2_toml).unwrap();
        for &entity in &result2.all_entities {
            world.add_component(entity, LoadedNodeOwner(result2.node_id));
        }

        let mut manager = world.remove_resource::<LoadedNodeRegistry>().unwrap();
        manager.register_node(LoadedNode {
            node_id: result2.node_id,
            name: result2.node_name.clone(),
            path: "tree2.acacia".to_string(),
            root_entities: result2.root_entities.clone(),
        });
        world.insert_resource(manager);

        // Both node_files are loaded.
        let manager = world.resource::<LoadedNodeRegistry>();
        assert_eq!(manager.loaded_nodes().len(), 2);
        assert!(manager.is_loaded(tree1_id));
        assert!(manager.is_loaded(tree2_id));

        // Both entities exist with correct owners.
        let e1 = result1.all_entities[0];
        let e2 = result2.all_entities[0];
        assert_eq!(
            world.get_component::<LoadedNodeOwner>(e1).unwrap().0,
            tree1_id
        );
        assert_eq!(
            world.get_component::<LoadedNodeOwner>(e2).unwrap().0,
            tree2_id
        );
    }

    #[test]
    fn unload_despawns_only_owned_entities() {
        let mut world = World::new();
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        world.register_component::<Parent>("Parent");
        world.register_component::<Children>("Children");
        world.register_component::<LoadedNodeOwner>("LoadedNodeOwner");

        let mut registry = NodeComponentRegistry::new();
        registry.register_runtime::<LocalTransform3D>("LocalTransform3D");
        world.insert_resource(registry);
        world.insert_resource(LoadedNodeRegistry::new());

        let tree1_id = Uuid::new_v4();
        let tree1_toml = format!(
            r#"[node_file]
id = "{tree1_id}"
name = "Tree1"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000010"
name = "TreeOneNode"
order = 0

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
        );

        let result1 = load_node_into_world(&mut world, &tree1_toml).unwrap();
        for &entity in &result1.all_entities {
            world.add_component(entity, LoadedNodeOwner(result1.node_id));
        }

        let mut manager = world.remove_resource::<LoadedNodeRegistry>().unwrap();
        manager.register_node(LoadedNode {
            node_id: result1.node_id,
            name: result1.node_name.clone(),
            path: "tree1.acacia".to_string(),
            root_entities: result1.root_entities.clone(),
        });
        world.insert_resource(manager);

        let tree2_id = Uuid::new_v4();
        let tree2_toml = format!(
            r#"[node_file]
id = "{tree2_id}"
name = "Tree2"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000020"
name = "TreeTwoNode"
order = 0

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
        );

        let result2 = load_node_into_world(&mut world, &tree2_toml).unwrap();
        for &entity in &result2.all_entities {
            world.add_component(entity, LoadedNodeOwner(result2.node_id));
        }

        let mut manager = world.remove_resource::<LoadedNodeRegistry>().unwrap();
        manager.register_node(LoadedNode {
            node_id: result2.node_id,
            name: result2.node_name.clone(),
            path: "tree2.acacia".to_string(),
            root_entities: result2.root_entities.clone(),
        });
        world.insert_resource(manager);

        let e1 = result1.all_entities[0];
        let e2 = result2.all_entities[0];
        assert!(world.is_alive(e1));
        assert!(world.is_alive(e2));

        // Unload tree 1.
        unload_node(&mut world, tree1_id);
        loaded_node_system(&mut world);

        // Tree 1 entity despawned, tree 2 survives.
        assert!(!world.is_alive(e1));
        assert!(world.is_alive(e2));

        let manager = world.resource::<LoadedNodeRegistry>();
        assert!(!manager.is_loaded(tree1_id));
        assert!(manager.is_loaded(tree2_id));
    }

    #[test]
    fn entity_without_owner_survives_unload() {
        let mut world = World::new();
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        world.register_component::<Parent>("Parent");
        world.register_component::<Children>("Children");
        world.register_component::<LoadedNodeOwner>("LoadedNodeOwner");

        let mut registry = NodeComponentRegistry::new();
        registry.register_runtime::<LocalTransform3D>("LocalTransform3D");
        world.insert_resource(registry);
        world.insert_resource(LoadedNodeRegistry::new());

        // Spawn a persistent entity (no LoadedNodeOwner).
        let persistent = world.spawn();
        world.assign_id(persistent);
        world.add_component(persistent, LocalTransform3D::default());

        let node_file_id = Uuid::new_v4();
        let tree_toml = format!(
            r#"[node_file]
id = "{node_file_id}"
name = "Tree"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000030"
name = "Owned"
order = 0

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
        );

        let result = load_node_into_world(&mut world, &tree_toml).unwrap();
        for &entity in &result.all_entities {
            world.add_component(entity, LoadedNodeOwner(result.node_id));
        }

        let mut manager = world.remove_resource::<LoadedNodeRegistry>().unwrap();
        manager.register_node(LoadedNode {
            node_id: result.node_id,
            name: result.node_name.clone(),
            path: "tree.acacia".to_string(),
            root_entities: result.root_entities.clone(),
        });
        world.insert_resource(manager);

        let owned = result.all_entities[0];
        assert!(world.is_alive(persistent));
        assert!(world.is_alive(owned));

        unload_node(&mut world, node_file_id);
        loaded_node_system(&mut world);

        assert!(world.is_alive(persistent));
        assert!(!world.is_alive(owned));
    }

    #[test]
    fn removing_owner_makes_entity_persistent() {
        let mut world = World::new();
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        world.register_component::<Parent>("Parent");
        world.register_component::<Children>("Children");
        world.register_component::<LoadedNodeOwner>("LoadedNodeOwner");

        let mut registry = NodeComponentRegistry::new();
        registry.register_runtime::<LocalTransform3D>("LocalTransform3D");
        world.insert_resource(registry);
        world.insert_resource(LoadedNodeRegistry::new());

        let node_file_id = Uuid::new_v4();
        let tree_toml = format!(
            r#"[node_file]
id = "{node_file_id}"
name = "Tree"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000040"
name = "WillBePersistent"
order = 0

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
        );

        let result = load_node_into_world(&mut world, &tree_toml).unwrap();
        for &entity in &result.all_entities {
            world.add_component(entity, LoadedNodeOwner(result.node_id));
        }

        let mut manager = world.remove_resource::<LoadedNodeRegistry>().unwrap();
        manager.register_node(LoadedNode {
            node_id: result.node_id,
            name: result.node_name.clone(),
            path: "tree.acacia".to_string(),
            root_entities: result.root_entities.clone(),
        });
        world.insert_resource(manager);

        let entity = result.all_entities[0];

        // Remove the owner to make entity persistent.
        world.remove_component::<LoadedNodeOwner>(entity);

        unload_node(&mut world, node_file_id);
        loaded_node_system(&mut world);

        // Entity survives because it no longer has LoadedNodeOwner.
        assert!(world.is_alive(entity));
    }

    #[test]
    fn duplicate_node_id_error() {
        let manager = LoadedNodeRegistry::new();
        let node_file_id = Uuid::new_v4();

        let mut manager = manager;
        manager.register_node(LoadedNode {
            node_id: node_file_id,
            name: "First".to_string(),
            path: "first.acacia".to_string(),
            root_entities: vec![],
        });

        assert!(manager.is_loaded(node_file_id));

        // Verifying the error variant exists and formats correctly.
        let err = NodeError::DuplicateNodeId(node_file_id);
        assert!(err.to_string().contains(&node_file_id.to_string()));
    }

    #[test]
    fn uuid_collision_across_nodes() {
        let mut world = World::new();
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        world.register_component::<Parent>("Parent");
        world.register_component::<Children>("Children");

        let mut registry = NodeComponentRegistry::new();
        registry.register_runtime::<LocalTransform3D>("LocalTransform3D");
        world.insert_resource(registry);

        let shared_entity_uuid = "00000000-0000-0000-0000-000000000099";

        let tree1_toml = format!(
            r#"[node_file]
id = "{}"
name = "Tree1"
format_version = 1

[[node]]
id = "{shared_entity_uuid}"
name = "Node"
order = 0

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#,
            Uuid::new_v4()
        );

        let tree2_toml = format!(
            r#"[node_file]
id = "{}"
name = "Tree2"
format_version = 1

[[node]]
id = "{shared_entity_uuid}"
name = "SameUuid"
order = 0

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#,
            Uuid::new_v4()
        );

        // Load tree 1 -- should succeed.
        let result1 = load_node_into_world(&mut world, &tree1_toml);
        assert!(result1.is_ok());

        // Load tree 2 with same entity UUID -- should fail.
        let result2 = load_node_into_world(&mut world, &tree2_toml);
        assert!(result2.is_err());
        assert!(matches!(result2.unwrap_err(), NodeError::DuplicateUuid(_)));
    }

    #[test]
    fn register_and_remove_node() {
        let mut manager = LoadedNodeRegistry::new();
        let id = Uuid::new_v4();

        manager.register_node(LoadedNode {
            node_id: id,
            name: "Test".to_string(),
            path: "test.acacia".to_string(),
            root_entities: vec![],
        });

        assert!(manager.is_loaded(id));
        assert_eq!(manager.get_node(id).unwrap().name, "Test");

        let removed = manager.remove_node(id);
        assert!(removed.is_some());
        assert!(!manager.is_loaded(id));
    }
}
