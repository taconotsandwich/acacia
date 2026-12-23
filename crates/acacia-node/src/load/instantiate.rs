use alloc::string::{String, ToString};
use alloc::vec::Vec;

use acacia_core::__private::collections::{HashMap, HashSet};
use acacia_core::Entity;
use acacia_ecs::World;
use uuid::Uuid;

use crate::error::NodeError;
use crate::file::NodeFile;
use crate::instance::NodeInstanceSource;
use crate::registry::NodeComponentRegistry;

use super::NodeRootPlacement;
use super::common::{
    PreparedNodeFile, attach_sorted_script_fields, deserialize_sorted_node_components, finalize_loaded_node_tree,
    populate_sorted_node_hierarchy, prepare_and_validate_node_file,
};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use super::format::parse_node_file;
use super::remap::topological_sort;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use super::validation::explicit_transform_3d_ids;
#[cfg(feature = "scripting")]
use super::validation::missing_managed_script_warnings;
use super::validation::{
    NodeInstantiationOptions, NodeInstantiationResult, NodeLoadResult, despawn_entities, spawned_entity,
    validate_instantiation_targets, validate_sorted_node_count,
};

/// Instantiate a reusable node asset from a TOML string into a World.
///
/// Unlike `load_node`, each entity receives a fresh UUID (via `assign_id`)
/// so the same source node asset can be instantiated multiple times without collisions.
/// An optional root placement overrides the transform of the root entity.
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub fn instantiate_node_asset(
    world: &mut World,
    registry: &NodeComponentRegistry,
    toml_str: &str,
    root_placement: Option<NodeRootPlacement>,
) -> Result<NodeLoadResult, NodeError> {
    instantiate_node_asset_internal(world, registry, toml_str, root_placement, None).map(|result| result.load)
}

pub fn instantiate_node_file(
    world: &mut World,
    registry: &NodeComponentRegistry,
    node_file: &NodeFile,
    root_placement: Option<NodeRootPlacement>,
) -> Result<NodeLoadResult, NodeError> {
    // No raw TOML on this path, so explicit-3d presence is unavailable;
    // disagreement detection that depends on an explicit `[node.transform_3d]`
    // table cannot run for a caller that hands us an already-parsed file.
    instantiate_node_file_internal(
        world,
        registry,
        node_file.clone(),
        &HashSet::new(),
        NodeInstantiationOptions {
            root_placement,
            ..Default::default()
        },
    )
    .map(|result| result.load)
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub fn instantiate_node_asset_with_sources(
    world: &mut World,
    registry: &NodeComponentRegistry,
    toml_str: &str,
    root_placement: Option<NodeRootPlacement>,
    source_path: Option<&str>,
) -> Result<NodeInstantiationResult, NodeError> {
    instantiate_node_asset_internal(world, registry, toml_str, root_placement, source_path)
}

pub fn instantiate_node_file_with_sources(
    world: &mut World,
    registry: &NodeComponentRegistry,
    node_file: &NodeFile,
    options: NodeInstantiationOptions<'_>,
) -> Result<NodeInstantiationResult, NodeError> {
    // See `instantiate_node_file`: no raw TOML, so no explicit-3d presence set.
    instantiate_node_file_internal(world, registry, node_file.clone(), &HashSet::new(), options)
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
fn instantiate_node_asset_internal(
    world: &mut World,
    registry: &NodeComponentRegistry,
    toml_str: &str,
    root_placement: Option<NodeRootPlacement>,
    source_path: Option<&str>,
) -> Result<NodeInstantiationResult, NodeError> {
    let explicit_3d = explicit_transform_3d_ids(toml_str);
    let node_file = parse_node_file(toml_str)?;
    instantiate_node_file_internal(
        world,
        registry,
        node_file,
        &explicit_3d,
        NodeInstantiationOptions {
            root_placement,
            source_path,
            ..Default::default()
        },
    )
}

fn instantiate_node_file_internal(
    world: &mut World,
    registry: &NodeComponentRegistry,
    node_file: NodeFile,
    explicit_3d: &HashSet<Uuid>,
    options: NodeInstantiationOptions<'_>,
) -> Result<NodeInstantiationResult, NodeError> {
    let NodeInstantiationOptions {
        asset_id,
        root_placement,
        source_path,
        targets,
    } = options;
    let PreparedNodeFile {
        node_file,
        left_out,
        dims,
        mut reference_tables,
    } = prepare_and_validate_node_file(world, registry, node_file, explicit_3d, false)?;

    let sorted_nodes = topological_sort(&node_file.nodes);
    validate_sorted_node_count(sorted_nodes.len(), node_file.nodes.len())?;
    let root_count = node_file.nodes.iter().filter(|node| node.parent.is_none()).count();
    if root_count != 1 {
        return Err(NodeError::InvalidRootCount(root_count));
    }
    if let Some(targets) = targets {
        validate_instantiation_targets(world, &node_file.nodes, &left_out, targets)?;
        for node in &left_out {
            world.release_reserved_entity(targets[node]);
        }
    }

    let mut uuid_to_entity: HashMap<Uuid, Entity> = HashMap::new();
    let mut authoring_to_new: HashMap<Uuid, Uuid> = HashMap::new();
    let mut all_entities = Vec::with_capacity(sorted_nodes.len());
    #[cfg(feature = "scripting")]
    let warnings: Vec<String> = missing_managed_script_warnings(world, &node_file.nodes);
    #[cfg(not(feature = "scripting"))]
    let warnings: Vec<String> = Vec::new();

    // First pass: spawn entities and assign fresh UUIDs.
    for node in &sorted_nodes {
        let entity = match targets {
            Some(targets) => {
                let entity = targets[&node.id];
                world.flush_reserved_entity(entity);
                entity
            }
            None => world.spawn(),
        };
        authoring_to_new.insert(node.id, world.assign_id(entity));
        uuid_to_entity.insert(node.id, entity);
        all_entities.push(entity);
    }

    // Second pass: set transforms and hierarchy.
    let root_entities = populate_sorted_node_hierarchy(
        world,
        &sorted_nodes,
        &dims,
        &uuid_to_entity,
        &all_entities,
        root_placement,
    )?;

    if source_path.is_some() || asset_id.is_some() {
        let source_path = source_path.unwrap_or_default();
        let instance_root = root_entities[0];
        NodeInstanceSource::register(world);
        for node in &sorted_nodes {
            let entity = match spawned_entity(&uuid_to_entity, node.id) {
                Ok(entity) => entity,
                Err(err) => {
                    despawn_entities(world, &all_entities);
                    return Err(err);
                }
            };
            world.add_component(
                entity,
                NodeInstanceSource {
                    asset_id,
                    source_path: source_path.to_string(),
                    source_node: node.id,
                    instance_root,
                },
            );
        }
    }

    // Third pass: deserialize components.
    deserialize_sorted_node_components(
        world,
        registry,
        &sorted_nodes,
        &uuid_to_entity,
        &all_entities,
        Some(&authoring_to_new),
    )?;

    // Fourth pass: attach PendingScriptFields for nodes with script data.
    attach_sorted_script_fields(
        world,
        &sorted_nodes,
        &uuid_to_entity,
        &all_entities,
        &mut reference_tables,
        Some(&authoring_to_new),
    )?;

    Ok(NodeInstantiationResult {
        load: finalize_loaded_node_tree(world, node_file, root_entities, all_entities, warnings),
        source_entities: uuid_to_entity,
    })
}
