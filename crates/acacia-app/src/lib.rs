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

use acacia_ecs::{FixedTimestep, Phase, Res, ResMut, Resource};

pub use app::{
    App, AppExit, ShutdownFailure, ShutdownHookFailure, ShutdownHookFailureKind, TickPanic,
};
#[cfg(feature = "console")]
pub use console_plugin::ConsolePlugin;
pub use layer_settings::LayerSettings;
pub use player_config::{
    ColorSpace, CursorLockMode, FullscreenMode, PlayerConfig, WebCanvasResizePolicy,
    WebRenderScaleMode,
};
pub use plugin::{Plugin, PluginGroup};
#[cfg(feature = "profiler-gpu")]
pub use profiler_plugin::PendingGpuPassTimings;
#[cfg(feature = "profiler")]
pub use profiler_plugin::{ProfilerConfigRes, ProfilerPlugin, ProfilerStateRes};
pub use settings::{
    load_all_settings, load_scoped_settings_tables, scan_settings_dir, settings_asset_id,
    CategorySchemaDto, SettingsError, SettingsFieldDef, SettingsFieldType, SettingsLoadReport,
    SettingsProvider, SettingsRange, SettingsRegistry, SettingsSchema, SettingsScope,
    SettingsSection,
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
    time.update_for_schedule();
}

fn sync_fixed_timestep_system(time: Res<Time>, mut fixed: ResMut<FixedTimestep>) {
    fixed.delta_secs = time.delta_secs();
}

/// Minimal engine services shared by lightweight tools, clients, servers, and
/// tests. A minimal app deliberately has no fixed-step accumulator: callers
/// that drive it manually retain the legacy one-FixedUpdate-per-update
/// behavior.
pub struct MinimalPlugins;

impl PluginGroup for MinimalPlugins {
    fn build(self, app: &mut App) {
        if app.world.get_resource::<AppExit>().is_none() {
            app.add_resource(AppExit::default());
        }
        if app.world.get_resource::<Time>().is_none() {
            app.add_resource(Time::default());
        }
        app.register_settings::<LayerSettings>();
        app.register_settings::<PlayerConfig>();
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
        add_fixed_timestep(app);
    }
}

/// Plugins for headless/server operation (no rendering, no audio).
pub struct ServerPlugins;

impl PluginGroup for ServerPlugins {
    fn build(self, app: &mut App) {
        MinimalPlugins.build(app);
        add_fixed_timestep(app);
    }
}

fn add_fixed_timestep(app: &mut App) {
    if app.world.get_resource::<FixedTimestep>().is_none() {
        app.add_resource(FixedTimestep::default());
    }
    app.add_system(Phase::EarlyUpdate, sync_fixed_timestep_system);
}

#[cfg(test)]
mod plugin_group_tests {
    use super::*;

    #[test]
    fn minimal_plugins_insert_variable_time_and_descriptor_registry() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        assert!(app.world.get_resource::<AppExit>().is_some());
        assert!(app.world.get_resource::<Time>().is_some());
        assert!(app.world.get_resource::<FixedTimestep>().is_none());
        assert!(app
            .world
            .get_resource::<DescriptorRegistryResource>()
            .is_some());
    }

    #[test]
    fn default_plugins_share_the_canonical_fixed_simulation_clock() {
        let mut app = App::new();
        app.add_plugins(DefaultPlugins);

        assert!(app.world.get_resource::<FixedTimestep>().is_some());
    }

    #[test]
    fn default_plugins_feed_host_time_into_the_fixed_accumulator() {
        let mut app = App::new();
        app.add_plugins(DefaultPlugins);
        app.world
            .resource_mut::<Time>()
            .advance_before_schedule(std::time::Duration::from_millis(25));

        app.update_guarded().unwrap();

        assert_eq!(app.world.resource::<FixedTimestep>().delta_secs, 0.025);
    }

    #[test]
    fn minimal_plugins_register_player_settings() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        let registry = app.world.resource::<SettingsRegistry>();
        assert!(
            registry.get(PlayerConfig::KEY).is_some(),
            "player settings provider should be registered"
        );
    }

    #[test]
    fn server_plugins_share_the_canonical_fixed_simulation_clock() {
        let mut app = App::new();
        app.add_plugins(ServerPlugins);

        assert!(app.world.get_resource::<FixedTimestep>().is_some());
    }

    #[test]
    fn minimal_plugins_load_player_settings_from_disk() {
        let dir = tempfile::tempdir().unwrap();
        let settings_dir = SettingsScope::Player.directory(dir.path());
        std::fs::create_dir_all(&settings_dir).unwrap();
        std::fs::write(
            settings_dir.join("player.acaciadata"),
            "default_width = 2560\ndefault_height = 1440\nvsync = false\n",
        )
        .unwrap();

        let mut app = App::new();
        app.add_plugins(MinimalPlugins);

        load_all_settings(&mut app.world, dir.path());

        let config = app.world.resource::<PlayerConfig>();
        assert_eq!(config.default_width, 2560);
        assert_eq!(config.default_height, 1440);
        assert!(!config.vsync);
        // Fields absent from the file keep their defaults.
        assert!(config.resizable);
    }

    #[test]
    fn player_settings_are_not_loaded_from_project_scope() {
        let dir = tempfile::tempdir().unwrap();
        let settings_dir = SettingsScope::Project.directory(dir.path());
        std::fs::create_dir_all(&settings_dir).unwrap();
        std::fs::write(
            settings_dir.join("player.acaciadata"),
            "default_width = 2560\n",
        )
        .unwrap();

        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        load_all_settings(&mut app.world, dir.path());

        assert_eq!(
            app.world.resource::<PlayerConfig>().default_width,
            PlayerConfig::default().default_width
        );
    }
}
