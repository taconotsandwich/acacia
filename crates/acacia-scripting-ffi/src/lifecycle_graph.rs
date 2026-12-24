mod dispatch_scope;
mod event;
mod event_frame;
mod event_schedule;
mod event_system;
mod frame;
mod run;
mod schedule;
mod system;
mod target;

pub(crate) use event::{
    ManagedLifecycleEvent, ManagedLifecycleEventWave, dispatch_lifecycle_event_waves, dispatch_lifecycle_teardown,
    dispatch_lifecycle_transition,
};
pub(crate) use frame::ManagedLifecycleFrame;
pub(crate) use run::abort_lifecycle_dispatch;
pub use schedule::reconcile_managed_lifecycle_graph;
pub(crate) use schedule::{ManagedLifecycleGraphState, lifecycle_graph_is_stale, reconcile_lifecycle_graph};
pub(crate) use target::LifecycleGraphTarget;

#[cfg(test)]
#[path = "tests/lifecycle_graph/mod.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/lifecycle_graph/event_tests/mod.rs"]
mod event_tests;

#[cfg(test)]
#[path = "tests/lifecycle_graph/event_test_support/mod.rs"]
mod event_test_support;

#[cfg(test)]
#[path = "tests/lifecycle_graph/panic_cleanup_tests/mod.rs"]
mod panic_cleanup_tests;
