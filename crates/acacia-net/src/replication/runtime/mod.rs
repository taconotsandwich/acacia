mod clock;
mod disconnect;
mod emit;
mod lifecycle;
mod peers;
mod pending_assets;
mod plugin;
mod readiness;
mod receive;
mod state;
mod status;

pub use plugin::ReplicationPlugin;
pub use status::ReplicationStatus;

pub const REPLICATION_APPLY_SET: &str = "net_replication_apply";
pub const REPLICATION_EMIT_SET: &str = "net_replication_emit";
pub const MAX_REPLICATION_ERROR_BYTES: usize = 1_024;
pub const MAX_PENDING_REPLICATION_REPLIES: usize = super::bridge::MAX_REPLICATION_BRIDGE_BATCHES;
pub const MAX_PENDING_REPLICATION_REPLIES_PER_PEER: usize = super::bridge::MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER;

#[cfg(test)]
#[path = "../../tests/replication/runtime/mod.rs"]
mod tests;
