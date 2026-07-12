mod active;
mod batch;
mod clone;
mod guards;
mod sequential;
mod slots;
mod teardown;

pub use active::{dispatch_active_transitions, ScriptActiveStates};
pub use clone::install_script_clone_observer;
#[cfg(any(feature = "internal-physics", test))]
pub(crate) use sequential::run_script_dispatch_scope;
pub use sequential::{
    script_active_transitions, script_fixed_update, script_late_update, script_swap_events,
    script_update,
};
pub use teardown::install_script_teardown_observer;

#[cfg(test)]
#[path = "systems/tests.rs"]
mod tests;
