use crate::core::net::ConnectionId;

use super::entity::NetworkEntityId;
use super::wire::ReplicationWireError;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NetworkEntityOwner {
    entity: NetworkEntityId,
    owner: Option<ConnectionId>,
}

impl NetworkEntityOwner {
    pub fn new(entity: NetworkEntityId, owner: Option<ConnectionId>) -> Result<Self, ReplicationWireError> {
        if owner == Some(ConnectionId(0)) {
            return Err(ReplicationWireError::ZeroOwnerIdentity);
        }
        Ok(Self { entity, owner })
    }

    pub const fn entity(self) -> NetworkEntityId {
        self.entity
    }

    pub const fn owner(self) -> Option<ConnectionId> {
        self.owner
    }
}
