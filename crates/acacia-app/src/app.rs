#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;

use acacia_ecs::{Event, IntoSystem, Phase, Resource, Schedule, World};

use crate::plugin::{Plugin, PluginGroup};
use crate::settings::{SettingsProvider, SettingsRegistry};

/// Newtype wrapper to implement Resource for FunctionRegistry.
#[cfg(not(target_arch = "wasm32"))]
pub struct DylibRegistry(pub acacia_dylib::FunctionRegistry);
#[cfg(not(target_arch = "wasm32"))]
impl Resource for DylibRegistry {}

#[cfg(not(target_arch = "wasm32"))]
impl std::ops::Deref for DylibRegistry {
    type Target = acacia_dylib::FunctionRegistry;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl std::ops::DerefMut for DylibRegistry {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

/// Newtype wrapper to implement Resource for LibWatcher.
#[cfg(not(target_arch = "wasm32"))]
pub struct DylibWatcher(pub acacia_dylib::LibWatcher);
#[cfg(not(target_arch = "wasm32"))]
impl Resource for DylibWatcher {}

/// The root engine object. Owns the World and Schedule, provides a builder
/// API for adding plugins, systems, resources, and events.
pub struct App {
    pub world: World,
    pub schedule: Schedule,
}

impl App {
    pub fn new() -> Self {
        Self {
            world: World::new(),
            schedule: Schedule::new(),
        }
    }

    pub fn add_plugin<P: Plugin>(&mut self, plugin: P) -> &mut Self {
        plugin.build(self);
        self
    }

    pub fn add_plugins<G: PluginGroup>(&mut self, group: G) -> &mut Self {
        group.build(self);
        self
    }

    pub fn add_system<Params>(
        &mut self,
        phase: Phase,
        system: impl IntoSystem<Params, System: 'static>,
    ) -> &mut Self {
        self.schedule.add_system(phase, system);
        self
    }

    pub fn add_exclusive_system(
        &mut self,
        phase: Phase,
        system: impl FnMut(&mut World) + Send + 'static,
    ) -> &mut Self {
        self.schedule.add_exclusive_system(phase, system);
        self
    }

    pub fn add_resource<R: Resource>(&mut self, resource: R) -> &mut Self {
        self.world.insert_resource(resource);
        self
    }

    pub fn add_event<E: Event>(&mut self) -> &mut Self {
        self.world.register_event::<E>();
        self
    }

    /// Register a settings provider type. Inserts `T::default()` as a resource
    /// (if not already present) and adds a `SettingsDescriptor` to the registry
    /// so the settings pipeline can load/save this type.
    pub fn register_settings<T: SettingsProvider>(&mut self) -> &mut Self {
        if self.world.get_resource::<SettingsRegistry>().is_none() {
            self.world.insert_resource(SettingsRegistry::new());
        }
        if self.world.get_resource::<T>().is_none() {
            let config = T::default();
            config.apply_to_world(&mut self.world);
            self.world.insert_resource(config);
        }
        let registry = self.world.resource_mut::<SettingsRegistry>();
        if registry.get(T::KEY).is_none() {
            registry.register::<T>();
        }
        self
    }

    /// Load a native plugin dylib and register it in the FunctionRegistry.
    ///
    /// The shared library must export an `_acacia_manifest` symbol.
    /// Returns the library name on success.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn load_dylib_plugin(&mut self, path: &Path) -> Result<String, acacia_dylib::DylibError> {
        if self.world.get_resource::<DylibRegistry>().is_none() {
            self.world
                .insert_resource(DylibRegistry(acacia_dylib::FunctionRegistry::new()));
        }
        let registry = self.world.resource_mut::<DylibRegistry>();
        let meta = registry.load(path)?;
        Ok(meta.name.clone())
    }

    /// Scan `[native_plugins]` entries from a project config and load each
    /// plugin dylib. `project_root` is the directory containing `acacia.toml`.
    ///
    /// Each entry is expected to have a `path` field relative to `project_root`
    /// pointing at a crate directory whose compiled dylib is located in
    /// `<path>/target/<profile>/`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn discover_native_plugins(
        &mut self,
        plugins: &std::collections::HashMap<String, acacia_dylib::abi::NativePluginEntry>,
        project_root: &Path,
        profile: &str,
    ) {
        for (name, entry) in plugins {
            let crate_dir = project_root.join(&entry.path);
            let dylib_path = acacia_dylib::dylib_output_path(&crate_dir, name, profile);
            if dylib_path.exists() {
                match self.load_dylib_plugin(&dylib_path) {
                    Ok(lib_name) => {
                        tracing::info!("Loaded native plugin '{}' from {:?}", lib_name, dylib_path);
                    }
                    Err(e) => {
                        tracing::warn!(
                            "Failed to load native plugin '{}' from {:?}: {}",
                            name,
                            dylib_path,
                            e
                        );
                    }
                }
            } else {
                tracing::warn!(
                    "Native plugin '{}' dylib not found at {:?}",
                    name,
                    dylib_path
                );
            }
        }
    }

