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
    pub entity: Entity,
    pub physical_removed: bool,
}

/// One mapped entity and the domains that hold it, one bit for each. A domain
/// is in at most one of the two masks.
#[derive(Debug, Clone, Copy)]
pub(super) struct EntityMapping {
    pub(super) entity: Entity,
    pub(super) active: u8,
    pub(super) reserved: u8,
}

impl EntityMapping {
    pub(super) fn inbound_state(self, domain: InboundEntityDomain) -> Option<InboundEntityLeaseState> {
        if self.active & domain.bit() != 0 {
            Some(InboundEntityLeaseState::Active)
        } else if self.reserved & domain.bit() != 0 {
            Some(InboundEntityLeaseState::Reserved)
        } else {
            None
        }
    }

    pub(super) fn lease_count(self) -> usize {
        (self.active | self.reserved).count_ones() as usize
    }
}

pub(super) type PeerMappings = HashMap<NetworkEntityId, EntityMapping>;
