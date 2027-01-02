mod api;
mod batch;
mod containment;
mod effects;
#[cfg(feature = "plugin")]
pub(crate) mod export;
mod install;
pub(crate) mod lifecycle;
mod pump;
mod store;
mod system;
mod world;

pub use api::{
    Behavior, BehaviorInput, BehaviorPredicate, BehaviorStep, BehaviorThunk, InstantiateError, Wait, WaitCondition,
};
pub use install::install_behavior_systems;
pub use pump::{BehaviorFailure, BehaviorPhase, BehaviorReport, MAX_STEPS_PER_TASK, pump_behaviors};
pub use store::{BehaviorFault, BehaviorHandle, BehaviorSnapshot, BehaviorStatus, Behaviors};

#[cfg(all(test, feature = "std"))]
#[path = "../tests/behavior/mod.rs"]
mod tests;
