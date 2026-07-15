use acacia_core::{Entity, Resource};

use crate::core::net::ConnectionId;

use super::error::NetworkEntityError;
use super::id::NetworkEntityId;
use super::mappings::NetworkEntityMappings;
use super::state::{
    InboundEntityDomain, InboundEntityLeaseState, InboundEntityRelease, MappingOwnership,
};

impl NetworkEntityMappings {
    pub fn release_inbound(
        &mut self,
        peer: ConnectionId,
        network_id: NetworkEntityId,
        domain: InboundEntityDomain,
    ) -> Result<InboundEntityRelease, NetworkEntityError> {
        let (entity, previous_state, physical_removed) = {
            let mapping = self
                .by_peer
                .get_mut(&peer)
                .and_then(|mappings| mappings.by_network.get_mut(&network_id))
                .ok_or(NetworkEntityError::MissingInboundDomain {
                    peer,
                    network_id,
                    domain,
                })?;
            let missing_error = if matches!(mapping.ownership, MappingOwnership::SharedLocal) {
                NetworkEntityError::ExpectedInboundMapping { peer, network_id }
            } else {
                NetworkEntityError::MissingInboundDomain {
                    peer,
                    network_id,
                    domain,
                }
            };
            let previous_state = mapping
                .ownership
                .inbound_state(domain)
                .ok_or(missing_error)?;
            let MappingOwnership::Inbound { active, reserved } = &mut mapping.ownership else {
                unreachable!("inbound ownership was validated")
            };
            match previous_state {
                InboundEntityLeaseState::Active => *active &= !domain.bit(),
                InboundEntityLeaseState::Reserved => *reserved &= !domain.bit(),
            }
            (
                mapping.entity,
                previous_state,
                mapping.ownership.inbound_lease_count() == 0,
            )
        };
        if physical_removed {
            let removed = self.remove_physical(peer, network_id);
            debug_assert_eq!(removed, Some(entity));
        }
        Ok(InboundEntityRelease {
            network_id,
            entity,
            previous_state,
            physical_removed,
        })
    }

    pub fn inbound_release_removes_physical(
        &self,
        peer: ConnectionId,
        network_id: NetworkEntityId,
        domain: InboundEntityDomain,
    ) -> Result<bool, NetworkEntityError> {
        let mapping = self
            .by_peer
            .get(&peer)
            .and_then(|mappings| mappings.by_network.get(&network_id))
            .ok_or(NetworkEntityError::MissingInboundDomain {
                peer,
                network_id,
                domain,
            })?;
        match mapping.ownership {
            MappingOwnership::Inbound { .. }
                if mapping.ownership.inbound_state(domain).is_some() =>
            {
                Ok(mapping.ownership.inbound_lease_count() == 1)
            }
            MappingOwnership::Inbound { .. } => Err(NetworkEntityError::MissingInboundDomain {
                peer,
                network_id,
                domain,
            }),
            MappingOwnership::SharedLocal => {
                Err(NetworkEntityError::ExpectedInboundMapping { peer, network_id })
            }
        }
    }

    pub fn clear_inbound_peer(
        &mut self,
        peer: ConnectionId,
        domain: InboundEntityDomain,
    ) -> Result<Vec<InboundEntityRelease>, NetworkEntityError> {
        let mut network_ids = self
            .by_peer
            .get(&peer)
            .map(|mappings| {
                mappings
                    .by_network
                    .iter()
                    .filter_map(|(network_id, mapping)| {
                        mapping.ownership.inbound_state(domain).map(|_| *network_id)
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        network_ids.sort_unstable_by_key(|network_id| network_id.get());
        network_ids
            .into_iter()
            .map(|network_id| self.release_inbound(peer, network_id, domain))
            .collect()
    }

    pub fn remove_shared_local(
        &mut self,
        peer: ConnectionId,
        network_id: NetworkEntityId,
    ) -> Result<Option<Entity>, NetworkEntityError> {
        let Some(mapping) = self
            .by_peer
            .get(&peer)
            .and_then(|mappings| mappings.by_network.get(&network_id))
            .copied()
        else {
            return Ok(None);
        };
        if !matches!(mapping.ownership, MappingOwnership::SharedLocal) {
            return Err(NetworkEntityError::ExpectedSharedLocalMapping { peer, network_id });
        }
        Ok(self.remove_physical(peer, network_id))
    }

    pub fn remove_shared_local_entity(
        &mut self,
        peer: ConnectionId,
        entity: Entity,
    ) -> Result<Option<NetworkEntityId>, NetworkEntityError> {
        let Some(network_id) = self
            .by_peer
            .get(&peer)
            .and_then(|mappings| mappings.by_local.get(&entity))
            .copied()
        else {
            return Ok(None);
        };
        self.remove_shared_local(peer, network_id)?;
        Ok(Some(network_id))
    }

    pub fn clear_shared_local_peer(&mut self, peer: ConnectionId) -> Vec<Entity> {
        let mut network_ids = self
            .by_peer
            .get(&peer)
            .map(|mappings| {
                mappings
                    .by_network
                    .iter()
                    .filter_map(|(network_id, mapping)| {
                        matches!(mapping.ownership, MappingOwnership::SharedLocal)
                            .then_some(*network_id)
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        network_ids.sort_unstable_by_key(|network_id| network_id.get());
        let mut entities = Vec::with_capacity(network_ids.len());
        for network_id in network_ids {
            let entity = self
                .remove_shared_local(peer, network_id)
                .expect("shared-local mapping was selected by ownership")
                .expect("selected shared-local mapping exists");
            entities.push(entity);
        }
        entities.sort_unstable_by_key(|entity| (entity.index(), entity.generation()));
        entities
    }

    pub fn peer_len(&self, peer: ConnectionId) -> usize {
        self.by_peer
            .get(&peer)
            .map(|mappings| mappings.by_network.len())
            .unwrap_or(0)
    }

    pub fn len(&self) -> usize {
        self.total
    }

    pub fn is_empty(&self) -> bool {
        self.total == 0
    }

    fn remove_reverse_owner(
        &mut self,
        peer: ConnectionId,
        network_id: NetworkEntityId,
        entity: Entity,
    ) {
        let empty = {
            let owners = self
                .owners_by_local
                .get_mut(&entity)
                .expect("mapped entity has reverse-owner state");
            debug_assert_eq!(owners.remove(&peer), Some(network_id));
            owners.is_empty()
        };
        if empty {
            self.owners_by_local.remove(&entity);
        }
    }

    fn remove_physical(
        &mut self,
        peer: ConnectionId,
        network_id: NetworkEntityId,
    ) -> Option<Entity> {
        let (entity, empty) = {
            let mappings = self.by_peer.get_mut(&peer)?;
            let mapping = mappings.by_network.remove(&network_id)?;
            mappings.by_local.remove(&mapping.entity);
            (mapping.entity, mappings.by_network.is_empty())
        };
        self.remove_reverse_owner(peer, network_id, entity);
        self.total -= 1;
        if empty {
            self.by_peer.remove(&peer);
        }
        Some(entity)
    }
}

impl Default for NetworkEntityMappings {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for NetworkEntityMappings {}
