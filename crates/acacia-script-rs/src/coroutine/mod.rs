mod batch;
mod containment;
mod effects;
mod facade;
mod install;
pub(crate) mod lifecycle;
mod pump;
pub mod slot;
pub mod store;
mod system;
mod waits;
mod world;

pub use facade::CoroutineContext;

pub use install::install_coroutine_systems;
pub use pump::{
    pump_coroutines, CoroutineFailure, CoroutinePhase, CoroutineReport, MAX_POLLS_PER_TASK,
};
pub use store::{CoroutineFault, CoroutineHandle, CoroutineStatus, Coroutines};

#[cfg(test)]
#[path = "../tests/coroutine/support.rs"]
mod test_support;

#[cfg(test)]
#[path = "../tests/coroutine/determinism.rs"]
mod determinism;

#[cfg(all(test, feature = "std"))]
#[path = "../tests/coroutine/ecs.rs"]
mod ecs_tests;
