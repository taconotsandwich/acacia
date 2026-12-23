use std::collections::HashMap;

use acacia_core::Entity;

use super::id::NetworkEntityId;

/// How far a mapping has come. A reserved one keeps the entity's place until
/// the snapshot that spawns it arrives; an active one is a live replica.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InboundEntityLeaseState {
    Active,
    Reserved,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct EntityMapping {
    pub(super) entity: Entity,
    pub(super) state: InboundEntityLeaseState,
}

pub(super) type PeerMappings = HashMap<NetworkEntityId, EntityMapping>;
