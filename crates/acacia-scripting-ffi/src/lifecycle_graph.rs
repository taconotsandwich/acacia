mod frame;
mod run;
mod schedule;
mod system;

pub(crate) use frame::ManagedLifecycleFrame;
pub use schedule::reconcile_managed_lifecycle_graph;
pub(crate) use schedule::ManagedLifecycleGraphState;

#[cfg(test)]
#[path = "lifecycle_graph/tests.rs"]
mod tests;
