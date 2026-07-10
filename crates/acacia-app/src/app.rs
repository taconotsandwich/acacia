use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

use acacia_ecs::{Resource, Schedule, World};

mod builder;
mod native_plugins;
mod runtime;

type ShutdownHook = Box<dyn FnOnce(&mut World) + Send + Sync + 'static>;

struct ShutdownHooks(Vec<ShutdownHook>);

impl Resource for ShutdownHooks {}

#[derive(Clone, Debug, Default)]
pub struct AppExit {
    requested: Arc<AtomicBool>,
}

impl AppExit {
    pub fn request(&self) {
        self.requested.store(true, Ordering::Release);
    }

    pub fn is_requested(&self) -> bool {
        self.requested.load(Ordering::Acquire)
    }
}

impl Resource for AppExit {}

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

impl App {
    pub fn add_shutdown_hook(
        &mut self,
        hook: impl FnOnce(&mut World) + Send + Sync + 'static,
    ) -> &mut Self {
        if self.world.get_resource::<ShutdownHooks>().is_none() {
            self.world.insert_resource(ShutdownHooks(Vec::new()));
        }
        self.world
            .resource_mut::<ShutdownHooks>()
            .0
            .push(Box::new(hook));
        self
    }

    pub fn shutdown(&mut self) {
        let Some(hooks) = self.world.remove_resource::<ShutdownHooks>() else {
            return;
        };

        for hook in hooks.0.into_iter().rev() {
            hook(&mut self.world);
        }
    }
}

#[cfg(test)]
#[path = "app/tests.rs"]
mod tests;
