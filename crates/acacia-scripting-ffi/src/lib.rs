extern crate alloc;

pub mod domain_commands;
pub mod ffi;
mod lifecycle_graph;
pub mod node_persistence;
pub mod package_hooks;
pub mod plugin;
pub mod script_spawn;
pub mod systems;

pub use lifecycle_graph::reconcile_managed_lifecycle_graph;
pub use plugin::ScriptingPlugin;
