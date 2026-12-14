#[cfg(feature = "scripting")]
use alloc::borrow::ToOwned;
#[cfg(feature = "scripting")]
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use acacia_core::__private::collections::{HashMap, HashSet};
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ecs::tags::Name;
#[cfg(feature = "dimension-2d")]
use acacia_ecs::transform2d::LocalTransform2D;
#[cfg(feature = "dimension-3d")]
use acacia_ecs::transform3d::LocalTransform3D;
#[cfg(feature = "scripting")]
use acacia_script_fields::PendingScriptFields;
#[cfg(feature = "managed-scripting")]
use acacia_script_fields::ScriptReferenceTable;
use uuid::Uuid;

use crate::error::NodeError;
#[cfg(feature = "scripting")]
use crate::file::metadata::{component_fields_without_metadata, component_table_enabled};
use crate::file::{NodeData, NodeFile};
use crate::plugin::NodeDimension;
use crate::registry::NodeComponentRegistry;

use super::NodeRootPlacement;
use super::components::deserialize_node_components;
use super::node_name::validate_node_name;
#[cfg(feature = "scripting")]
use super::remap::remap_node_ref_fields;
#[cfg(feature = "dimension-2d")]
use super::transforms::{local_transform_2d_from_data, validate_root_transform_2d_override};
#[cfg(feature = "dimension-3d")]
use super::transforms::{local_transform_from_data, validate_root_transform_override};
#[cfg(feature = "managed-scripting")]
use super::validation::attach_reference_tables;
#[cfg(feature = "managed-scripting")]
use super::validation::prepare_reference_tables;
#[cfg(not(feature = "managed-scripting"))]
use super::validation::reject_reference_tables_without_scripting;
use super::validation::{
    NodeLoadResult, despawn_entities, resolve_node_dimensions, spawned_entity, validate_dimensional_hierarchy,
    validate_parent_refs, validate_script_tables, validate_unique_node_ids,
};

#[cfg(feature = "managed-scripting")]
type ReferenceTableMap = HashMap<Uuid, ScriptReferenceTable>;
#[cfg(not(feature = "managed-scripting"))]
type ReferenceTableMap = ();

pub(super) struct PreparedNodeFile {
    pub(super) node_file: NodeFile,
    pub(super) dims: HashMap<Uuid, NodeDimension>,
    #[cfg_attr(not(feature = "managed-scripting"), allow(dead_code))]
    pub(super) reference_tables: ReferenceTableMap,
}

pub(super) fn prepare_and_validate_node_file(
    world: &mut World,
    registry: &NodeComponentRegistry,
    mut node_file: NodeFile,
    explicit_3d: &HashSet<Uuid>,
    reject_existing_world_uuids: bool,
) -> Result<PreparedNodeFile, NodeError> {
    #[cfg(feature = "scripting")]
    crate::node_instance::normalize_loaded_script_layers(world, &mut node_file)?;

    crate::policy::apply_node_load_policy(world, &mut node_file);

    #[cfg(feature = "managed-scripting")]
    let reference_tables = prepare_reference_tables(world, registry, &mut node_file.nodes)?;
    #[cfg(not(feature = "managed-scripting"))]
    let reference_tables = ();
    #[cfg(not(feature = "managed-scripting"))]
    {
        let _ = registry;
        reject_reference_tables_without_scripting(&node_file.nodes)?;
    }
    validate_script_tables(&node_file.nodes)?;
    validate_unique_node_ids(&node_file.nodes)?;

    if reject_existing_world_uuids {
        for node in &node_file.nodes {
            if world.lookup_by_id(node.id).is_some() {
                return Err(NodeError::DuplicateUuid(node.id));
            }
        }
    }
    validate_parent_refs(&node_file.nodes)?;

    let dims = resolve_node_dimensions(&node_file, explicit_3d)?;
    validate_dimensional_hierarchy(&node_file.nodes, &dims)?;

    Ok(PreparedNodeFile {
        node_file,
        dims,
        reference_tables,
    })
}

