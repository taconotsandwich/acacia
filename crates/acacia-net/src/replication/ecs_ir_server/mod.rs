mod baseline;
mod chunk;
mod current;
mod emission;
mod errors;
mod membership;
mod nodes;
mod ordering;
mod references;
mod report;
mod server;

pub use errors::EcsIrServerError;
pub use report::{EcsIrServerEmission, EcsIrServerPeerFailure};
pub use server::EcsIrServerReplication;

pub const MAX_ECS_IR_SERVER_SCRIPTS: usize = 262_144;
pub const MAX_ECS_IR_SERVER_RETAINED_ENTITIES: usize = 1_048_576;
pub const MAX_ECS_IR_SERVER_RETAINED_SCRIPT_FINGERPRINTS: usize = 4_194_304;
pub const MAX_ECS_IR_SERVER_REFERENCE_IDENTITIES: usize = 1_048_576;

const MAX_SERVER_SNAPSHOT_CACHE_BYTES: usize = crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES;
const MAX_SERVER_SNAPSHOT_CACHE_ENTRIES: usize = 4_096;
const SNAPSHOT_FINGERPRINT_DOMAIN: &[u8] = b"acacia.ecs-ir-script-snapshot\0v1";

#[cfg(test)]
#[path = "../../tests/replication/ecs_ir_server/mod.rs"]
mod tests;
