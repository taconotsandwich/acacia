use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_node::NodeInstanceSource;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_scripting_core::spawn::SpawnPlacement;

use super::super::ecs_ir_wire::{EcsIrNode, EcsIrNodeSource};
use super::super::entity::NetworkEntityId;
use super::current::CurrentScripts;
use super::errors::EcsIrServerError;

/// One replicated script opts its entire authored instance into replication.
pub(super) fn collect_groups(
    world: &World,
    replicated: &mut Vec<Entity>,
) -> Result<HashMap<Entity, Entity>, EcsIrServerError> {
    let roots: HashSet<_> = replicated
        .iter()
        .filter_map(|entity| {
            world
                .get_component::<NodeInstanceSource>(*entity)
                .and_then(|source| source.asset_id.map(|_| source.instance_root))
        })
        .collect();
    let mut groups = HashMap::new();
    if roots.is_empty() {
        replicated.dedup();
        return Ok(groups);
    }
    for entity in world.entities(acacia_ecs::IncludeInactive) {
        let Some(source) = world.get_component::<NodeInstanceSource>(entity) else {
            continue;
        };
        if !roots.contains(&source.instance_root) {
            continue;
        }
        let valid = world
            .get_component::<NodeInstanceSource>(source.instance_root)
            .is_some_and(|root| {
                root.instance_root == source.instance_root
                    && root.asset_id.is_some()
                    && root.asset_id == source.asset_id
            });
        if !valid {
            return Err(EcsIrServerError::InvalidNodeInstance {
                root: source.instance_root,
            });
        }
        groups.insert(entity, source.instance_root);
        replicated.push(entity);
    }
    replicated.sort_unstable_by_key(|entity| (entity.index(), entity.generation()));
    replicated.dedup();
    Ok(groups)
}

pub(super) fn snapshot(
    world: &World,
    current: &CurrentScripts,
    id: NetworkEntityId,
    visible: &BTreeSet<NetworkEntityId>,
) -> Result<Option<EcsIrNode>, EcsIrServerError> {
    let entity = current.local_entities[&id];
    let Some(dimension) = acacia_node::node_dimension(world, entity) else {
        return Ok(None);
    };
    let mut node = EcsIrNode::new(id, dimension);
    let registry = world.resource::<super::super::entity::NetworkEntityRegistry>();
    node.parent = world
        .get_component::<acacia_ecs::hierarchy::Parent>(entity)
        .and_then(|parent| registry.id_for(parent.0))
        .filter(|parent| visible.contains(parent));
    if let Some(source) = world.get_component::<NodeInstanceSource>(entity) {
        if let Some(asset) = source.asset_id {
            node.source = Some(EcsIrNodeSource {
                asset,
                source_node: source.source_node,
                instance_root: registry.id_for(source.instance_root).ok_or(
                    EcsIrServerError::MissingNetworkIdentity {
                        entity: source.instance_root,
                    },
                )?,
            });
        }
    }
    // A parent outside the replicated graph cannot be resolved by the peer.
    // In that case flatten the initial pose into world space.
    #[cfg(feature = "dimension-2d")]
    if dimension == acacia_node::NodeDimension::D2 {
        use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
        let pose = if node.parent.is_some() {
            world
                .get_component::<LocalTransform2D>(entity)
                .map(|pose| *pose)
        } else {
            world
                .get_component::<GlobalTransform2D>(entity)
                .map(|pose| {
                    let (scale, rotation, position) = pose.affine().to_scale_angle_translation();
                    LocalTransform2D {
                        position,
                        rotation,
                        scale,
                    }
                })
                .or_else(|| {
                    world
                        .get_component::<LocalTransform2D>(entity)
                        .map(|pose| *pose)
                })
        }
        .ok_or(EcsIrServerError::MissingNodePose { entity })?;
        node.local_pose = Some(SpawnPlacement::D2 {
            position: pose.position.to_array(),
            rotation: pose.rotation,
            scale: pose.scale.to_array(),
        });
    }
    #[cfg(feature = "dimension-3d")]
    if dimension == acacia_node::NodeDimension::D3 {
        use acacia_ecs::transform3d::{GlobalTransform3D, LocalTransform3D};
        let pose = if node.parent.is_some() {
            world
                .get_component::<LocalTransform3D>(entity)
                .map(|pose| *pose)
        } else {
            world
                .get_component::<GlobalTransform3D>(entity)
                .map(|pose| LocalTransform3D {
                    position: pose.position,
                    rotation: pose.rotation,
                    scale: pose.scale,
                })
                .or_else(|| {
                    world
                        .get_component::<LocalTransform3D>(entity)
                        .map(|pose| *pose)
                })
        }
        .ok_or(EcsIrServerError::MissingNodePose { entity })?;
        node.local_pose = Some(SpawnPlacement::D3 {
            position: pose.position.to_array(),
            rotation: pose.rotation.to_array(),
            scale: pose.scale.to_array(),
        });
    }
    Ok(Some(node))
}

pub(super) fn ordered_spawn_groups(
    world: &World,
    current: &CurrentScripts,
    spawns: &[NetworkEntityId],
) -> Result<Vec<Vec<NetworkEntityId>>, EcsIrServerError> {
    let mut groups = BTreeMap::<NetworkEntityId, Vec<NetworkEntityId>>::new();
    let root_for = |id| current.group_roots.get(&id).copied().unwrap_or(id);
    for id in spawns {
        groups.entry(root_for(*id)).or_default().push(*id);
    }
    let registry = world.resource::<super::super::entity::NetworkEntityRegistry>();
    let mut dependencies = BTreeMap::<NetworkEntityId, BTreeSet<NetworkEntityId>>::new();
    let mut dependents = BTreeMap::<NetworkEntityId, BTreeSet<NetworkEntityId>>::new();
    for (root, members) in &groups {
        if current
            .node_groups
            .get(root)
            .is_some_and(|all| all.len() != members.len())
        {
            return Err(EcsIrServerError::InvalidNodeHierarchy);
        }
        let mut parents = BTreeSet::new();
        for member in members {
            let entity = current.local_entities[member];
            let parent = world
                .get_component::<acacia_ecs::hierarchy::Parent>(entity)
                .and_then(|parent| registry.id_for(parent.0))
                .map(root_for);
            if let Some(parent) =
                parent.filter(|parent| parent != root && groups.contains_key(parent))
            {
                parents.insert(parent);
                dependents.entry(parent).or_default().insert(*root);
            }
        }
        dependencies.insert(*root, parents);
    }
    let mut ready: BTreeSet<_> = dependencies
        .iter()
        .filter_map(|(root, parents)| parents.is_empty().then_some(*root))
        .collect();
    let mut ordered = Vec::with_capacity(groups.len());
    while let Some(root) = ready.pop_first() {
        ordered.push(groups.remove(&root).expect("ready group exists"));
        for dependent in dependents.remove(&root).unwrap_or_default() {
            let parents = dependencies.get_mut(&dependent).expect("dependent exists");
            parents.remove(&root);
            if parents.is_empty() {
                ready.insert(dependent);
            }
        }
    }
    if !groups.is_empty() {
        return Err(EcsIrServerError::InvalidNodeHierarchy);
    }
    Ok(ordered)
}
