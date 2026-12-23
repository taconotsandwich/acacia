use acacia_ecs::{Schedule, World};

mod builder;
mod exit;
mod native_plugins;
mod runtime;
mod shutdown;
mod signals;

pub use exit::AppExit;
#[cfg(all(not(target_arch = "wasm32"), feature = "native-plugin-dylib"))]
pub use native_plugins::DylibRegistry;
#[cfg(all(not(target_arch = "wasm32"), feature = "hot-reload"))]
pub use native_plugins::DylibWatcher;
pub use native_plugins::{PluginLibraryNotifier, PluginRegisterFn, PluginUnregisterFn};
#[cfg(feature = "std")]
pub use runtime::TickPanic;
pub use shutdown::{ShutdownError, ShutdownHookError, ShutdownHookFailureKind};
pub use signals::{
    ApplicationFocus, ApplicationFocusEvent, ApplicationLifecycle, ApplicationLowMemoryEvent, ApplicationQuitEvent,
    ApplicationSignal, ApplicationSignalCursor, ApplicationSuspendEvent,
};

/// The root engine object. Owns the World and Schedule, provides a builder
/// API for adding plugins, systems, resources, and events.
pub struct App {
    pub world: World,
    pub schedule: Schedule,
}

#[cfg(test)]
#[path = "tests/app/mod.rs"]
mod tests;