    /// Poll for library hot-reload events and reload changed plugins.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn process_lib_reloads(&mut self) {
        let Some(watcher) = self.world.get_resource_mut::<DylibWatcher>() else {
            return;
        };
        let events = watcher.0.poll();
        if events.is_empty() {
            return;
        }
        let registry = match self.world.get_resource_mut::<DylibRegistry>() {
            Some(r) => &mut r.0 as *mut acacia_dylib::FunctionRegistry,
            None => return,
        };
        for event in events {
            // SAFETY: DylibWatcher and DylibRegistry are disjoint resources.
            let reg = unsafe { &mut *registry };
            match reg.reload(&event.name, &event.path) {
                Ok(meta) => {
                    tracing::info!(
                        "Hot-reloaded native plugin '{}' v{}",
                        meta.name,
                        meta.version
                    );
                }
                Err(e) => {
                    tracing::warn!("Failed to hot-reload '{}': {}", event.name, e);
                }
            }
        }
    }

    /// Run one frame: initialize (if needed) + execute schedule.
    pub fn update(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        self.process_lib_reloads();
        self.schedule.run_once(&mut self.world);
    }

    /// Initialize the schedule and run exactly one frame.
    ///
    /// Windowed/editor runtimes should drive their own loop and call
    /// `update()` for subsequent frames.
    pub fn run_once(&mut self) {
        self.schedule.initialize(&mut self.world);
        self.update();
    }

    /// Compatibility alias for `run_once()`.
    ///
    /// This does not enter a long-running loop. The real game loop is driven
    /// by the window/editor runtime.
    pub fn run(&mut self) {
        self.run_once();
    }

    /// Build a `Schedule` by temporarily wrapping an existing `World` in an
    /// `App`, running a setup closure that adds plugins/systems, then
    /// extracting just the schedule. The world is returned to the caller
    /// with all plugin-registered resources and components intact.
    ///
    /// This is useful for building a play-mode schedule from gameplay plugins
    /// without constructing a new world.
    pub fn build_schedule(world: &mut World, setup: impl FnOnce(&mut App)) -> Schedule {
        let taken = std::mem::replace(world, World::new());
        let mut app = App {
            world: taken,
            schedule: Schedule::new(),
        };
        setup(&mut app);
        *world = app.world;
        app.schedule
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use acacia_ecs::{system::param::ResMut, Event, Phase, Resource};

    use super::*;
    use crate::plugin::{Plugin, PluginGroup};

    struct Counter {
        value: u32,
    }
    impl Resource for Counter {}

    struct MyEvent;
    impl Event for MyEvent {}

    #[test]
    fn app_new_is_valid() {
        let app = App::new();
        assert_eq!(app.world.alive_count(), 0);
    }

    #[test]
    fn add_resource_accessible() {
        let mut app = App::new();
        app.add_resource(Counter { value: 42 });
        assert_eq!(app.world.resource::<Counter>().value, 42);
    }

    #[test]
    fn add_system_and_update() {
        fn increment(mut counter: ResMut<Counter>) {
            counter.value += 1;
        }

        let mut app = App::new();
        app.add_resource(Counter { value: 0 });
        app.add_system(Phase::Update, increment);
        app.update();

        assert_eq!(app.world.resource::<Counter>().value, 1);
    }

    #[test]
    fn add_plugin_calls_build() {
        struct MyPlugin;
        impl Plugin for MyPlugin {
            fn build(&self, app: &mut App) {
                app.add_resource(Counter { value: 99 });
            }
        }

        let mut app = App::new();
        app.add_plugin(MyPlugin);
        assert_eq!(app.world.resource::<Counter>().value, 99);
    }

    #[test]
    fn add_plugins_group() {
        struct MyGroup;
        impl PluginGroup for MyGroup {
            fn build(self, app: &mut App) {
                app.add_resource(Counter { value: 55 });
            }
        }

        let mut app = App::new();
        app.add_plugins(MyGroup);
        assert_eq!(app.world.resource::<Counter>().value, 55);
    }

    #[test]
    fn update_runs_one_frame() {
        fn sys(mut c: ResMut<Counter>) {
            c.value += 1;
        }

        let mut app = App::new();
        app.add_resource(Counter { value: 0 });
        app.add_system(Phase::Update, sys);

        app.update();
        assert_eq!(app.world.resource::<Counter>().value, 1);

        app.update();
        assert_eq!(app.world.resource::<Counter>().value, 2);
    }

    #[test]
    fn plugin_composability() {
        struct PluginA;
        impl Plugin for PluginA {
            fn build(&self, app: &mut App) {
                app.add_resource(Counter { value: 10 });
            }
        }

        struct PluginB;
        impl Plugin for PluginB {
            fn build(&self, app: &mut App) {
                fn double(mut c: ResMut<Counter>) {
                    c.value *= 2;
                }
                app.add_system(Phase::Update, double);
            }
        }

        let mut app = App::new();
        app.add_plugin(PluginA);
        app.add_plugin(PluginB);
        app.update();

        assert_eq!(app.world.resource::<Counter>().value, 20);
    }

    #[test]
    fn run_initializes_and_updates() {
        fn sys(mut c: ResMut<Counter>) {
            c.value += 1;
        }

        let mut app = App::new();
        app.add_resource(Counter { value: 0 });
        app.add_system(Phase::Update, sys);
        app.run();

        assert_eq!(app.world.resource::<Counter>().value, 1);
    }

    #[test]
    fn run_once_initializes_and_updates_one_frame() {
        fn sys(mut c: ResMut<Counter>) {
            c.value += 1;
        }

        let mut app = App::new();
        app.add_resource(Counter { value: 0 });
        app.add_system(Phase::Update, sys);
        app.run_once();

        assert_eq!(app.world.resource::<Counter>().value, 1);
    }

    #[test]
    fn add_event_registers_event() {
        let mut app = App::new();
        app.add_event::<MyEvent>();
        app.world.send_event(MyEvent);
        let events = app.world.read_events::<MyEvent>();
        assert!(events.is_some());
    }

    #[test]
    fn build_schedule_preserves_world() {
        let mut world = World::new();
        world.insert_resource(Counter { value: 10 });

        fn double(mut c: ResMut<Counter>) {
            c.value *= 2;
        }

        let mut schedule = App::build_schedule(&mut world, |app| {
            app.add_system(Phase::Update, double);
        });

        // World still has the resource
        assert_eq!(world.resource::<Counter>().value, 10);

        // Schedule runs against the world
        schedule.run_once(&mut world);
        assert_eq!(world.resource::<Counter>().value, 20);
    }
}
