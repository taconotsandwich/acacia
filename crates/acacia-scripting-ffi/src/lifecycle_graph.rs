mod dispatch_scope;
mod event;
mod event_frame;
mod event_schedule;
mod event_system;
mod frame;
mod run;
mod schedule;
mod system;

pub(crate) use event::{
    dispatch_lifecycle_event_waves, dispatch_lifecycle_teardown, dispatch_lifecycle_transition,
    ManagedLifecycleEvent, ManagedLifecycleEventWave,
};
pub(crate) use frame::ManagedLifecycleFrame;
pub(crate) use run::abort_lifecycle_dispatch;
pub use schedule::reconcile_managed_lifecycle_graph;
pub(crate) use schedule::ManagedLifecycleGraphState;

#[cfg(test)]
#[path = "lifecycle_graph/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "lifecycle_graph/event_tests.rs"]
mod event_tests;

#[cfg(test)]
#[path = "lifecycle_graph/event_test_support.rs"]
mod event_test_support;

#[cfg(test)]
#[path = "lifecycle_graph/panic_cleanup_tests.rs"]
mod panic_cleanup_tests;
