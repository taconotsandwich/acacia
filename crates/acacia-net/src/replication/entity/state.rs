use std::collections::HashMap;

use acacia_core::Entity;

use super::id::NetworkEntityId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InboundEntityDomain {
    Components,
    EcsIr,
}

impl InboundEntityDomain {
    pub(super) const fn bit(self) -> u8 {
        match self {
            Self::Components => 1,
            Self::EcsIr => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InboundEntityLeaseState {
    Active,
    Reserved,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InboundEntityRelease {
    pub network_id: NetworkEntityId,
    pub entity: Entity,
    pub previous_state: InboundEntityLeaseState,
    pub physical_removed: bool,
}

#[derive(Debug, Clone, Copy)]
pub(super) enum MappingOwnership {
    Inbound { active: u8, reserved: u8 },
    SharedLocal,
}

impl MappingOwnership {
    pub(super) fn inbound_state(
        self,
        domain: InboundEntityDomain,
    ) -> Option<InboundEntityLeaseState> {
        match self {
            Self::Inbound {
                active,
                reserved: _,
            } if active & domain.bit() != 0 => Some(InboundEntityLeaseState::Active),
            Self::Inbound { reserved, .. } if reserved & domain.bit() != 0 => {
                Some(InboundEntityLeaseState::Reserved)
            }
            _ => None,
        }
    }

    pub(super) fn inbound_lease_count(self) -> usize {
        match self {
            Self::Inbound { active, reserved } => (active | reserved).count_ones() as usize,
            Self::SharedLocal => 0,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct EntityMapping {
    pub(super) entity: Entity,
    pub(super) ownership: MappingOwnership,
}

#[derive(Default)]
pub(super) struct PeerMappings {
    pub(super) by_network: HashMap<NetworkEntityId, EntityMapping>,
    pub(super) by_local: HashMap<Entity, NetworkEntityId>,
}
