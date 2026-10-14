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

pub use plugin::EcsIrReplicationPlugin;
pub use status::EcsIrReplicationStatus;

pub const ECS_IR_APPLY_SET: &str = "net_replication_apply";
pub const ECS_IR_EMIT_SET: &str = "net_replication_emit";
pub const MAX_ECS_IR_RUNTIME_ERROR_BYTES: usize = 1_024;
pub const MAX_PENDING_ECS_IR_REPLIES: usize = super::bridge::MAX_REPLICATION_BRIDGE_BATCHES;
pub const MAX_PENDING_ECS_IR_REPLIES_PER_PEER: usize =
    super::bridge::MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER;

#[cfg(test)]
#[path = "../../tests/replication/ecs_ir_runtime/mod.rs"]
mod tests;
