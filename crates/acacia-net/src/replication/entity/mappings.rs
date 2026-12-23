use std::collections::HashMap;

use acacia_core::Entity;

use crate::core::net::ConnectionId;

use super::error::NetworkEntityError;
use super::id::NetworkEntityId;
use super::state::{EntityMapping, InboundEntityLeaseState, PeerMappings};
use super::{MAX_NETWORK_ENTITY_MAPPINGS, MAX_NETWORK_ENTITY_MAPPINGS_PER_PEER, MAX_NETWORK_ENTITY_PEERS};

/// The local entities that stand for the network entities of each peer. A
/// local entity stands for one network entity of one peer.
pub struct NetworkEntityMappings {
    pub(super) by_peer: HashMap<ConnectionId, PeerMappings>,
    pub(super) owners_by_local: HashMap<Entity, (ConnectionId, NetworkEntityId)>,
}

impl NetworkEntityMappings {
    pub fn new() -> Self {
        Self {
            by_peer: HashMap::new(),
            owners_by_local: HashMap::new(),
        }
    }

    /// Maps `network_id` to `entity`, a live replica.
    pub fn insert(
        &mut self,
        peer: ConnectionId,
        network_id: NetworkEntityId,
        entity: Entity,
    ) -> Result<(), NetworkEntityError> {
        self.map(peer, network_id, entity, InboundEntityLeaseState::Active)
    }

    /// Maps `network_id` to `entity` ahead of the snapshot that spawns it.
    pub fn reserve(
        &mut self,
        peer: ConnectionId,
        network_id: NetworkEntityId,
        entity: Entity,
    ) -> Result<(), NetworkEntityError> {
        self.map(peer, network_id, entity, InboundEntityLeaseState::Reserved)
    }

    fn map(
        &mut self,
        peer: ConnectionId,
        network_id: NetworkEntityId,
        entity: Entity,
        state: InboundEntityLeaseState,
    ) -> Result<(), NetworkEntityError> {
        if self.mapping(peer, network_id).is_some() {
            return Err(NetworkEntityError::DuplicateNetworkIdentity { peer, network_id });
        }
        if let Some((owner, _)) = self.owners_by_local.get(&entity) {
            return Err(NetworkEntityError::DuplicateLocalEntity { peer: *owner, entity });
        }
        self.check_capacity(peer, 1)?;
        self.owners_by_local.insert(entity, (peer, network_id));
        self.by_peer
            .entry(peer)
            .or_default()
            .insert(network_id, EntityMapping { entity, state });
        Ok(())
    }

    pub(super) fn mapping(&self, peer: ConnectionId, network_id: NetworkEntityId) -> Option<EntityMapping> {
        self.by_peer
            .get(&peer)
            .and_then(|mappings| mappings.get(&network_id))
            .copied()
    }

    pub fn inbound_state(&self, peer: ConnectionId, network_id: NetworkEntityId) -> Option<InboundEntityLeaseState> {
        self.mapping(peer, network_id).map(|mapping| mapping.state)
    }

    /// Makes a reserved mapping active and returns the entity, or `None` when
    /// `network_id` has no reservation.
    pub fn hydrate_reserved(&mut self, peer: ConnectionId, network_id: NetworkEntityId) -> Option<Entity> {
        let mapping = self.by_peer.get_mut(&peer)?.get_mut(&network_id)?;
        if mapping.state != InboundEntityLeaseState::Reserved {
            return None;
        }
        mapping.state = InboundEntityLeaseState::Active;
        Some(mapping.entity)
    }

    pub fn check_capacity(&self, peer: ConnectionId, additional: usize) -> Result<(), NetworkEntityError> {
        if additional == 0 {
            return Ok(());
        }
        if !self.by_peer.contains_key(&peer) && self.by_peer.len() >= MAX_NETWORK_ENTITY_PEERS {
            return Err(NetworkEntityError::PeerLimit);
        }
        if self.peer_len(peer).saturating_add(additional) > MAX_NETWORK_ENTITY_MAPPINGS_PER_PEER {
            return Err(NetworkEntityError::PeerMappingLimit);
        }
        if self.len().saturating_add(additional) > MAX_NETWORK_ENTITY_MAPPINGS {
            return Err(NetworkEntityError::GlobalMappingLimit);
        }
        Ok(())
    }

    pub fn resolve(&self, peer: ConnectionId, network_id: NetworkEntityId) -> Option<Entity> {
        self.mapping(peer, network_id).map(|mapping| mapping.entity)
    }

    /// The peer and network entity that `entity` stands for, once its mapping
    /// is more than a reservation.
    pub fn inbound_identity(&self, entity: Entity) -> Option<(ConnectionId, NetworkEntityId)> {
        let (peer, network_id) = *self.owners_by_local.get(&entity)?;
        (self.inbound_state(peer, network_id)? == InboundEntityLeaseState::Active).then_some((peer, network_id))
    }

    pub fn pairs(&self, peer: ConnectionId) -> Vec<(NetworkEntityId, Entity)> {
        let mut pairs = self
            .by_peer
            .get(&peer)
            .into_iter()
            .flatten()
            .map(|(network_id, mapping)| (*network_id, mapping.entity))
            .collect::<Vec<_>>();
        pairs.sort_unstable_by_key(|(network_id, _)| network_id.value());
        pairs
    }

    pub fn peers(&self) -> Vec<ConnectionId> {
        let mut peers = self.by_peer.keys().copied().collect::<Vec<_>>();
        peers.sort_unstable_by_key(|peer| peer.0);
        peers
    }
}
