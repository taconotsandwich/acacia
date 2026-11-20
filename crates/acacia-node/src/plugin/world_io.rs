use alloc::vec::Vec;

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use acacia_core::Entity;
use acacia_ecs::World;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use uuid::Uuid;

use crate::error::NodeError;
use crate::file::NodeFile;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use crate::load::load_node;
use crate::load::{NodeInstantiationResult, NodeLoadResult, load_node_file};
use crate::plugin::runtime::{mark_node_entities, with_removed_node_component_registry};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use crate::registry::NodeComponentRegistry;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use crate::save::{RootCountPolicy, save_node_with_root_policy};

/// Convenience: save entities to a NodeFile, pulling registry from world resources.
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub fn save_world_node(
    world: &World,
    node_id: Uuid,
    name: &str,
    entities: &[Entity],
) -> Result<NodeFile, NodeError> {
    let registry = world.resource::<NodeComponentRegistry>();
    save_node_with_root_policy(
        world,
        &registry,
        node_id,
        name,
        entities,
        RootCountPolicy::OneOrMore,
    )
}

/// Convenience: load a node into a world, pulling registry from world resources.
///
/// Does NOT attach `LoadedNodeOwner` -- caller is responsible for tagging
/// entities if they should belong to a specific loaded node.
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub fn load_node_into_world(
    world: &mut World,
    toml_str: &str,
) -> Result<NodeLoadResult, NodeError> {
    let result = with_removed_node_component_registry(world, |world, registry| {
        load_node(world, registry, toml_str)
    })?;
    mark_node_entities(world, &result.all_entities);
    prepare_loaded(world, &result)?;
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
        #[cfg(feature = "std")]
        super::readiness::SceneAssets::new(world, registry, node_file)?.wait(world, registry);
        load_node_file(world, registry, node_file)
    })?;
    mark_node_entities(world, &result.all_entities);
    prepare_loaded(world, &result)?;
    Ok(result)
}

/// Like [`load_node_file_into_world`] but also returns the `source node UUID ->
/// spawned Entity` map (`NodeInstantiationResult::source_entities`).
///
/// The plain loader discards that map; the editor viewport needs it to map a
/// picked entity back to the authoring node id for selection. Authoring views
/// load progressively instead of waiting for game-scene activation readiness.
/// No instance source path or `NodeInstanceSource` components are attached.
pub fn load_node_file_into_world_with_sources(
    world: &mut World,
    node_file: &NodeFile,
) -> Result<NodeInstantiationResult, NodeError> {
    let source_ids = node_file
        .nodes
        .iter()
        .map(|node| node.id)
        .collect::<Vec<_>>();
    // Authoring views keep progressively loading: they are not game frames.
    let load = with_removed_node_component_registry(world, |world, registry| {
        load_node_file(world, registry, node_file)
    })?;
    mark_node_entities(world, &load.all_entities);
    prepare_loaded(world, &load)?;
    let source_entities = source_ids
        .into_iter()
        .filter_map(|id| world.lookup_by_id(id).map(|entity| (id, entity)))
        .collect();
    Ok(NodeInstantiationResult {
        load,
        source_entities,
    })
}

fn prepare_loaded(world: &mut World, loaded: &NodeLoadResult) -> Result<(), NodeError> {
    if let Err(error) = super::preparation::ScenePreparers::prepare(world) {
        for &entity in loaded.all_entities.iter().rev() {
            world.despawn(entity);
        }
        return Err(error);
    }
    Ok(())
}
