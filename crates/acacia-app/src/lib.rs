#![cfg_attr(not(feature = "std"), no_std)]
#![warn(
    clippy::std_instead_of_core,
    clippy::std_instead_of_alloc,
    clippy::alloc_instead_of_core
)]

extern crate alloc;

#[cfg(all(test, not(feature = "std")))]
extern crate std;

pub mod app;
#[cfg(feature = "console")]
pub mod console_plugin;
pub mod controlled_clock;
pub mod frame_demand;
mod launch_values;
pub mod layer_settings;
pub mod tag_settings;
pub use tag_settings::TagSettings;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub mod testing_settings;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use testing_settings::TestingSettings;
pub mod player_settings;
pub mod plugin;
#[cfg(feature = "profiler")]
#[allow(clippy::std_instead_of_core)]
pub mod profiler_plugin;
mod render_layer_mask;
pub mod settings;
mod sort_layer;
pub use controlled_clock::{ControlledClock, ControlledClockError};
pub mod time;

pub use acacia_ecs::FrameExecution;
use acacia_ecs::{FixedTimestep, Phase, Res, ResMut};

#[cfg(feature = "std")]
pub use app::TickPanic;
pub use app::{
    App, AppExit, ApplicationFocus, ApplicationLifecycle, ApplicationSignal, ApplicationSignalCursor, ShutdownError,
    ShutdownHookError, ShutdownHookFailureKind,
};
#[cfg(feature = "console")]
pub use console_plugin::ConsolePlugin;
pub use frame_demand::{FrameDemand, FrameWork};
pub use launch_values::{LaunchValueError, LaunchValues};
pub use layer_settings::{CollisionSettings, RenderLayerSettings, ZoneLayerSettings};
pub use player_settings::{
    ColorSpace, FrameRenderMode, FrameUpdateMode, PlayerSettings, PresentMode, WebCanvasResizePolicy,
    WebRenderScaleMode, WindowMode,
};
pub use plugin::{Plugin, PluginGroup};
#[cfg(feature = "profiler-gpu")]
pub use profiler_plugin::PendingGpuPassTimings;
#[cfg(feature = "profiler")]
pub use profiler_plugin::{ProfilerConfigRes, ProfilerPlugin, ProfilerStateRes, profiler_frame_number};
pub use render_layer_mask::RenderLayerMask;
#[cfg(any(feature = "authoring", test))]
pub use settings::{
    AuthoringSettingsProvider, SettingsFieldDef, SettingsFieldType, SettingsRange, SettingsSchema, SettingsSection,
    decode_authored_settings_table,
};
pub use settings::{
    PendingProjectSetting, PendingProjectSettings, PreparedSettingsApply, ProjectSettingsClaims, ProjectSettingsTables,
    RustProjectSettingsClaim, SettingsDecodeError, SettingsEntry, SettingsError, SettingsLoadReport, SettingsProvider,
    SettingsRegistry, SettingsScope, SettingsTableOrderError, UnownedProjectSettings, decode_settings_table,
    finalize_project_settings, load_scoped_settings_entries, load_scoped_settings_tables, settings_asset_id,
    validate_project_settings_claims,
};
#[cfg(feature = "std")]
pub use settings::{SettingsScanError, load_all_settings, load_all_settings_with_policy, scan_settings_dir};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use settings::{
    load_authored_runtime_settings, load_authored_runtime_settings_with_policy, scan_authored_settings_dir,
};
pub use sort_layer::{SortLayer, SortOrder};
pub use time::{ClockError, ClockId, ClockIdError, ClockState, Time};

fn update_time_system(mut time: ResMut<Time>) {
    crate::engine::TimeState::of_mut(&mut time).update_for_schedule();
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
        if app.world.get_resource::<ApplicationFocus>().is_none() {
            app.add_resource(ApplicationFocus::default());
        }
        if app.world.get_resource::<ApplicationLifecycle>().is_none() {
            app.add_resource(ApplicationLifecycle::default());
        }
        if app.world.get_resource::<Time>().is_none() {
            app.add_resource(Time::default());
        }
        app.register_settings::<RenderLayerSettings>();
        app.register_settings::<CollisionSettings>();
        app.register_settings::<ZoneLayerSettings>();
        app.register_settings::<TagSettings>();
        app.register_settings::<PlayerSettings>();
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

pub mod engine;
pub mod script;

#[cfg(test)]
#[path = "tests/plugin_group_tests/mod.rs"]
mod plugin_group_tests;
