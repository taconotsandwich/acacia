use acacia_core::Resource;

use crate::core::net::ConnectionId;

use super::error::NetworkEntityError;
use super::id::NetworkEntityId;
use super::mappings::NetworkEntityMappings;
use super::state::{InboundEntityDomain, InboundEntityLeaseState, InboundEntityRelease};

impl NetworkEntityMappings {
    pub fn release_inbound(
        &mut self,
        peer: ConnectionId,
        network_id: NetworkEntityId,
        domain: InboundEntityDomain,
    ) -> Result<InboundEntityRelease, NetworkEntityError> {
        let missing = NetworkEntityError::MissingInboundDomain {
            peer,
            network_id,
            domain,
        };
        let Some(mapping) = self
            .by_peer
            .get_mut(&peer)
            .and_then(|mappings| mappings.get_mut(&network_id))
        else {
            return Err(missing);
        };
        match mapping.inbound_state(domain) {
            Some(InboundEntityLeaseState::Active) => mapping.active &= !domain.bit(),
            Some(InboundEntityLeaseState::Reserved) => mapping.reserved &= !domain.bit(),
            None => return Err(missing),
        }
        let release = InboundEntityRelease {
            entity: mapping.entity,
            physical_removed: mapping.lease_count() == 0,
        };
        if release.physical_removed {
            self.remove_physical(peer, network_id);
        }
        Ok(release)
    }

    pub fn inbound_release_removes_physical(
        &self,
        peer: ConnectionId,
        network_id: NetworkEntityId,
        domain: InboundEntityDomain,
    ) -> Result<bool, NetworkEntityError> {
        self.mapping(peer, network_id)
            .filter(|mapping| mapping.inbound_state(domain).is_some())
            .map(|mapping| mapping.lease_count() == 1)
            .ok_or(NetworkEntityError::MissingInboundDomain {
                peer,
                network_id,
                domain,
            })
    }

    pub fn peer_len(&self, peer: ConnectionId) -> usize {
        self.by_peer.get(&peer).map_or(0, |mappings| mappings.len())
    }

    pub fn len(&self) -> usize {
        self.owners_by_local.len()
    }

    pub fn is_empty(&self) -> bool {
        self.owners_by_local.is_empty()
    }

    fn remove_physical(&mut self, peer: ConnectionId, network_id: NetworkEntityId) {
        let mappings = self.by_peer.get_mut(&peer).expect("released mapping has a peer");
        let mapping = mappings.remove(&network_id).expect("released mapping exists");
        if mappings.is_empty() {
            self.by_peer.remove(&peer);
        }
        let owner = self.owners_by_local.remove(&mapping.entity);
        debug_assert_eq!(owner, Some((peer, network_id)));
    }
}

impl Default for NetworkEntityMappings {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for NetworkEntityMappings {}
