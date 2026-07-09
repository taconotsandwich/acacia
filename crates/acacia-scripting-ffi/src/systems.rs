mod active;
mod clone;
mod guards;
mod parallel;
mod phase;
mod sequential;
mod slots;
mod sync;
mod teardown;

pub use active::{dispatch_active_transitions, ScriptActiveStates};
pub use clone::install_script_clone_observer;
pub use parallel::{
    script_fixed_update_parallel, script_late_update_parallel, script_update_parallel,
};
pub use phase::{dispatch_fixed_update, dispatch_late_update, dispatch_update};
pub use sequential::{
    script_active_transitions, script_fixed_update, script_late_update, script_swap_events,
    script_update,
};
pub use sync::{sync_all_from_ecs, sync_all_to_ecs};
pub use teardown::install_script_teardown_observer;

#[cfg(test)]
#[path = "systems/tests.rs"]
mod tests;
