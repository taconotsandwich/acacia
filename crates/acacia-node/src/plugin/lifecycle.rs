use std::collections::HashSet;

use acacia_api_desc as desc;
use acacia_core::{AssetId, Entity};
use acacia_ecs::{Res, World};
use acacia_loader::{AssetServer, GroupHandle};
use uuid::Uuid;

use crate::error::NodeError;
use crate::file::{try_decode_component_payload, NodeFile, COMPONENT_FIELDS_FIELD};
use crate::load::{load_node, NodeLoadResult};
use crate::operation::{NodeLoadOpState, NodeLoadOperation};
use crate::plugin::registry::{LoadedNode, LoadedNodeOwner, LoadedNodeRegistry};
use crate::plugin::runtime::{mark_node_entities, with_removed_node_component_registry};
use crate::registry::NodeComponentRegistry;

/// System that ticks all active node load operations each frame, advancing state
/// based on asset loading progress. Runs in `Phase::EarlyUpdate`.
pub(super) fn node_load_operation_tick_system(queue: Res<LoadedNodeRegistry>) {
    for op in queue.operations() {
        op.tick();
    }
}

/// Exclusive system that processes pending unloads and queued node loads
/// additively. Runs in `Phase::PostRender`.
pub(super) fn loaded_node_system(world: &mut World) {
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

pub(super) fn collect_node_asset_refs(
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
    let mut node_file = crate::load::parse_node_file(&toml_str)?;
    crate::policy::apply_node_load_policy(world, &mut node_file);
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
