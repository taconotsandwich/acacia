pub mod app;
#[cfg(feature = "console")]
pub mod console_plugin;
pub mod layer_settings;
pub mod player_config;
pub mod plugin;
#[cfg(feature = "profiler")]
pub mod profiler_plugin;
pub mod settings;
pub mod time;

use acacia_ecs::{Phase, ResMut, Resource};

pub use app::App;
pub use app::TickPanic;
#[cfg(feature = "console")]
pub use console_plugin::ConsolePlugin;
pub use layer_settings::LayerSettings;
pub use player_config::{ColorSpace, CursorLockMode, FullscreenMode, PlayerConfig};
pub use plugin::{Plugin, PluginGroup};
#[cfg(feature = "profiler-gpu")]
pub use profiler_plugin::PendingGpuPassTimings;
#[cfg(feature = "profiler")]
pub use profiler_plugin::{ProfilerConfigRes, ProfilerPlugin, ProfilerStateRes};
pub use settings::{
    load_all_settings, scan_settings_dir, settings_asset_id, CategorySchemaDto, SettingsError,
    SettingsFieldDef, SettingsFieldType, SettingsProvider, SettingsRange, SettingsRegistry,
    SettingsSchema, SettingsSection,
};
pub use time::Time;

/// ECS resource wrapper for the canonical descriptor registry.
pub struct DescriptorRegistryResource(pub acacia_api_desc::DescriptorRegistry);

impl Resource for DescriptorRegistryResource {}

impl std::ops::Deref for DescriptorRegistryResource {
    type Target = acacia_api_desc::DescriptorRegistry;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for DescriptorRegistryResource {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

fn update_time_system(mut time: ResMut<Time>) {
    time.update();
}

/// Minimal set of plugins for testing and headless operation.
pub struct MinimalPlugins;

impl PluginGroup for MinimalPlugins {
    fn build(self, app: &mut App) {
        if app.world.get_resource::<Time>().is_none() {
            app.add_resource(Time::default());
        }
        app.register_settings::<LayerSettings>();
        if app
            .world
            .get_resource::<DescriptorRegistryResource>()
            .is_none()
        {
            app.add_resource(DescriptorRegistryResource(
                acacia_api_desc::DescriptorRegistry::new(),
            ));
        }
        app.add_system(Phase::EarlyUpdate, update_time_system);
    }
}

/// Default set of plugins for desktop applications.
/// Will include rendering, input, audio, etc. when those are ready.
pub struct DefaultPlugins;

impl PluginGroup for DefaultPlugins {
    fn build(self, app: &mut App) {
        MinimalPlugins.build(app);
    }
}

/// Plugins for headless/server operation (no rendering, no audio).
pub struct ServerPlugins;

impl PluginGroup for ServerPlugins {
    fn build(self, app: &mut App) {
        MinimalPlugins.build(app);
    }
}

#[cfg(test)]
mod plugin_group_tests {
    use super::*;

    #[test]
    fn minimal_plugins_insert_time_and_descriptor_registry() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        assert!(app.world.get_resource::<Time>().is_some());
        assert!(app
            .world
            .get_resource::<DescriptorRegistryResource>()
            .is_some());
    }
}
