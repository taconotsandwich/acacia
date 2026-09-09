mod context;
mod install;
mod pump;
pub mod slot;
pub mod store;
mod waits;

pub use context::CoroutineContext;

pub use install::install_coroutine_systems;
pub use pump::{
    pump_coroutines, CoroutineFailure, CoroutinePhase, CoroutineReport, MAX_POLLS_PER_TASK,
};
pub use store::{CoroutineFault, CoroutineHandle, CoroutineStatus, Coroutines};

#[cfg(test)]
#[path = "../tests/coroutine/support.rs"]
mod test_support;
