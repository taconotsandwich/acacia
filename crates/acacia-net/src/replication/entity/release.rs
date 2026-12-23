use acacia_core::{Entity, Resource};

use crate::core::net::ConnectionId;

use super::error::NetworkEntityError;
use super::id::NetworkEntityId;
use super::mappings::NetworkEntityMappings;

impl NetworkEntityMappings {
    /// Removes the mapping of `network_id`, reserved or active, and returns
    /// the entity it held.
    pub fn release_inbound(
        &mut self,
        peer: ConnectionId,
        network_id: NetworkEntityId,
    ) -> Result<Entity, NetworkEntityError> {
        let missing = NetworkEntityError::MissingNetworkIdentity { peer, network_id };
        let mappings = self.by_peer.get_mut(&peer).ok_or(missing.clone())?;
        let mapping = mappings.remove(&network_id).ok_or(missing)?;
        if mappings.is_empty() {
            self.by_peer.remove(&peer);
        }
        let owner = self.owners_by_local.remove(&mapping.entity);
        debug_assert_eq!(owner, Some((peer, network_id)));
        Ok(mapping.entity)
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
}

impl Default for NetworkEntityMappings {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for NetworkEntityMappings {}
