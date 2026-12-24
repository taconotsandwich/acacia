use alloc::string::{String, ToString};
use alloc::vec::Vec;

use acacia_core::__private::collections::{HashMap, HashSet};
use acacia_core::Entity;
use acacia_ecs::World;
use uuid::Uuid;

use crate::error::NodeError;
use crate::file::NodeFile;
use crate::instance::{NodeInstance, NodeInstanceSource};
use crate::registry::NodeComponentRegistry;

use super::common::{
    PreparedNodeFile, attach_sorted_script_fields, deserialize_sorted_node_components, finalize_loaded_node_tree,
    populate_sorted_node_hierarchy, prepare_and_validate_node_file,
};
use super::remap::topological_sort;
#[cfg(feature = "scripting")]
use super::validation::missing_managed_script_warnings;
use super::validation::{NodeLoadResult, despawn_entities, spawned_entity, validate_sorted_node_count};

pub(super) fn load_parsed(
    world: &mut World,
    registry: &NodeComponentRegistry,
    node_file: NodeFile,
    explicit_3d: &HashSet<Uuid>,
    instance_meta: Option<Vec<crate::node_instance::InstanceRootMeta>>,
) -> Result<NodeLoadResult, NodeError> {
    let PreparedNodeFile {
        node_file,
        left_out,
        dims,
        mut reference_tables,
    } = prepare_and_validate_node_file(world, registry, node_file, explicit_3d, true)?;

    let sorted_nodes = topological_sort(&node_file.nodes);
    validate_sorted_node_count(sorted_nodes.len(), node_file.nodes.len())?;

    let mut uuid_to_entity: HashMap<Uuid, Entity> = HashMap::new();
    let mut all_entities = Vec::with_capacity(sorted_nodes.len());
    #[cfg(feature = "scripting")]
    let mut warnings: Vec<String> = missing_managed_script_warnings(world, &node_file.nodes);
    #[cfg(not(feature = "scripting"))]
    let mut warnings: Vec<String> = Vec::new();

    if instance_meta.is_none()
        && let Some(instance_path) = node_file.nodes.iter().find_map(|node| node.instance.as_ref())
    {
        return Err(NodeError::InstanceResolverRequired(instance_path.to_string()));
    }

    // First pass: spawn entities and assign UUIDs.
    for node in &sorted_nodes {
        let entity = world.spawn();
        world.assign_specific_id(entity, node.id);
        uuid_to_entity.insert(node.id, entity);
        all_entities.push(entity);
    }

    // Second pass: set transforms and hierarchy.
    let root_entities =
        populate_sorted_node_hierarchy(world, &sorted_nodes, &dims, &uuid_to_entity, &all_entities, None)?;

    // A world document must have at least one root node. Reusable node assets
    // keep their stricter single-root gate in `instantiate_node_file_internal`.
    if root_entities.is_empty() {
        despawn_entities(world, &all_entities);
        return Err(NodeError::InvalidRootCount(root_entities.len()));
    }

    // Third pass: deserialize components.
    deserialize_sorted_node_components(world, registry, &sorted_nodes, &uuid_to_entity, &all_entities, None)?;

    // Fourth pass: attach PendingScriptFields for nodes with script data.
    attach_sorted_script_fields(
        world,
        &sorted_nodes,
        &uuid_to_entity,
        &all_entities,
        &mut reference_tables,
        None,
    )?;

    // Fifth pass: restore node instance metadata.
    if let Some(metas) = &instance_meta {
        if !metas.is_empty() {
            NodeInstance::register(world);
            NodeInstanceSource::register(world);
        }
        for meta in metas.iter().filter(|meta| !left_out.contains(&meta.instance_root_id)) {
            let root_entity = match spawned_entity(&uuid_to_entity, meta.instance_root_id) {
                Ok(entity) => entity,
                Err(err) => {
                    despawn_entities(world, &all_entities);
                    return Err(err);
                }
            };
            world.add_component(
                root_entity,
                NodeInstance {
                    source_path: meta.source_path.clone(),
                },
            );
            for member in meta
                .members
                .iter()
                .filter(|member| !left_out.contains(&member.expanded_id))
            {
                let entity = match spawned_entity(&uuid_to_entity, member.expanded_id) {
                    Ok(entity) => entity,
                    Err(err) => {
                        despawn_entities(world, &all_entities);
                        return Err(err);
                    }
                };
                world.add_component(
                    entity,
                    NodeInstanceSource {
                        asset_id: None,
                        source_path: member.source_path.clone(),
                        source_node: member.source_node_id,
                        instance_root: root_entity,
                    },
                );
            }
            warnings.extend(meta.warnings.iter().cloned());
        }
    }

    Ok(finalize_loaded_node_tree(
        world,
        node_file,
        root_entities,
        all_entities,
        warnings,
    ))
}
