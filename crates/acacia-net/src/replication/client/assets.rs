use std::collections::{BTreeMap, HashMap, HashSet};

use acacia_core::AssetState;
use acacia_core::{AssetId, Entity};
use acacia_ecs::World;
use acacia_loader::{AssetServer, Handle};
use acacia_node::{NodeAsset, NodeComponentRegistry, NodeError, NodeFile, NodeInstantiationOptions, NodeLoadPolicy};
use uuid::Uuid;

use super::super::entity::{NetworkEntityId, NetworkEntityMappings};
use super::super::wire::ReplicatedNode;
use super::ClientApplyError;
use crate::core::net::ConnectionId;

#[derive(Default)]
pub(super) struct AssetLoads {
    pending: HashMap<(ConnectionId, AssetId), Handle<NodeAsset>>,
}

pub(super) struct LoadedInstance {
    root: NetworkEntityId,
    asset: AssetId,
    /// The nodes that the client makes. One without a network id is a node that
    /// only clients have.
    file: NodeFile,
    network_ids: HashMap<Uuid, NetworkEntityId>,
}

/// An asset without the nodes that the load policy of the world leaves out.
struct ClientAsset {
    file: NodeFile,
    parents: HashMap<Uuid, Option<Uuid>>,
    /// The nodes that a server does not have, so it names none of them.
    client_only: HashSet<Uuid>,
}

impl ClientAsset {
    fn new(world: &World, mut file: NodeFile) -> Result<Self, ClientApplyError> {
        let refused = |error: NodeError| ClientApplyError::NodeAsset(error.to_string());
        let registry = world
            .get_resource::<NodeComponentRegistry>()
            .ok_or_else(missing_registry)?;
        if let Some(policy) = world.get_resource::<NodeLoadPolicy>() {
            policy.apply(&mut file, &registry).map_err(refused)?;
        }
        acacia_node::node_file_root_dimension(&file).map_err(refused)?;
        let client_only = NodeLoadPolicy::for_server([])
            .apply(&mut file.clone(), &registry)
            .map_err(refused)?;
        Ok(Self {
            parents: file.nodes.iter().map(|node| (node.id, node.parent)).collect(),
            client_only: client_only.into_iter().collect(),
            file,
        })
    }

    /// The part of the asset that makes the instance of `root`: the nodes that
    /// the server named, and the ones that only clients have below them.
    ///
    /// Late join and AOI reentry describe the surviving instance. Do not
    /// recreate children the authority has already removed, or what only a
    /// client has below one of them.
    fn instance(
        &self,
        root: NetworkEntityId,
        network_ids: &HashMap<Uuid, NetworkEntityId>,
    ) -> Result<NodeFile, ClientApplyError> {
        let is_named = |node: &Uuid| network_ids.contains_key(node);
        let is_made = |node: Uuid| {
            std::iter::successors(Some(node), |node| self.parents[node])
                .find(|node| is_named(node) || !self.client_only.contains(node))
                .is_some_and(|node| is_named(&node))
        };
        let mut file = self.file.clone();
        file.nodes.retain(|node| is_made(node.id));
        let made: HashSet<_> = file.nodes.iter().map(|node| node.id).collect();
        for node in &mut file.nodes {
            while let Some(parent) = node.parent.filter(|parent| !made.contains(parent)) {
                node.parent = self.parents[&parent];
            }
        }
        let known = network_ids.keys().all(|node| made.contains(node));
        // A node that joined a running instance comes as the root of its own,
        // wherever the asset has it.
        let mut roots = file.nodes.iter().filter(|node| node.parent.is_none());
        let rooted = roots
            .next()
            .is_some_and(|node| network_ids.get(&node.id) == Some(&root));
        if !known || !rooted || roots.next().is_some() {
            return Err(ClientApplyError::NodeAsset(
                "asset layout does not match the authoritative instance".into(),
            ));
        }
        Ok(file)
    }
}

fn missing_registry() -> ClientApplyError {
    ClientApplyError::NodeAsset("NodeComponentRegistry is unavailable".into())
}

impl AssetLoads {
    pub(super) fn prepare(
        &mut self,
        world: &World,
        peer: ConnectionId,
        nodes: &[ReplicatedNode],
    ) -> Result<Vec<LoadedInstance>, ClientApplyError> {
        let mut groups = BTreeMap::<NetworkEntityId, (AssetId, HashMap<Uuid, NetworkEntityId>)>::new();
        for node in nodes {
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
            .ok_or_else(|| ClientApplyError::NodeAsset("AssetServer is unavailable".into()))?;
        let mut files = HashMap::new();
        let mut waiting = None;
        for (asset, _) in groups.values() {
            let handle = self
                .pending
                .entry((peer, *asset))
                .or_insert_with(|| server.load::<NodeAsset>(*asset));
            match handle.state() {
                AssetState::Loaded => {
                    let data = handle
                        .get()
                        .ok_or_else(|| ClientApplyError::NodeAsset("loaded asset has no data".into()))?;
                    files.insert(*asset, acacia_node::engine::node_asset_file(&data).clone());
                }
                AssetState::Failed => {
                    return Err(ClientApplyError::NodeAsset(
                        acacia_loader::engine::handle_error(handle)
                            .map_or_else(|| "node asset load failed".into(), |error| error.to_string()),
                    ));
                }
                _ => {
                    waiting = Some(*asset);
                }
            }
        }
        if let Some(asset) = waiting {
            return Err(ClientApplyError::NodeAssetNotReady(asset));
        }
        let assets = files
            .into_iter()
            .map(|(asset, file)| Ok((asset, ClientAsset::new(world, file)?)))
            .collect::<Result<HashMap<_, _>, ClientApplyError>>()?;
        let mut instances = Vec::with_capacity(groups.len());
        for (root, (asset, network_ids)) in groups {
            let file = assets[&asset].instance(root, &network_ids)?;
            instances.push(LoadedInstance {
                root,
                asset,
                file,
                network_ids,
            });
        }
        for asset in assets.keys() {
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
    ) -> Result<Self, ClientApplyError> {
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
            .ok_or(ClientApplyError::MissingMappings)?;
        let count = instances.iter().map(|instance| instance.network_ids.len()).sum();
        mappings.check_capacity(peer, count)?;
        for instance in &instances {
            for id in instance.network_ids.values() {
                if mappings.resolve(peer, *id).is_some() {
                    return Err(ClientApplyError::NodeAsset(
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
                if let Some(id) = instance.network_ids.get(&node.id) {
                    staged.entities.insert(*id, entity);
                }
            }
            let registry = staged
                .world
                .remove_resource::<NodeComponentRegistry>()
                .ok_or_else(missing_registry)?;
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
                        return Err(ClientApplyError::NodeAsset("materialized asset root changed".into()));
                    }
                    acacia_node::mark_node_entities(staged.world, &result.load.all_entities);
                }
                Ok(Err(error)) => return Err(ClientApplyError::NodeAsset(error.to_string())),
                Err(_) => {
                    return Err(ClientApplyError::NodeAsset("asset materialization panicked".into()));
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