fn attach_node_transform_and_name(
    world: &mut World,
    node: &NodeData,
    entity: Entity,
    dimension: NodeDimension,
    root_placement: Option<NodeRootPlacement>,
) -> Result<(), NodeError> {
    let is_root = node.parent.is_none();
    if is_root {
        let placement_matches = match root_placement {
            None => true,
            #[cfg(feature = "dimension-2d")]
            Some(NodeRootPlacement::D2(_)) => dimension == NodeDimension::D2,
            #[cfg(feature = "dimension-3d")]
            Some(NodeRootPlacement::D3(_)) => dimension == NodeDimension::D3,
        };
        if !placement_matches {
            return Err(NodeError::InvalidRootPlacement {
                node: node.id,
                root_kind: dimension.as_serialized_key().to_string(),
            });
        }
    }

    world.register_component::<NodeDimension>("NodeDimension");
    world.add_component(entity, dimension);
    attach_node_transform(world, node, entity, dimension, is_root, root_placement)?;

    Name::register(world);
    validate_node_name(node.id, &node.name)?;
    if !node.name.is_empty() {
        world.add_component(entity, Name::new(node.name.to_string()));
    }
    Ok(())
}

fn attach_node_transform(
    world: &mut World,
    node: &NodeData,
    entity: Entity,
    dimension: NodeDimension,
    is_root: bool,
    root_placement: Option<NodeRootPlacement>,
) -> Result<(), NodeError> {
    #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
    let _ = (world, node, entity);
    match dimension {
        NodeDimension::General => {}
        NodeDimension::D2 => {
            #[cfg(feature = "dimension-2d")]
            {
                let local_2d = match (is_root, root_placement) {
                    (true, Some(NodeRootPlacement::D2(transform))) => {
                        validate_root_transform_2d_override(node.id, transform)?
                    }
                    #[cfg(feature = "dimension-3d")]
                    (true, Some(NodeRootPlacement::D3(_))) => unreachable!("placement was validated"),
                    _ => {
                        let t2 = node.transform_2d.clone().unwrap_or_default();
                        local_transform_2d_from_data(node.id, &t2)?
                    }
                };
                world.register_component::<LocalTransform2D>("LocalTransform2D");
                world.add_component(entity, local_2d);
            }
            #[cfg(not(feature = "dimension-2d"))]
            {
                let _ = (is_root, root_placement);
                unreachable!("dimension support is validated before entities are spawned");
            }
        }
        NodeDimension::D3 => {
            #[cfg(feature = "dimension-3d")]
            {
                let local_transform = match (is_root, root_placement) {
                    (true, Some(NodeRootPlacement::D3(transform))) => {
                        validate_root_transform_override(node.id, transform)?
                    }
                    #[cfg(feature = "dimension-2d")]
                    (true, Some(NodeRootPlacement::D2(_))) => unreachable!("placement was validated"),
                    _ => {
                        let t3 = node.transform_3d.clone().unwrap_or_default();
                        local_transform_from_data(node.id, &t3)?
                    }
                };
                world.register_component::<LocalTransform3D>("LocalTransform3D");
                world.add_component(entity, local_transform);
            }
            #[cfg(not(feature = "dimension-3d"))]
            {
                let _ = (is_root, root_placement);
                unreachable!("dimension support is validated before entities are spawned");
            }
        }
    }
    Ok(())
}

pub(super) fn populate_sorted_node_hierarchy(
    world: &mut World,
    sorted_nodes: &[&NodeData],
    dims: &HashMap<Uuid, NodeDimension>,
    uuid_to_entity: &HashMap<Uuid, Entity>,
    all_entities: &[Entity],
    root_placement: Option<NodeRootPlacement>,
) -> Result<Vec<Entity>, NodeError> {
    let mut root_entities = Vec::new();
    for node in sorted_nodes {
        let entity = match spawned_entity(uuid_to_entity, node.id) {
            Ok(entity) => entity,
            Err(err) => {
                despawn_entities(world, all_entities);
                return Err(err);
            }
        };

        if let Err(err) = attach_node_transform_and_name(world, node, entity, dims[&node.id], root_placement) {
            despawn_entities(world, all_entities);
            return Err(err);
        }

        match node.parent {
            Some(parent_uuid) => {
                let parent_entity = match spawned_entity(uuid_to_entity, parent_uuid) {
                    Ok(parent_entity) => parent_entity,
                    Err(err) => {
                        despawn_entities(world, all_entities);
                        return Err(err);
                    }
                };
                world.set_parent(entity, parent_entity);
            }
            None => root_entities.push(entity),
        }
    }
    Ok(root_entities)
}

