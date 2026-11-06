use std::collections::{BTreeMap, HashMap, HashSet};

use acacia_core::{AssetId, Entity};
use acacia_ecs::World;
use acacia_loader::{AssetServer, Handle, HandleState};
use acacia_node::{NodeAsset, NodeComponentRegistry, NodeFile, NodeInstantiationOptions};
use uuid::Uuid;

use super::super::ecs_ir_wire::EcsIrSnapshotBatch;
use super::super::entity::{NetworkEntityId, NetworkEntityMappings};
use super::EcsIrClientApplyError;
use crate::core::net::ConnectionId;

#[derive(Default)]
pub(super) struct AssetLoads {
    pending: HashMap<(ConnectionId, AssetId), Handle<NodeAsset>>,
}

pub(super) struct LoadedInstance {
    root: NetworkEntityId,
    asset: AssetId,
    file: NodeFile,
    network_ids: HashMap<Uuid, NetworkEntityId>,
}

impl AssetLoads {
    pub(super) fn prepare(
        &mut self,
        world: &World,
        peer: ConnectionId,
        batch: &EcsIrSnapshotBatch,
    ) -> Result<Vec<LoadedInstance>, EcsIrClientApplyError> {
        let mut groups =
            BTreeMap::<NetworkEntityId, (AssetId, HashMap<Uuid, NetworkEntityId>)>::new();
        for node in batch.nodes() {
            if let Some(source) = node.source {
                groups
                    .entry(source.instance_root)
                    .or_insert_with(|| (source.asset, HashMap::new()))
                    .1
                    .insert(source.source_node, node.entity);
            }
        }
        let requested: HashSet<_> = groups.values().map(|(asset, _)| *asset).collect();
        self.pending
            .retain(|(owner, asset), _| *owner != peer || requested.contains(asset));
        if groups.is_empty() {
            return Ok(Vec::new());
        }
        let server = world
            .get_resource::<AssetServer>()
            .ok_or_else(|| EcsIrClientApplyError::NodeAsset("AssetServer is unavailable".into()))?;
        let mut files = HashMap::new();
        let mut waiting = None;
        for (asset, _) in groups.values() {
            let handle = self
                .pending
                .entry((peer, *asset))
                .or_insert_with(|| server.load::<NodeAsset>(*asset));
            match handle.state() {
                HandleState::Loaded => {
                    let data = handle.get().ok_or_else(|| {
                        EcsIrClientApplyError::NodeAsset("loaded asset has no data".into())
                    })?;
                    files.insert(*asset, data.0.clone());
                }
                HandleState::Failed => {
                    return Err(EcsIrClientApplyError::NodeAsset(
                        handle.error().map_or_else(
                            || "node asset load failed".into(),
                            |error| error.to_string(),
                        ),
                    ));
                }
                _ => {
                    waiting = Some(*asset);
                }
            }
        }
        if let Some(asset) = waiting {
            return Err(EcsIrClientApplyError::NodeAssetNotReady(asset));
        }
        let mut instances = Vec::with_capacity(groups.len());
        for (root, (asset, network_ids)) in groups {
            let mut file = files[&asset].clone();
            acacia_node::node_file_root_dimension(&file)
                .map_err(|error| EcsIrClientApplyError::NodeAsset(error.to_string()))?;
            let source_root = file
                .nodes
                .iter()
                .find(|node| node.parent.is_none())
                .expect("validated root")
                .id;
            let source_ids: HashSet<_> = file.nodes.iter().map(|node| node.id).collect();
            if network_ids.get(&source_root) != Some(&root)
                || network_ids.keys().any(|id| !source_ids.contains(id))
            {
                return Err(EcsIrClientApplyError::NodeAsset(
                    "asset layout does not match the authoritative instance".into(),
                ));
            }
            // Late join and AOI reentry describe the surviving instance. Do not
            // recreate children the authority has already removed.
            if source_ids.len() != network_ids.len() {
                let parents: HashMap<_, _> = file
                    .nodes
                    .iter()
                    .map(|node| (node.id, node.parent))
                    .collect();
                file.nodes.retain(|node| network_ids.contains_key(&node.id));
                for node in &mut file.nodes {
                    while let Some(parent) = node.parent {
                        if network_ids.contains_key(&parent) {
                            break;
                        }
                        node.parent = parents[&parent];
                    }
                }
            }
            instances.push(LoadedInstance {
                root,
                asset,
                file,
                network_ids,
            });
        }
        for asset in files.keys() {
            self.pending.remove(&(peer, *asset));
        }
        Ok(instances)
    }

