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
mod server;
mod snapshots;

pub use errors::EcsIrServerError;
pub use report::{EcsIrServerEmission, EcsIrServerPeerFailure};
pub use server::EcsIrServerReplication;

pub const MAX_ECS_IR_SERVER_SCRIPTS: usize = 262_144;
pub const MAX_ECS_IR_SERVER_RETAINED_ENTITIES: usize = 1_048_576;
/// The most scripts all client baselines hold together.
pub const MAX_ECS_IR_SERVER_RETAINED_SCRIPTS: usize = 4_194_304;
pub const MAX_ECS_IR_SERVER_REFERENCE_IDENTITIES: usize = 1_048_576;

#[cfg(test)]
#[path = "../../tests/replication/ecs_ir_server/mod.rs"]
mod tests;
