use acacia_core::Entity;
use thiserror::Error;

use crate::core::net::ConnectionId;

use super::id::NetworkEntityId;
use super::state::InboundEntityDomain;
use super::{
    MAX_ACTIVE_NETWORK_ENTITIES, MAX_NETWORK_ENTITY_MAPPINGS, MAX_NETWORK_ENTITY_MAPPINGS_PER_PEER,
    MAX_NETWORK_ENTITY_PEERS,
};

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum NetworkEntityError {
    #[error("network entity id {0} is invalid")]
    MalformedIdentity(u64),
    #[error("network entity id space is exhausted")]
    IdentitySpaceExhausted,
    #[error("network entity registry instance space is exhausted")]
    RegistryInstanceSpaceExhausted,
    #[error(
        "network entity registry changed from instance {previous} to {current} while authoritative mappings were active"
    )]
    RegistryInstanceChanged { previous: u64, current: u64 },
    #[error("active network entity limit reached ({MAX_ACTIVE_NETWORK_ENTITIES})")]
    ActiveEntityLimit,
    #[error("network entity peer limit reached ({MAX_NETWORK_ENTITY_PEERS})")]
    PeerLimit,
    #[error(
        "per-peer network entity mapping limit reached ({MAX_NETWORK_ENTITY_MAPPINGS_PER_PEER})"
    )]
    PeerMappingLimit,
    #[error("global network entity mapping limit reached ({MAX_NETWORK_ENTITY_MAPPINGS})")]
    GlobalMappingLimit,
    #[error("peer {peer:?} already maps network entity {network_id:?}")]
    DuplicateNetworkIdentity {
        peer: ConnectionId,
        network_id: NetworkEntityId,
    },
    #[error("peer {peer:?} already maps local entity {entity:?}")]
    DuplicateLocalEntity { peer: ConnectionId, entity: Entity },
    #[error(
        "peer {peer:?} already owns inbound domain {domain:?} for network entity {network_id:?}"
    )]
    DuplicateInboundDomain {
        peer: ConnectionId,
        network_id: NetworkEntityId,
        domain: InboundEntityDomain,
    },
    #[error(
        "peer {peer:?} does not own inbound domain {domain:?} for network entity {network_id:?}"
    )]
    MissingInboundDomain {
        peer: ConnectionId,
        network_id: NetworkEntityId,
        domain: InboundEntityDomain,
    },
    #[error("peer {peer:?} network entity {network_id:?} is not an inbound mapping")]
    ExpectedInboundMapping {
        peer: ConnectionId,
        network_id: NetworkEntityId,
    },
    #[error("peer {peer:?} network entity {network_id:?} is not a shared-local mapping")]
    ExpectedSharedLocalMapping {
        peer: ConnectionId,
        network_id: NetworkEntityId,
    },
}