    pub(super) fn clear_peer(&mut self, peer: ConnectionId) {
        self.pending.retain(|(owner, _), _| *owner != peer);
    }

    pub(super) fn clear(&mut self) {
        self.pending.clear();
    }
}

/// Unpublished node instances are retired if later script or ownership preparation fails.
pub(super) struct StagedNodes<'w> {
    pub(super) world: &'w mut World,
    pub(super) entities: BTreeMap<NetworkEntityId, Entity>,
    reserved: Vec<Entity>,
    published: bool,
}

impl<'w> StagedNodes<'w> {
    pub(super) fn new(
        world: &'w mut World,
        peer: ConnectionId,
        instances: Vec<LoadedInstance>,
    ) -> Result<Self, EcsIrClientApplyError> {
        let mut staged = Self {
            world,
            entities: BTreeMap::new(),
            reserved: Vec::new(),
            published: false,
        };
        if instances.is_empty() {
            return Ok(staged);
        }
        let mappings = staged
            .world
            .get_resource::<NetworkEntityMappings>()
            .ok_or(EcsIrClientApplyError::MissingMappings)?;
        let count = instances
            .iter()
            .map(|instance| instance.network_ids.len())
            .sum();
        mappings.check_capacity(peer, count)?;
        for instance in &instances {
            for id in instance.network_ids.values() {
                if mappings.resolve_inbound(peer, *id)?.is_some() {
                    return Err(EcsIrClientApplyError::NodeAsset(
                        "asset spawn identity already has physical storage".into(),
                    ));
                }
            }
        }
        drop(mappings);
        for instance in instances {
            let mut targets = acacia_core::__private::collections::HashMap::new();
            for node in &instance.file.nodes {
                let entity = staged.world.reserve_entity();
                staged.reserved.push(entity);
                targets.insert(node.id, entity);
                staged
                    .entities
                    .insert(instance.network_ids[&node.id], entity);
            }
            let registry = staged
                .world
                .remove_resource::<NodeComponentRegistry>()
                .ok_or_else(|| {
                    EcsIrClientApplyError::NodeAsset("NodeComponentRegistry is unavailable".into())
                })?;
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                acacia_node::instantiate_node_file_with_sources(
                    staged.world,
                    &registry,
                    &instance.file,
                    NodeInstantiationOptions {
                        asset_id: Some(instance.asset),
                        targets: Some(&targets),
                        ..Default::default()
                    },
                )
            }));
            staged.world.insert_resource(registry);
            match result {
                Ok(Ok(result)) => {
                    if result.load.root_entities != [staged.entities[&instance.root]] {
                        return Err(EcsIrClientApplyError::NodeAsset(
                            "materialized asset root changed".into(),
                        ));
                    }
                    acacia_node::mark_node_entities(staged.world, &result.load.all_entities);
                }
                Ok(Err(error)) => return Err(EcsIrClientApplyError::NodeAsset(error.to_string())),
                Err(_) => {
                    return Err(EcsIrClientApplyError::NodeAsset(
                        "asset materialization panicked".into(),
                    ));
                }
            }
        }
        Ok(staged)
    }

    pub(super) fn publish(&mut self) {
        self.published = true;
    }
}

impl Drop for StagedNodes<'_> {
    fn drop(&mut self) {
        if self.published {
            return;
        }
        for entity in &self.reserved {
            if self.world.is_reserved_entity(*entity) {
                self.world.release_reserved_entity(*entity);
            } else if self.world.is_alive(*entity) {
                self.world.despawn(*entity);
            }
        }
    }
}
