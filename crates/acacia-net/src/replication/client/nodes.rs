use acacia_core::engine::ToGlam;
use std::collections::{BTreeMap, HashMap, HashSet};

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_node::NodeInstanceSource;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_scripting_core::spawn::SpawnPlacement;

use super::super::entity::{NetworkEntityId, NetworkEntityMappings};
use super::ClientApplyError;
use super::plan::SpawnPlan;
use crate::core::net::ConnectionId;

pub(super) fn preflight(world: &World, peer: ConnectionId, spawns: &[SpawnPlan]) -> Result<(), ClientApplyError> {
    let mappings = world
        .get_resource::<NetworkEntityMappings>()
        .ok_or(ClientApplyError::MissingMappings)?;
    let by_id: BTreeMap<_, _> = spawns.iter().map(|spawn| (spawn.network_id, spawn)).collect();
    let by_entity: HashMap<_, _> = spawns
        .iter()
        .filter_map(|spawn| spawn.lease.entity().map(|entity| (entity, spawn)))
        .collect();
    let resolve = |id| -> Result<Option<Entity>, ClientApplyError> {
        if let Some(spawn) = by_id.get(&id) {
            return Ok(spawn.lease.entity());
        }
        let entity = mappings
            .resolve(peer, id)
            .ok_or(ClientApplyError::UnknownNetworkEntity(id))?;
        if !world.is_alive(entity) {
            return Err(ClientApplyError::NodeHierarchy);
        }
        Ok(Some(entity))
    };
    for spawn in spawns {
        let Some(node) = spawn.node else { continue };
        let Some(parent_id) = node.parent else {
            continue;
        };
        let parent_entity = resolve(parent_id)?;
        let parent_dimension = by_id
            .get(&parent_id)
            .and_then(|spawn| spawn.node.map(|node| node.dimension))
            .or_else(|| parent_entity.and_then(|entity| acacia_node::node_dimension(world, entity)))
            .ok_or(ClientApplyError::NodeHierarchy)?;
        acacia_node::validate_dimension_edge_kinds(node.dimension, parent_dimension)
            .map_err(|_| ClientApplyError::NodeHierarchy)?;
        let Some(child) = spawn.lease.entity() else {
            continue;
        };
        let mut ancestor = parent_entity;
        let mut visited = HashSet::new();
        while let Some(entity) = ancestor {
            if entity == child || !visited.insert(entity) {
                return Err(ClientApplyError::NodeHierarchy);
            }
            ancestor = if let Some(node) = by_entity.get(&entity).and_then(|spawn| spawn.node) {
                node.parent.map(resolve).transpose()?.flatten()
            } else {
                world.get_component::<Parent>(entity).map(|parent| parent.0)
            };
        }
    }
    Ok(())
}

/// The nodes below `replica` that were made with it from its asset and that no
/// server named, each after the ones below it. They go with the replica. The
/// replicas below it are despawned on their own, and what a game put there is
/// not the client's.
pub(super) fn local_nodes(world: &World, mappings: &NetworkEntityMappings, replica: Entity) -> Vec<Entity> {
    let instance_of = |node| {
        let source = world.get_component::<NodeInstanceSource>(node);
        source.map(|source| source.instance_root)
    };
    let Some(instance) = instance_of(replica) else {
        return Vec::new();
    };
    let is_local = |node: &Entity| instance_of(*node) == Some(instance) && mappings.inbound_identity(*node).is_none();
    let children = |node| {
        let children = world.get_component::<Children>(node);
        children.map_or_else(Vec::new, |children| {
            children.0.iter().copied().filter(is_local).collect()
        })
    };
    let mut nodes = children(replica);
    let mut next = 0;
    while let Some(node) = nodes.get(next).copied() {
        nodes.extend(children(node));
        next += 1;
    }
    nodes.reverse();
    nodes
}

pub(super) fn commit(world: &mut World, peer: ConnectionId, spawns: &[SpawnPlan]) {
    let nodes: Vec<_> = {
        let mappings = world.resource::<NetworkEntityMappings>();
        spawns
            .iter()
            .filter_map(|spawn| spawn.node)
            .map(|node| {
                let resolve =
                    |id: NetworkEntityId| mappings.resolve(peer, id).expect("node mapping exists after spawn");
                (resolve(node.entity), node.parent.map(resolve), node.local_pose)
            })
            .collect()
    };
    if nodes.is_empty() {
        return;
    }
    // Remove authored edges first, so a valid authoritative reparent cannot be
    // mistaken for a cycle against the old asset hierarchy.
    for (entity, _, _) in &nodes {
        world.remove_parent(*entity);
    }
    for (entity, parent, pose) in nodes {
        if let Some(parent) = parent {
            world.set_parent(entity, parent);
        }
        match pose {
            #[cfg(feature = "dimension-2d")]
            Some(SpawnPlacement::D2(pose)) => {
                *world
                    .get_component_mut::<acacia_ecs::transform2d::Transform2D>(entity)
                    .expect("2D node was initialized") = acacia_ecs::transform2d::Transform2D::identity()
                    .with_local_position(pose.position.to_glam())
                    .with_local_rotation(pose.rotation)
                    .with_local_scale(pose.scale.to_glam());
            }
            #[cfg(feature = "dimension-3d")]
            Some(SpawnPlacement::D3(pose)) => {
                *world
                    .get_component_mut::<acacia_ecs::transform3d::Transform3D>(entity)
                    .expect("3D node was initialized") = acacia_ecs::transform3d::Transform3D::identity()
                    .with_local_position(pose.position.to_glam())
                    .with_local_rotation(pose.rotation.normalize().to_glam())
                    .with_local_scale(pose.scale.to_glam());
            }
            None => {}
            #[cfg(not(all(feature = "dimension-2d", feature = "dimension-3d")))]
            Some(_) => unreachable!("node dimension package was preflighted"),
        }
    }
    world.propagate_active_hierarchy();
    #[cfg(feature = "dimension-2d")]
    world.propagate_transforms_2d();
    #[cfg(feature = "dimension-3d")]
    world.propagate_transforms_3d();
}
