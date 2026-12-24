extern crate alloc;

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;

pub mod domain_commands;
pub mod ffi;
#[cfg(any(test, feature = "test-fixtures"))]
mod harness;
mod lifecycle_graph;
pub mod node_persistence;
pub mod package_hooks;
pub mod plugin;
pub mod script_spawn;
pub mod systems;
pub mod test_fixtures;
#[cfg(feature = "test-support")]
pub mod test_support;

pub use lifecycle_graph::reconcile_managed_lifecycle_graph;
pub use plugin::ScriptingPlugin;