pub(super) fn deserialize_sorted_node_components(
    world: &mut World,
    registry: &NodeComponentRegistry,
    sorted_nodes: &[&NodeData],
    uuid_to_entity: &HashMap<Uuid, Entity>,
    all_entities: &[Entity],
) -> Result<(), NodeError> {
    for node in sorted_nodes {
        let entity = match spawned_entity(uuid_to_entity, node.id) {
            Ok(entity) => entity,
            Err(err) => {
                despawn_entities(world, all_entities);
                return Err(err);
            }
        };

        if let Err(err) = deserialize_node_components(world, registry, entity, node) {
            despawn_entities(world, all_entities);
            return Err(err);
        }
    }
    Ok(())
}

#[cfg(feature = "scripting")]
fn encode_node_script_payload(
    world: &World,
    node_id: Uuid,
    script_name: &str,
    script_table: &acacia_binary::Table,
    authoring_to_new: Option<&HashMap<Uuid, Uuid>>,
) -> Result<Vec<u8>, NodeError> {
    let fields = component_fields_without_metadata(script_table);
    let encoded = if let Some(authoring_to_new) = authoring_to_new {
        let mut value = acacia_binary::Value::Table(fields);
        remap_node_ref_fields(world, node_id, script_name, &mut value, authoring_to_new)?;
        acacia_binary::binary_value::encode(&value)
    } else {
        acacia_binary::binary_value::encode_table(&fields)
    };
    encoded.map_err(|error| NodeError::ScriptFieldNormalization {
        script: script_name.to_owned(),
        message: format!("fields cannot be encoded: {error}"),
    })
}

pub(super) fn attach_sorted_script_fields(
    world: &mut World,
    sorted_nodes: &[&NodeData],
    uuid_to_entity: &HashMap<Uuid, Entity>,
    all_entities: &[Entity],
    reference_tables: &mut ReferenceTableMap,
    remap_authoring_refs: bool,
) -> Result<(), NodeError> {
    #[cfg(feature = "managed-scripting")]
    if let Err(err) = attach_reference_tables(world, sorted_nodes, uuid_to_entity, reference_tables) {
        despawn_entities(world, all_entities);
        return Err(err);
    }
    #[cfg(not(feature = "managed-scripting"))]
    let _ = reference_tables;
    #[cfg(not(feature = "scripting"))]
    let _ = (world, sorted_nodes, uuid_to_entity, all_entities);

    #[cfg(feature = "scripting")]
    {
        let authoring_to_new: Option<HashMap<Uuid, Uuid>> = remap_authoring_refs.then(|| {
            uuid_to_entity
                .iter()
                .filter_map(|(authoring_id, entity)| world.get_entity_id(*entity).map(|new_id| (*authoring_id, new_id)))
                .collect()
        });
        for node in sorted_nodes {
            if node.scripts.is_empty() {
                continue;
            }
            let entity = match spawned_entity(uuid_to_entity, node.id) {
                Ok(entity) => entity,
                Err(err) => {
                    despawn_entities(world, all_entities);
                    return Err(err);
                }
            };
            let mut pending = PendingScriptFields::default();
            for (script_name, value) in &node.scripts {
                let script_table = value.as_table().expect("script tables were validated before spawning");
                let enabled = component_table_enabled(script_table);
                let payload = match encode_node_script_payload(
                    world,
                    node.id,
                    script_name,
                    script_table,
                    authoring_to_new.as_ref(),
                ) {
                    Ok(payload) => payload,
                    Err(err) => {
                        despawn_entities(world, all_entities);
                        return Err(err);
                    }
                };
                pending.insert_authored_fields_with_enabled(script_name.clone(), payload, enabled);
            }
            if !pending.scripts.is_empty() {
                PendingScriptFields::register(world);
                world.add_component(entity, pending);
            }
        }
    }
    #[cfg(not(feature = "scripting"))]
    let _ = remap_authoring_refs;
    Ok(())
}

pub(super) fn finalize_loaded_node_tree(
    world: &mut World,
    node_file: NodeFile,
    root_entities: Vec<Entity>,
    all_entities: Vec<Entity>,
    warnings: Vec<String>,
) -> NodeLoadResult {
    // Propagate transforms. 2D and 3D operate on disjoint archetypes; running
    // both is safe and required when a single file mixes 2D and 3D root nodes.
    world.propagate_active_hierarchy();
    #[cfg(feature = "dimension-3d")]
    world.propagate_transforms_3d();
    #[cfg(feature = "dimension-2d")]
    world.propagate_transforms_2d();

    for warning in &warnings {
        tracing::warn!("{warning}");
    }

    NodeLoadResult {
        node_id: node_file.header.id,
        node_name: node_file.header.name,
        root_entities,
        all_entities,
        warnings,
    }
}
