mod handle;
mod instance;
mod plugin;
mod set;

pub use handle::{BehaviorInstanceGuard, BehaviorInstanceHandle};
pub use instance::{BehaviorInstance, BehaviorOwner};
pub use plugin::BehaviorPlugin;
pub use set::{BehaviorInstanceId, BehaviorRuntimeSet, ReleasedOwner};

#[cfg(test)]
#[path = "../tests/ecs/mod.rs"]
mod tests;
