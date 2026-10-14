use std::collections::{BTreeMap, HashMap, HashSet};

use acacia_core::Entity;
use acacia_ecs::{hierarchy::Parent, World};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_scripting_core::spawn::SpawnPlacement;

use super::super::entity::{NetworkEntityId, NetworkEntityMappings};
use super::plan::{SpawnLeasePlan, SpawnPlan};
use super::EcsIrClientApplyError;
use crate::core::net::ConnectionId;

fn physical(lease: SpawnLeasePlan) -> Option<Entity> {
    match lease {
        SpawnLeasePlan::Asset(entity)
        | SpawnLeasePlan::Reserved(entity)
        | SpawnLeasePlan::ExistingPhysical(entity) => Some(entity),
        SpawnLeasePlan::NewPhysical => None,
    }
}

pub(super) fn preflight(
    world: &World,
    peer: ConnectionId,
    spawns: &[SpawnPlan],
) -> Result<(), EcsIrClientApplyError> {
    let mappings = world
        .get_resource::<NetworkEntityMappings>()
        .ok_or(EcsIrClientApplyError::MissingMappings)?;
    let by_id: BTreeMap<_, _> = spawns
        .iter()
        .map(|spawn| (spawn.network_id, spawn))
        .collect();
    let by_entity: HashMap<_, _> = spawns
        .iter()
        .filter_map(|spawn| physical(spawn.lease).map(|entity| (entity, spawn)))
        .collect();
    let resolve = |id| -> Result<Option<Entity>, EcsIrClientApplyError> {
        if let Some(spawn) = by_id.get(&id) {
            return Ok(physical(spawn.lease));
        }
        let entity = mappings
            .resolve_inbound(peer, id)?
            .ok_or(EcsIrClientApplyError::UnknownNetworkEntity(id))?;
        if !world.is_alive(entity) {
            return Err(EcsIrClientApplyError::NodeHierarchy);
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
            .ok_or(EcsIrClientApplyError::NodeHierarchy)?;
        acacia_node::validate_dimension_edge_kinds(node.dimension, parent_dimension)
            .map_err(|_| EcsIrClientApplyError::NodeHierarchy)?;
        let Some(child) = physical(spawn.lease) else {
            continue;
        };
        let mut ancestor = parent_entity;
        let mut visited = HashSet::new();
        while let Some(entity) = ancestor {
            if entity == child || !visited.insert(entity) {
                return Err(EcsIrClientApplyError::NodeHierarchy);
            }
            ancestor = if let Some(node) = by_entity.get(&entity).and_then(|spawn| spawn.node) {
                node.parent.map(&resolve).transpose()?.flatten()
            } else {
                world.get_component::<Parent>(entity).map(|parent| parent.0)
            };
        }
    }
    Ok(())
}

pub(super) fn commit(world: &mut World, peer: ConnectionId, spawns: &[SpawnPlan]) {
    let nodes: Vec<_> = {
        let mappings = world.resource::<NetworkEntityMappings>();
        spawns
            .iter()
            .filter_map(|spawn| spawn.node)
            .map(|node| {
                let resolve = |id: NetworkEntityId| {
                    mappings
                        .resolve_inbound(peer, id)
                        .expect("node mapping is valid")
                        .expect("node mapping exists after spawn")
                };
                (
                    resolve(node.entity),
                    node.parent.map(resolve),
                    node.local_pose,
                )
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
            Some(SpawnPlacement::D2 {
                position,
                rotation,
                scale,
            }) => {
                *world
                    .get_component_mut::<acacia_ecs::transform2d::LocalTransform2D>(entity)
                    .expect("2D node was initialized") =
                    acacia_ecs::transform2d::LocalTransform2D {
                        position: glam::Vec2::from_array(position),
                        rotation,
                        scale: glam::Vec2::from_array(scale),
                    };
            }
            #[cfg(feature = "dimension-3d")]
            Some(SpawnPlacement::D3 {
                position,
                rotation,
                scale,
            }) => {
                *world
                    .get_component_mut::<acacia_ecs::transform3d::LocalTransform3D>(entity)
                    .expect("3D node was initialized") =
                    acacia_ecs::transform3d::LocalTransform3D {
                        position: glam::Vec3::from_array(position),
                        rotation: glam::Quat::from_array(rotation).normalize(),
                        scale: glam::Vec3::from_array(scale),
                    };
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
