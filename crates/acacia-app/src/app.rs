use acacia_ecs::{Schedule, World};

mod builder;
mod native_plugins;
mod runtime;

#[cfg(not(target_arch = "wasm32"))]
pub use native_plugins::{DylibRegistry, DylibWatcher};
pub use native_plugins::{PluginLibraryNotifier, PluginRegisterFn, PluginUnregisterFn};
pub use runtime::TickPanic;

/// The root engine object. Owns the World and Schedule, provides a builder
/// API for adding plugins, systems, resources, and events.
pub struct App {
    pub world: World,
    pub schedule: Schedule,
}

#[cfg(test)]
#[path = "app/tests.rs"]
mod tests;
