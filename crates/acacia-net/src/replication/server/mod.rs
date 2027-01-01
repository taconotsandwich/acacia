mod baseline;
mod chunk;
mod columns;
mod current;
mod emission;
mod errors;
mod kept;
mod membership;
mod nodes;
mod ordering;
mod references;
mod report;
mod roles;
mod snapshots;
mod state;

pub use errors::ServerReplicationError;
pub use report::{ServerEmission, ServerPeerFailure};
pub use state::ServerReplication;

pub const MAX_REPLICATION_SERVER_SCRIPTS: usize = 262_144;
pub const MAX_REPLICATION_SERVER_RETAINED_ENTITIES: usize = 1_048_576;
/// The most scripts all client baselines hold together.
pub const MAX_REPLICATION_SERVER_RETAINED_SCRIPTS: usize = 4_194_304;
pub const MAX_REPLICATION_SERVER_REFERENCE_IDENTITIES: usize = 1_048_576;

#[cfg(test)]
#[path = "../../tests/replication/server/mod.rs"]
mod tests;

#[cfg(test)]
#[path = "../../tests/replication/server/sent_entities.rs"]
mod sent_entities;
#[cfg(test)]
#[path = "../../tests/replication/server/wire_bytes.rs"]
mod wire_bytes;
