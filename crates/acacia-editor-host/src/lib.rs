//! This crate holds the frontend-neutral editor runtime.

pub mod activity_actions;

pub mod background_work;
pub mod builds;
pub mod extension_hooks;
pub mod frame_diagnostics;
pub mod game_view_metrics;
pub(crate) mod image_cache;
pub mod import_watcher;
pub mod launcher;
pub mod lighting_bakes;
pub mod live_response;
pub mod live_routes;
pub mod logs;
pub mod managed_editor;
pub(crate) mod model_assets;
pub mod model_meshes;
pub mod model_thumbnails;
pub(crate) mod navigation_bakes;
pub mod play_builds;
pub mod play_input;
pub mod play_presentation;
pub mod play_runtime;
pub(crate) mod project_files;
pub mod project_init;
pub mod project_packages;
pub mod project_window;
pub mod render_coordinator;
#[cfg(any(test, feature = "route-samples"))]
pub mod route_samples;
pub mod scene_view_mode;
pub mod script_build;
#[cfg(any(test, feature = "benchmarks"))]
pub mod scripting_bench;
pub mod session_thread;
pub mod snapshot_queries;
pub mod sprite_preview;
pub mod startup;
pub mod thumbnails;
pub mod viewport_contract;
pub mod viewport_input;
pub mod viewport_preview;
pub mod viewport_preview_key;
pub mod viewport_startup;
pub mod world_view;

/// The fixtures the tests of this crate share with the tests of the package
/// editors that drive a live editor.
#[cfg(any(test, feature = "test-support"))]
#[path = "tests/support/mod.rs"]
pub mod test_support;

pub mod document_workflow;
pub mod notifications;

pub mod new_project;

pub mod file_selection;

pub mod dock_windows;

mod agentic;
pub mod editor_services;

pub mod editor_events;

pub mod presentation;

pub mod input_focus;

pub mod profiler_metrics_projection;
pub mod profiler_projection;

#[cfg(test)]
fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|registry| {
        session_thread::tests::frames::files::register(registry);
        session_thread::tests::presentation::register(registry);
        thumbnails::tests::register(registry);
        agentic::tests::baking::register(registry);
        render_coordinator::timeline::tests::register(registry);
        test_support::world_view::register(registry);
        editor_services::rust_extensions::linked_tests::register(registry);
    });
}
