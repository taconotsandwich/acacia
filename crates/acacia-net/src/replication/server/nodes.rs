use acacia_core::engine::ToScript;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::{ChangeRead, World};
use acacia_node::NodeInstanceSource;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_scripting_core::spawn::SpawnPlacement;

use super::super::entity::NetworkEntityId;
use super::super::wire::{ReplicatedNode, ReplicatedNodeSource};
use super::columns::FollowedColumn;
use super::current::CurrentScripts;
use super::errors::ServerReplicationError;
use super::membership::ServerEmitWork;

/// Every node instance of the world by its root.
pub(super) struct NodeInstances {
    sources: FollowedColumn,
    roots: HashMap<Entity, Entity>,
    members: HashMap<Entity, BTreeSet<Entity>>,
}

impl NodeInstances {
    pub(super) fn new() -> Self {
        Self {
            sources: FollowedColumn::new(ComponentTypeId::of::<NodeInstanceSource>()),
            roots: HashMap::new(),
            members: HashMap::new(),
        }
    }

    /// The roots of the instances that a node joined, left or changed in.
    pub(super) fn follow(&mut self, world: &World, read: ChangeRead, work: &mut ServerEmitWork) -> BTreeSet<Entity> {
        let mut changed = BTreeSet::new();
        for entity in self.sources.follow(world, read, true, work) {
            let root = world
                .get_component::<NodeInstanceSource>(entity)
                .map(|source| source.instance_root);
            let previous = match root {
                Some(root) => self.roots.insert(entity, root),
                None => self.roots.remove(&entity),
            };
            if let Some(previous) = previous {
                let members = self.members.get_mut(&previous).expect("a root has members");
                members.remove(&entity);
                if members.is_empty() {
                    self.members.remove(&previous);
                }
            }
            if let Some(root) = root {
                self.members.entry(root).or_default().insert(entity);
            }
            changed.extend(previous);
            changed.extend(root);
        }
        changed
    }

    pub(super) fn root_of(&self, entity: Entity) -> Option<Entity> {
        self.roots.get(&entity).copied()
    }

    pub(super) fn members(&self, root: Entity) -> impl Iterator<Item = Entity> + '_ {
        self.members.get(&root).into_iter().flatten().copied()
    }

    /// Whether the instance of `root` is replicated: one replicated script opts
    /// its entire authored instance into replication, and what is left of it
    /// after its root is gone.
    pub(super) fn is_replicated(
        &self,
        world: &World,
        root: Entity,
        has_script: impl Fn(Entity) -> bool,
    ) -> Result<bool, ServerReplicationError> {
        let asset_of = |entity| {
            world
                .get_component::<NodeInstanceSource>(entity)
                .and_then(|source| source.asset_id)
        };
        if !self
            .members(root)
            .any(|member| has_script(member) && asset_of(member).is_some())
        {
            return Ok(false);
        }
        if !world.is_alive(root) {
            return Ok(true);
        }
        let asset = asset_of(root);
        let valid = self.root_of(root) == Some(root)
            && asset.is_some()
            && self.members(root).all(|member| asset_of(member) == asset);
        if !valid {
            return Err(ServerReplicationError::InvalidNodeInstance { root });
        }
        Ok(true)
    }
}

/// The node of `id` as a client gets it, in the instance of `instance_root`.
pub(super) fn snapshot(
    world: &World,
    current: &CurrentScripts,
    id: NetworkEntityId,
    instance_root: NetworkEntityId,
    visible: &BTreeSet<NetworkEntityId>,
) -> Result<Option<ReplicatedNode>, ServerReplicationError> {
    let entity = current.entities[&id].entity;
    let Some(dimension) = acacia_node::node_dimension(world, entity) else {
        return Ok(None);
    };
    let mut node = ReplicatedNode::new(id, dimension);
    let registry = world.resource::<super::super::entity::NetworkEntityRegistry>();
    node.parent = world
        .get_component::<acacia_ecs::hierarchy::Parent>(entity)
        .and_then(|parent| registry.id_for(parent.0))
        .filter(|parent| visible.contains(parent));
    if let Some(source) = world.get_component::<NodeInstanceSource>(entity)
        && let Some(asset) = source.asset_id
    {
        node.source = Some(ReplicatedNodeSource {
            asset,
            source_node: source.source_node,
            instance_root,
        });
    }
    // A parent outside the replicated graph cannot be resolved by the peer.
    // In that case flatten the initial pose into world space.
    #[cfg(feature = "dimension-2d")]
    if dimension == acacia_node::NodeDimension::D2 {
        use acacia_ecs::transform2d::{Transform2D, WorldTransform2D};
        let pose = if node.parent.is_some() {
            world.get_component::<Transform2D>(entity).map(|pose| *pose)
        } else {
            world
                .get_component::<WorldTransform2D>(entity)
                .map(|pose| {
                    Transform2D::identity()
                        .with_local_position(pose.position())
                        .with_local_rotation(pose.rotation())
                        .with_local_scale(pose.scale())
                })
                .or_else(|| world.get_component::<Transform2D>(entity).map(|pose| *pose))
        }
        .ok_or(ServerReplicationError::MissingNodePose { entity })?;
        node.local_pose = Some(SpawnPlacement::D2(acacia_core::NodePose2D::new(
            pose.local_position().to_script(),
            pose.local_rotation(),
            pose.local_scale().to_script(),
        )));
    }
    #[cfg(feature = "dimension-3d")]
    if dimension == acacia_node::NodeDimension::D3 {
        use acacia_ecs::transform3d::{Transform3D, WorldTransform3D};
        let pose = if node.parent.is_some() {
            world.get_component::<Transform3D>(entity).map(|pose| *pose)
        } else {
            world
                .get_component::<WorldTransform3D>(entity)
                .map(|pose| {
                    Transform3D::identity()
                        .with_local_position(pose.position())
                        .with_local_rotation(pose.rotation())
                        .with_local_scale(pose.scale())
                })
                .or_else(|| world.get_component::<Transform3D>(entity).map(|pose| *pose))
        }
        .ok_or(ServerReplicationError::MissingNodePose { entity })?;
        node.local_pose = Some(SpawnPlacement::D3(acacia_core::NodePose3D::new(
            pose.local_position().to_script(),
            pose.local_rotation().to_script(),
            pose.local_scale().to_script(),
        )));
    }
    Ok(Some(node))
}

