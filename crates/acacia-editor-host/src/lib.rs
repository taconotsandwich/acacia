//! This crate holds the frontend-neutral editor runtime.

// Links the package editors whose route handlers the live editor dispatches to.
#[cfg(feature = "editor-package-acacia-terrain2d")]
extern crate acacia_terrain_editor;
#[cfg(feature = "editor-package-acacia-tilemap3d")]
extern crate acacia_tilemap_editor;

#[cfg(feature = "editor-package-acacia-editor")]
pub mod activity_actions;

#[cfg(feature = "editor-package-acacia-editor")]
pub mod background_work;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod builds;
#[cfg(all(unix, feature = "editor-package-acacia-editor"))]
pub mod control;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod extension_hooks;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod frame_diagnostics;
#[cfg(feature = "editor-package-acacia-editor")]
mod game_ui_hooks;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod game_view_metrics;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod import_watcher;
#[cfg(all(
    feature = "editor-package-acacia-editor",
    feature = "editor-package-acacia-rendering3d"
))]
pub mod lighting_bakes;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod live_response;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod live_routes;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod logs;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod managed_editor;
#[cfg(feature = "editor-package-acacia-editor")]
pub(crate) mod model_assets;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod model_thumbnails;
#[cfg(feature = "editor-package-acacia-editor")]
pub(crate) mod navigation_bakes;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod play_builds;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod play_input;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod play_presentation;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod play_runtime;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod project_init;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod project_packages;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod project_window;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod render_coordinator;
#[cfg(all(
    feature = "editor-package-acacia-editor",
    any(test, feature = "route-samples")
))]
pub mod route_samples;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod scene_view_mode;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod script_build;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod session_thread;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod snapshot_queries;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod startup;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod thumbnails;
#[cfg(all(
    feature = "editor-package-acacia-editor",
    feature = "editor-package-acacia-tweening"
))]
pub mod tween_preview;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod viewport_contract;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod viewport_input;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod viewport_preview;
pub mod viewport_preview_key;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod viewport_startup;
#[cfg(all(
    feature = "editor-package-acacia-editor",
    feature = "editor-package-acacia-rendering3d"
))]
mod world_transform_3d;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod world_view;
#[cfg(all(
    feature = "editor-package-acacia-editor",
    feature = "editor-package-acacia-rendering3d"
))]
mod world_view_contributions;
#[cfg(all(
    feature = "editor-package-acacia-editor",
    feature = "editor-package-acacia-rendering3d"
))]
mod world_view_install;

#[cfg(all(test, feature = "editor-package-acacia-editor"))]
#[path = "tests/world_view.rs"]
mod test_world_view;

#[cfg(feature = "editor-package-acacia-editor")]
pub mod document_workflow;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod notifications;

#[cfg(feature = "editor-package-acacia-editor")]
pub mod new_project;

#[cfg(feature = "editor-package-acacia-editor")]
pub mod file_selection;

#[cfg(feature = "editor-package-acacia-editor")]
pub mod dock_windows;

#[cfg(feature = "editor-package-acacia-editor")]
mod agentic;
#[cfg(feature = "editor-package-acacia-editor")]
pub mod editor_services;

#[cfg(feature = "editor-package-acacia-editor")]
pub mod editor_events;

pub mod presentation;

#[cfg(feature = "editor-package-acacia-editor")]
pub mod input_focus;

#[cfg(feature = "editor-package-acacia-editor")]
pub mod profiler_projection;

#[cfg(all(
    feature = "editor-package-acacia-editor",
    feature = "editor-package-acacia-rendering3d"
))]
#[path = "viewport/lighting.rs"]
pub mod lighting;
