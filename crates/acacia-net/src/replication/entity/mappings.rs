use std::collections::HashMap;

use acacia_core::Entity;

use crate::core::net::ConnectionId;

use super::error::NetworkEntityError;
use super::id::NetworkEntityId;
use super::state::{EntityMapping, InboundEntityDomain, InboundEntityLeaseState, PeerMappings};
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

    pub fn insert(
        &mut self,
        peer: ConnectionId,
        network_id: NetworkEntityId,
        entity: Entity,
        domain: InboundEntityDomain,
    ) -> Result<(), NetworkEntityError> {
        self.lease(peer, network_id, entity, domain)?.active |= domain.bit();
        Ok(())
    }

    pub fn reserve(
        &mut self,
        peer: ConnectionId,
        network_id: NetworkEntityId,
        entity: Entity,
        domain: InboundEntityDomain,
    ) -> Result<(), NetworkEntityError> {
        self.lease(peer, network_id, entity, domain)?.reserved |= domain.bit();
        Ok(())
    }

    /// The mapping of `network_id` to `entity`, created when the peer has
    /// none, once `domain` may take a lease on it. The caller sets the bit.
    fn lease(
        &mut self,
        peer: ConnectionId,
        network_id: NetworkEntityId,
        entity: Entity,
        domain: InboundEntityDomain,
    ) -> Result<&mut EntityMapping, NetworkEntityError> {
        if let Some(mapping) = self.mapping(peer, network_id) {
            if mapping.entity != entity {
                return Err(NetworkEntityError::DuplicateNetworkIdentity { peer, network_id });
            }
            if mapping.inbound_state(domain).is_some() {
                return Err(NetworkEntityError::DuplicateInboundDomain {
                    peer,
                    network_id,
                    domain,
                });
            }
        } else {
            if let Some((owner, _)) = self.owners_by_local.get(&entity) {
                return Err(NetworkEntityError::DuplicateLocalEntity { peer: *owner, entity });
            }
            self.check_capacity(peer, 1)?;
            self.owners_by_local.insert(entity, (peer, network_id));
        }
        Ok(self
            .by_peer
            .entry(peer)
            .or_default()
            .entry(network_id)
            .or_insert(EntityMapping {
                entity,
                active: 0,
                reserved: 0,
            }))
    }

    pub(super) fn mapping(&self, peer: ConnectionId, network_id: NetworkEntityId) -> Option<EntityMapping> {
        self.by_peer
            .get(&peer)
            .and_then(|mappings| mappings.get(&network_id))
            .copied()
    }

    pub fn inbound_state(
        &self,
        peer: ConnectionId,
        network_id: NetworkEntityId,
        domain: InboundEntityDomain,
    ) -> Option<InboundEntityLeaseState> {
        self.mapping(peer, network_id)?.inbound_state(domain)
    }

    /// Turns the reservation that `domain` holds into an active lease and
    /// returns the entity, or `None` when it holds no reservation.
    pub fn hydrate_reserved(
        &mut self,
        peer: ConnectionId,
        network_id: NetworkEntityId,
        domain: InboundEntityDomain,
    ) -> Option<Entity> {
        let mapping = self.by_peer.get_mut(&peer)?.get_mut(&network_id)?;
        let bit = domain.bit();
        if mapping.reserved & bit == 0 {
            return None;
        }
        mapping.reserved &= !bit;
        mapping.active |= bit;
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

    /// The peer and network entity that `entity` stands for, once a domain
    /// holds more than a reservation on it.
    pub fn inbound_identity(&self, entity: Entity) -> Option<(ConnectionId, NetworkEntityId)> {
        let (peer, network_id) = *self.owners_by_local.get(&entity)?;
        let mapping = self.mapping(peer, network_id)?;
        (mapping.active != 0).then_some((peer, network_id))
    }

    pub fn pairs(&self, peer: ConnectionId) -> Vec<(NetworkEntityId, Entity)> {
        self.sorted_pairs(peer, |_| true)
    }

    pub fn inbound_pairs(&self, peer: ConnectionId, domain: InboundEntityDomain) -> Vec<(NetworkEntityId, Entity)> {
        self.sorted_pairs(peer, |mapping| mapping.inbound_state(domain).is_some())
    }

    fn sorted_pairs(
        &self,
        peer: ConnectionId,
        keep: impl Fn(&EntityMapping) -> bool,
    ) -> Vec<(NetworkEntityId, Entity)> {
        let mut pairs = self
            .by_peer
            .get(&peer)
            .into_iter()
            .flatten()
            .filter(|(_, mapping)| keep(mapping))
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
