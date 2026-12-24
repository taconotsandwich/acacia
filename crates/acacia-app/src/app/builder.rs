use super::App;

use acacia_ecs::{Event, IntoSystem, Phase, Resource, Schedule, SystemConfig, World};

use crate::frame_demand::FrameDemand;
use crate::plugin::{Plugin, PluginGroup};
use crate::settings::{SettingsProvider, SettingsRegistry};

impl App {
    pub fn new() -> Self {
        let mut world = World::new();
        world.insert_resource(FrameDemand::default());
        world.insert_resource(acacia_events::EngineEventQueue::new());
        world.insert_resource(super::signals::AppEventSignalCursor::default());
        world.register_event::<super::signals::ApplicationQuitEvent>();
        world.register_event::<super::signals::ApplicationFocusEvent>();
        world.register_event::<super::signals::ApplicationSuspendEvent>();
        world.register_event::<super::signals::ApplicationLowMemoryEvent>();
        Self {
            world,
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

    pub fn add_system<Params>(&mut self, phase: Phase, system: impl IntoSystem<Params, System: 'static>) -> &mut Self {
        self.schedule.add_system(phase, system);
        self
    }

    /// Add a system with its set and its run conditions, as
    /// `IntoSystemConfig` gives it.
    pub fn add_system_config(&mut self, phase: Phase, config: SystemConfig) -> &mut Self {
        self.schedule.add_system_config(phase, config);
        self
    }

    pub fn add_schedule_thread_system<Params>(
        &mut self,
        phase: Phase,
        system: impl IntoSystem<Params, System: 'static>,
    ) -> &mut Self {
        self.schedule.add_schedule_thread_system(phase, system);
        self
    }

    pub fn add_schedule_thread_system_to_set<Params>(
        &mut self,
        phase: Phase,
        set: &str,
        system: impl IntoSystem<Params, System: 'static>,
    ) -> &mut Self {
        self.schedule.add_schedule_thread_system_to_set(phase, set, system);
        self
    }

    pub fn add_exclusive_system(&mut self, phase: Phase, system: impl FnMut(&mut World) + Send + 'static) -> &mut Self {
        self.schedule.add_exclusive_system(phase, system);
        self
    }

    pub fn add_exclusive_system_to_set(
        &mut self,
        phase: Phase,
        set: &str,
        system: impl FnMut(&mut World) + Send + 'static,
    ) -> &mut Self {
        self.schedule.add_exclusive_system_to_set(phase, set, system);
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
    /// so the settings pipeline can load this type.
    pub fn register_settings<T: SettingsProvider>(&mut self) -> &mut Self {
        if self.world.get_resource::<SettingsRegistry>().is_none() {
            self.world.insert_resource(SettingsRegistry::new());
        }
        if self.world.get_resource::<T>().is_none() {
            let config = T::default();
            let apply = config
                .prepare_apply(&self.world)
                .unwrap_or_else(|error| panic!("default settings '{}' are invalid: {error}", T::KEY));
            apply(&mut self.world);
        }
        let mut registry = self.world.resource_mut::<SettingsRegistry>();
        registry.register::<T>();
        self
    }
    /// Build a `Schedule` by temporarily wrapping an existing `World` in an
    /// `App`, running a setup closure that adds plugins/systems, then
    /// extracting just the schedule. The world is returned to the caller
    /// with all plugin-registered resources and components intact.
    ///
    /// This is useful for building a play-mode schedule from gameplay plugins
    /// without constructing a new world.
    pub fn build_schedule(world: &mut World, setup: impl FnOnce(&mut App)) -> Schedule {
        let taken = core::mem::replace(world, World::new());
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
