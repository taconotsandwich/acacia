use std::cell::RefCell;
#[cfg(test)]
use std::path::Path;
use std::rc::Rc;

use acacia_console::{ConsoleTracingLayer, LogCollector};
use acacia_editor::project::BuildCancelHandle;
use acacia_editor::service::EditorJobId;
#[cfg(test)]
use acacia_editor::service::{EditorCommandResult, EditorService};
#[cfg(test)]
use acacia_editor::state::AssetEntry;
use slint::ComponentHandle;
#[cfg(test)]
use slint::Model;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::EnvFilter;

use crate::dock::bind::DockState;
use crate::*;
use acacia_editor_runtime::RuntimePlayBackend;

mod action_registry;
#[cfg(feature = "editor-package-acacia-animation")]
mod animation_actions;
mod app_state;
mod asset_actions;
mod asset_create_actions;
mod asset_structure_actions;
mod bootstrap;
mod build_actions;
mod build_jobs;
mod command_helpers;
mod console;
mod console_actions;
mod dock_actions;
mod dock_floating;
mod floating_forwarders;
mod game_view;
mod game_view_input;
#[cfg(feature = "editor-package-acacia-graph")]
mod graph_actions;
#[cfg(feature = "editor-package-acacia-graph")]
mod graph_surface;
mod import_watcher;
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
mod live_game_view_control;
mod live_response;
mod live_route;
mod live_server;
mod live_timeline_control;
mod managed_declarations;
mod model_helpers;
mod model_thumbnails;
mod play_actions;
mod play_runtime;
mod play_session;
mod profiler_actions;
mod project_actions;
mod project_capabilities;
mod project_paths;
mod project_settings;
mod recent_projects;
mod refresh;
mod render_timer;
mod render_timer_surfaces;
mod script_build;
mod selection_helpers;
mod shared_state;
mod shell_actions;
mod smoke_checks;
mod smoke_mode;
mod startup_context;
mod startup_host;
mod startup_packages;
mod surface_sync;
mod template_presets;
#[cfg(feature = "editor-package-acacia-timeline")]
mod timeline_actions;
mod toast;
mod viewport_input;
mod viewport_play_input;
mod viewport_preview;
mod viewport_reflect;
mod viewport_startup;
mod viewport_surfaces;
mod wheel_scroll;
mod window_lifecycle;
mod world_actions;
mod world_lifecycle;

use self::action_registry::wire_actions;
use self::app_state::*;
use self::build_jobs::{BuildScriptsCompletion, PlatformBuildMessage};
#[cfg(test)]
use self::command_helpers::note_settings_apply_on_next_play;
#[cfg(test)]
use self::command_helpers::parse_labels;
use self::console::{push_console_entry_synced, push_console_error};
use self::dock_actions::wire_dock;
use self::dock_floating::restore_floating_panels;
use self::game_view::seed_game_view_profiles;
#[cfg(test)]
use self::game_view::{
    game_view_profile, game_view_profile_labels, panel_point_to_buffer_px, RenderBufferMetrics,
};
#[cfg(test)]
use self::game_view::{
    game_view_render_metrics, game_view_render_metrics_with_fallback, ViewportSurfaceMetrics,
};
#[cfg(test)]
use self::live_response::encode_png;
#[cfg(test)]
use self::live_route::{parse_live_route, LiveRoute, LiveSurface, PlayAction};
use self::managed_declarations::managed_window_panels;
#[cfg(test)]
use self::managed_declarations::{managed_menu_entries, node_create_menu_entries};
#[cfg(test)]
use self::play_session::play_can_step_one_state;
use self::play_session::PlaySessionState;
#[cfg(test)]
use self::play_session::{play_should_step_state, viewport_should_consume_play_snapshot};
#[cfg(test)]
use self::project_capabilities::{
    build_target_for_project, editor_package_capabilities_for_project,
    enabled_build_targets_for_project, host_target_index, host_target_token,
    render_authoring_capabilities_for_project, sync_build_targets_for_project,
    EditorPackageCapabilities,
};
use self::project_capabilities::{
    panel_availability_for_project, sync_package_capabilities_for_project,
};
use self::project_paths::loaded_project_root;
#[cfg(test)]
use self::project_paths::{node_asset_stem, unique_asset_stem};
#[cfg(test)]
use self::project_paths::{
    project_path_matches_current, project_relative_path, save_world_as_filename_seed,
    unique_folder_name, world_open_argument,
};
#[cfg(test)]
use self::project_settings::project_settings_categories;
use self::recent_projects::refresh_recent_project_rows;
use self::refresh::apply_refresh;
use self::shared_state::{
    editor_surface_can_poll_pending_readback, editor_surface_should_render,
    request_viewport_frames, REFLECT, THUMBS,
};
use self::startup_context::create_startup_context;
#[cfg(test)]
use self::startup_packages::missing_editor_packages_for_project;
use self::template_presets::seed_new_project_template_presets;
#[cfg(test)]
use self::template_presets::{default_new_project_template_id, template_preset_rows};
#[cfg(test)]
use self::toast::{append_toast, remove_toast, ToastKind};
use self::viewport_input::{wire_viewport_input, ViewportInput};
#[cfg(test)]
use self::viewport_play_input::{play_key_name, play_text_input};
#[cfg(all(test, feature = "editor-package-acacia-ui"))]
use self::viewport_preview::ui_document_preview_world;
use self::viewport_preview::ViewportPreviewKey;
use self::viewport_startup::{create_startup_renderers, summarize};
use self::viewport_surfaces::sync_viewport_context_from_dock;
use self::window_lifecycle::request_startup_maximize;

pub fn main() -> Result<(), Box<dyn std::error::Error>> {
    bootstrap::run()
}

#[cfg(test)]
mod tests;

/// Headless visual-review harness: renders the full editor chrome through Slint's
/// software renderer and writes a PNG, so the Material-on-Unity restyle can be
/// eyeballed without a display server. Ignored by default because it installs the
/// process-global Slint platform; run it explicitly:
///   cargo test -p acacia-editor-shell -- --ignored --test-threads=1 render_editor_screenshot
#[cfg(test)]
mod screenshot_harness;
