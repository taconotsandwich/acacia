mod active;
mod batch;
mod clone;
pub(crate) mod guards;
pub(crate) mod index;
pub(crate) mod sequential;
mod slots;
mod teardown;

pub use active::{dispatch_active_transitions, install_script_activity_observer};
pub(crate) use batch::mark_started;
pub use clone::install_script_clone_observer;
pub use index::ScriptDispatchIndex;
pub(crate) use index::{
    index_attached_script, indexed_handles_for_entity, remove_indexed_script, set_indexed_enabled,
};
#[cfg(any(feature = "internal-physics", test))]
pub(crate) use sequential::run_script_dispatch_scope;
pub use sequential::run_script_dispatch_scope_dyn;
pub use sequential::{
    discard_script_commands, script_active_transitions, script_application_signal,
    script_fixed_update, script_late_update, script_swap_events, script_update,
};
pub use teardown::{
    begin_managed_play_teardown, end_managed_play_teardown, install_script_teardown_observer,
};
pub(crate) use teardown::{
    begin_script_retirement, clear_script_teardown_state, finish_script_retirement,
    is_entity_retiring, is_managed_play_teardown_active, is_script_retiring,
};

#[cfg(test)]
#[path = "tests/systems/mod.rs"]
mod tests;
