#[cfg(test)]
use std::path::Path;

#[cfg(test)]
use acacia_editor::session::{EditorCommandResult, EditorSession};
#[cfg(test)]
use acacia_editor::state::AssetEntry;
#[cfg(test)]
use slint::{ComponentHandle, Model};

#[cfg(test)]
use crate::dock::bind::DockState;
#[cfg(test)]
use crate::*;

#[cfg(feature = "acceptance-hierarchy-driver")]
pub(crate) mod acceptance_hierarchy_driver;
mod action_context;
mod action_registry;
mod action_surface;
#[cfg(feature = "editor-package-acacia-animation3d")]
mod animation_actions;
mod app_state;
mod application;
mod asset_actions;
mod asset_create_actions;
#[cfg(all(
    feature = "editor-package-acacia-ui",
    feature = "editor-package-acacia-rendering3d"
))]
mod asset_preview_input;
mod asset_structure_actions;
mod background_work;
mod build_actions;
mod command_helpers;
mod console;
mod console_actions;
mod controls_logic;
mod dock_actions;
mod dock_floating;
mod floating_windows;
mod game_view;
mod game_view_input;
mod game_view_metrics;
mod gpu_context;
#[cfg(feature = "editor-package-acacia-graph")]
mod graph_actions;
#[cfg(feature = "editor-package-acacia-graph")]
mod graph_surface;
mod inspector_actions;
mod inspector_component_actions;
mod inspector_helpers;
mod inspector_layer_mask_actions;
mod inspector_node_asset_actions;
mod inspector_reference_actions;
#[cfg(feature = "editor-package-acacia-ui")]
mod inspector_ui_actions;
mod live_capture;
mod live_control;
mod live_editor_control;
mod live_endpoint;
mod live_game_view_control;
mod live_response;
mod live_timeline_control;
mod managed_declarations;
mod model_helpers;
mod play_actions;
mod play_runtime;
mod play_session;
mod profiler_actions;
mod project_actions;
mod project_capabilities;
mod project_paths;
mod recent_projects;
mod refresh;
mod render_coordinator;
mod render_timer;
mod script_build;
mod selection_helpers;
mod shell_actions;
mod smoke_checks;
mod smoke_mode;
mod startup_host;
mod startup_report;
mod surface_projection;
mod surface_sync;
mod template_presets;
#[cfg(feature = "editor-package-acacia-timeline")]
mod timeline_actions;
mod toast;
mod ui_resources;
mod viewport_context;
mod viewport_input;
mod viewport_play_input;
mod viewport_preview;
mod viewport_preview_key;
mod viewport_reflect;
mod viewport_startup;
mod viewport_surfaces;
mod wheel_scroll;
mod window_lifecycle;
mod world_actions;
mod world_lifecycle;

use self::action_context::ActionContext;
use self::app_state::*;
use self::application::EditorApplication;
#[cfg(test)]
use self::command_helpers::note_settings_apply_on_next_play;
#[cfg(test)]
use self::command_helpers::parse_labels;
use self::console::{push_console_entry_synced, push_console_error};
#[cfg(test)]
use self::game_view_metrics::{
    game_view_profile, game_view_profile_labels, panel_point_to_buffer_px, RenderBufferMetrics,
};
#[cfg(test)]
use self::game_view_metrics::{
    game_view_render_metrics, game_view_render_metrics_with_fallback, ViewportSurfaceMetrics,
};
#[cfg(test)]
use self::live_control::{resolve_control_route, ControlRoute};
#[cfg(test)]
use self::live_response::encode_png;
#[cfg(test)]
use self::managed_declarations::{managed_menu_entries, node_create_menu_entries};
#[cfg(test)]
use self::play_session::play_can_step_one_state;
#[cfg(test)]
use self::play_session::{play_should_step_state, viewport_should_consume_play_snapshot};
#[cfg(test)]
use self::project_capabilities::{
    build_target_for_project, host_target_index, host_target_token, sync_build_targets_for_project,
};
#[cfg(test)]
use self::project_paths::{node_asset_stem, unique_asset_stem};
#[cfg(test)]
use self::project_paths::{
    project_path_matches_current, project_relative_path, save_world_as_filename_seed,
    unique_folder_name, world_open_argument,
};
use self::refresh::apply_refresh;
use self::render_coordinator::RenderCoordinator;
use self::startup_report::{report_startup_failed, report_startup_ready};
#[cfg(test)]
use self::template_presets::{default_new_project_template_id, template_preset_rows};
#[cfg(test)]
use self::toast::{append_toast, remove_toast, ToastKind};
#[cfg(test)]
use self::viewport_play_input::{play_key_name, play_text_input};
#[cfg(all(test, feature = "editor-package-acacia-ui"))]
use self::viewport_preview::ui_document_preview_world;
use self::viewport_startup::summarize;
#[cfg(test)]
use acacia_editor_host::project_init::project_settings_categories;
#[cfg(test)]
use acacia_editor_host::project_packages::missing_editor_packages_for_project;
#[cfg(test)]
use acacia_editor_protocol::routes::{LiveArguments, PlayAction, TimelineScrubAction};

pub fn main() -> Result<(), Box<dyn std::error::Error>> {
    // The launcher only learns whether this process opened the project from the
    // verdict below, so every exit out of construction has to name itself.
    match EditorApplication::new() {
        Ok(application) => {
            report_startup_ready();
            application.run()
        }
        Err(err) => {
            report_startup_failed(&err.to_string());
            Err(err)
        }
    }
}

#[cfg(test)]
#[path = "tests/app/mod.rs"]
mod tests;

/// Headless visual-review harness: renders the full editor chrome through Slint's
/// software renderer and writes a PNG, so the Material-on-Unity restyle can be
/// eyeballed without a display server. Ignored by default because it installs the
/// process-global Slint platform; run it explicitly:
///   cargo test -p acacia-editor-shell -- --ignored --test-threads=1 render_editor_screenshot
#[cfg(test)]
#[path = "tests/app/screenshot_harness/mod.rs"]
mod screenshot_harness;

#[cfg(test)]
use acacia_editor::project_capabilities::{
    editor_package_capabilities_for_project, enabled_build_targets_for_project,
    render_authoring_capabilities_for_project, EditorPackageCapabilities,
};