/// The nodes that a client is given together, by the root of the instance they
/// are sent in. A node comes after its parent, or with it.
///
/// A client makes an instance once, from its asset, where a node has one place.
/// So a node that joins an instance the client has, and a copy of a node that
/// the instance has already, are each sent as an instance of their own.
///
/// The nodes that are sent with the root cannot have another node between them,
/// which would have to come after one of them and before another. So a node goes
/// with the root only if its parent does. One whose parent is not in `spawns`
/// goes with a root whose parent is not there either.
pub(super) fn ordered_spawn_groups(
    world: &World,
    current: &CurrentScripts,
    spawns: &[NetworkEntityId],
) -> Result<Vec<(NetworkEntityId, Vec<NetworkEntityId>)>, ServerReplicationError> {
    let registry = world.resource::<super::super::entity::NetworkEntityRegistry>();
    let spawned = spawns.iter().copied().collect::<HashSet<_>>();
    let parents = spawns
        .iter()
        .filter_map(|id| {
            let parent = world.get_component::<acacia_ecs::hierarchy::Parent>(current.entities[id].entity)?;
            let parent = registry.id_for(parent.0).filter(|parent| spawned.contains(parent))?;
            Some((*id, parent))
        })
        .collect::<BTreeMap<_, _>>();
    let mut children = HashMap::<NetworkEntityId, Vec<NetworkEntityId>>::new();
    for (id, parent) in &parents {
        children.entry(*parent).or_default().push(*id);
    }

    let place = |root, id: NetworkEntityId| {
        let source = world.get_component::<NodeInstanceSource>(current.entities[&id].entity);
        (root, source.map(|source| source.source_node))
    };
    let mut places = spawns
        .iter()
        .filter(|id| current.spawn_root(&registry, **id) == **id)
        .map(|id| place(*id, *id))
        .collect::<HashSet<_>>();
    let mut groups = BTreeMap::<NetworkEntityId, Vec<NetworkEntityId>>::new();
    let mut sent_in = HashMap::new();
    let mut reached = spawns
        .iter()
        .copied()
        .filter(|id| !parents.contains_key(id))
        .collect::<VecDeque<_>>();
    while let Some(id) = reached.pop_front() {
        let root = current.spawn_root(&registry, id);
        let beside_root = match parents.get(&id) {
            Some(parent) => sent_in[parent] == root,
            None => spawned.contains(&root) && !parents.contains_key(&root),
        };
        let with_root = beside_root && places.insert(place(root, id));
        let root = if with_root { root } else { id };
        groups.entry(root).or_default().push(id);
        sent_in.insert(id, root);
        reached.extend(children.remove(&id).unwrap_or_default());
    }

    let mut dependencies = BTreeMap::<NetworkEntityId, BTreeSet<NetworkEntityId>>::new();
    let mut dependents = BTreeMap::<NetworkEntityId, BTreeSet<NetworkEntityId>>::new();
    for (root, members) in &groups {
        let mut before = BTreeSet::new();
        for parent in members.iter().filter_map(|member| parents.get(member)) {
            let parent = sent_in[parent];
            if parent != *root {
                before.insert(parent);
                dependents.entry(parent).or_default().insert(*root);
            }
        }
        dependencies.insert(*root, before);
    }
    let mut ready: BTreeSet<_> = dependencies
        .iter()
        .filter_map(|(root, parents)| parents.is_empty().then_some(*root))
        .collect();
    let mut ordered = Vec::with_capacity(groups.len());
    while let Some(root) = ready.pop_first() {
        ordered.push((root, groups.remove(&root).expect("ready group exists")));
        for dependent in dependents.remove(&root).unwrap_or_default() {
            let parents = dependencies.get_mut(&dependent).expect("dependent exists");
            parents.remove(&root);
            if parents.is_empty() {
                ready.insert(dependent);
            }
        }
    }
    let sent = ordered.iter().map(|(_, members)| members.len()).sum::<usize>();
    if sent != spawns.len() {
        return Err(ServerReplicationError::InvalidNodeHierarchy);
    }
    Ok(ordered)
}
