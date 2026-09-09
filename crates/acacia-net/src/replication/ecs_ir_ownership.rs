use crate::core::net::ConnectionId;

use super::ecs_ir_wire::EcsIrWireError;
use super::entity::NetworkEntityId;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EcsIrEntityOwner {
    entity: NetworkEntityId,
    owner: Option<ConnectionId>,
}

impl EcsIrEntityOwner {
    pub fn new(
        entity: NetworkEntityId,
        owner: Option<ConnectionId>,
    ) -> Result<Self, EcsIrWireError> {
        if owner == Some(ConnectionId(0)) {
            return Err(EcsIrWireError::ZeroOwnerIdentity);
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
