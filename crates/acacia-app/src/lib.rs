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

use acacia_ecs::{FixedTimestep, Phase, Res, ResMut};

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
#[cfg(any(feature = "authoring", test))]
pub use settings::{
    decode_authored_settings_table, load_all_authored_settings, scan_authored_settings_dir,
    AuthoringSettingsProvider, SettingsFieldDef, SettingsFieldType, SettingsRange, SettingsSchema,
    SettingsSection,
};
pub use settings::{
    decode_settings_table, load_all_settings, load_scoped_settings_tables, scan_settings_dir,
    settings_asset_id, PreparedSettingsApply, SettingsError, SettingsLoadReport, SettingsProvider,
    SettingsRegistry, SettingsScanError, SettingsScope,
};
pub use time::Time;

fn update_time_system(mut time: ResMut<Time>) {
    time.update_for_schedule();
}

fn sync_fixed_timestep_system(time: Res<Time>, mut fixed: ResMut<FixedTimestep>) {
    fixed.delta_secs = time.delta_secs();
}

/// Minimal engine services shared by lightweight tools, clients, servers, and
/// tests. A minimal app deliberately has no fixed-step accumulator, so callers
/// that drive it manually run one FixedUpdate per update.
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
#[path = "tests/plugin_group_tests/mod.rs"]
mod plugin_group_tests;
