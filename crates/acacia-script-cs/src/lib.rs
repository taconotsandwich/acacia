// --- Core re-exports (explicit to avoid module name conflicts) ---
pub use acacia_scripting_core::bootstrap_error;
pub use acacia_scripting_core::data_dispatch;
pub use acacia_scripting_core::data_store;
pub use acacia_scripting_core::dispatch;
pub use acacia_scripting_core::error_buffer;
pub use acacia_scripting_core::field_map;
pub use acacia_scripting_core::generated;
pub use acacia_scripting_core::host_marker;
pub use acacia_scripting_core::play_load_error;
pub use acacia_scripting_core::script_commands;
pub use acacia_scripting_core::status;
pub use acacia_scripting_core::time;
pub use acacia_scripting_core::types;

// Key type re-exports (these were in the old lib.rs)
pub use acacia_scripting_core::ScriptDispatcher;
pub use acacia_scripting_core::StatusCode;
pub use acacia_scripting_core::acacia_ffi_main_program_marker;
pub use acacia_scripting_core::types::*;
pub use acacia_scripting_core::{acacia_clear_error, acacia_get_last_error};

// --- Domain FFI re-exports ---
pub use acacia_scripting_ffi::domain_commands;
pub use acacia_scripting_ffi::package_hooks::reset_administrative_state;
pub use acacia_scripting_ffi::plugin;
pub use acacia_scripting_ffi::reconcile_managed_lifecycle_graph;
pub use acacia_scripting_ffi::systems;

// --- Unified ffi module merging all 3 sub-crates ---
pub mod ffi {
    pub use acacia_scripting_core::ffi::*;
    pub use acacia_scripting_ffi::ffi::*;
}

// --- Hosting (stays in this crate, feature-gated) ---
pub mod hosting;

pub mod package_ffi;

#[cfg(all(
    feature = "acacia-animation2d",
    feature = "acacia-animation3d",
    feature = "test-fixtures"
))]
pub mod test_fixtures;

#[cfg(all(
    feature = "acacia-animation2d",
    feature = "acacia-animation3d",
    feature = "test-fixtures"
))]
use test_fixtures::animation::{
    acacia_test_animation_begin_script, acacia_test_animation_catalog_unloadable,
    acacia_test_animation_end_script, acacia_test_animation_load_graph,
    acacia_test_animation_load_montage, acacia_test_animation_load_pose_clip,
    acacia_test_animation_load_sprite_clip, acacia_test_animation_step,
    acacia_test_animation_world_install, acacia_test_animation_world_uninstall,
    acacia_test_animator3d_attach,
};

#[cfg(all(
    feature = "acacia-animation2d",
    feature = "acacia-animation3d",
    feature = "test-fixtures"
))]
acacia_scripting_core::domain_ffi_exports! {
    domain: "acacia-script-cs",
    exports: [
        acacia_test_animation_world_install,
        acacia_test_animation_world_uninstall,
        acacia_test_animation_step,
        acacia_test_animation_begin_script,
        acacia_test_animation_end_script,
        acacia_test_animation_catalog_unloadable,
        acacia_test_animation_load_sprite_clip,
        acacia_test_animation_load_pose_clip,
        acacia_test_animation_load_montage,
        acacia_test_animation_load_graph,
        acacia_test_animator3d_attach,
    ],
}

pub struct ScriptingPlugin;

impl acacia_app::plugin::Plugin for ScriptingPlugin {
    fn build(&self, app: &mut acacia_app::App) {
        package_ffi::register();
        acacia_app::plugin::Plugin::build(&acacia_scripting_ffi::ScriptingPlugin, app);
    }
}
