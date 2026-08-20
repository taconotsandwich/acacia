mod error;
mod id;
mod mappings;
mod registry;
mod release;
mod state;

pub use error::NetworkEntityError;
pub use id::{NetworkEntityAllocator, NetworkEntityId};
pub use mappings::NetworkEntityMappings;
pub use registry::{NetworkEntityRegistry, NetworkEntityRegistryDomain};
pub use state::{InboundEntityDomain, InboundEntityLeaseState, InboundEntityRelease};

pub const MAX_ACTIVE_NETWORK_ENTITIES: usize = 65_536;
pub const MAX_NETWORK_ENTITY_MAPPINGS_PER_PEER: usize = 65_536;
pub const MAX_NETWORK_ENTITY_MAPPINGS: usize = 262_144;
pub const MAX_NETWORK_ENTITY_PEERS: usize = 1_024;

#[cfg(test)]
#[path = "../tests/replication/entity/mod.rs"]
mod tests;
