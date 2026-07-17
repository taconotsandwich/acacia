mod instance;
mod plugin;
mod set;

pub use instance::{BehaviorInstance, BehaviorOwner};
pub use plugin::BehaviorPlugin;
pub use set::{BehaviorInstanceId, BehaviorRuntimeSet};

#[cfg(test)]
mod tests;
