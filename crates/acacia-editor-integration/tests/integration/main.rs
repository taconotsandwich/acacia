//! Integration test harness for cross-package editor, play, inspection, and
//! rendering suites.

#[cfg(all(unix, feature = "editor-shell"))]
extern crate acacia_editor_app;

#[cfg(all(
    unix,
    feature = "editor-shell",
    feature = "acacia-graph",
    feature = "acacia-animation2d",
    feature = "acacia-animation3d",
    feature = "acacia-rendering3d"
))]
mod animation3d_rendering3d;
#[cfg(all(
    unix,
    feature = "acacia-editor",
    feature = "acacia-audio",
    any(feature = "acacia-input", feature = "acacia-rendering")
))]
mod audio_play;
#[cfg(all(
    unix,
    feature = "editor-shell",
    feature = "acacia-editor",
    feature = "acacia-rendering",
    feature = "acacia-tilemap",
    feature = "acacia-tilemap3d"
))]
mod auto_tile_parity;
#[cfg(all(
    unix,
    feature = "acacia-behavior",
    feature = "acacia-graph",
    feature = "acacia-animation2d",
    feature = "acacia-animation3d"
))]
pub mod behavior_authored;
#[cfg(all(
    feature = "acacia-audio",
    feature = "acacia-input",
    feature = "acacia-physics3d",
    feature = "acacia-rendering3d"
))]
mod core_vertical;
#[cfg(all(feature = "acacia-editor", feature = "acacia-physics3d"))]
mod editor_physics3d;
#[cfg(all(
    feature = "acacia-editor",
    feature = "acacia-rendering2d",
    feature = "acacia-rendering3d"
))]
mod editor_rendering_dimensions;
#[cfg(all(
    feature = "acacia-editor",
    any(
        feature = "acacia-rendering2d",
        feature = "acacia-physics2d",
        feature = "acacia-audio"
    )
))]
mod editor_section_enable;
#[cfg(all(feature = "acacia-editor", feature = "acacia-tweening"))]
mod editor_tweening;
#[cfg(all(feature = "import-worker-fixtures", feature = "acacia-rendering3d"))]
mod editor_ux_snapshots;
#[cfg(all(feature = "import-worker-fixtures", feature = "acacia-rendering3d"))]
mod editor_workflows;
#[cfg(all(
    unix,
    feature = "editor-shell",
    feature = "acacia-graph",
    feature = "acacia-animation2d",
    feature = "acacia-animation3d"
))]
mod graph_animation3d;
#[cfg(all(unix, feature = "acacia-editor"))]
mod inspection;
#[cfg(all(
    unix,
    feature = "acacia-editor",
    feature = "acacia-input",
    feature = "acacia-rendering3d",
    feature = "acacia-window"
))]
mod managed_play;
#[cfg(all(unix, feature = "package-parity"))]
mod package_parity;
#[cfg(all(unix, feature = "acacia-graph", feature = "import-worker-fixtures"))]
mod package_windows;
#[cfg(all(unix, feature = "package-parity"))]
mod project_frames;
#[cfg(all(
    unix,
    feature = "package-parity",
    feature = "acacia-animation3d",
    feature = "acacia-environment3d",
    feature = "acacia-rendering2d",
    feature = "acacia-rendering3d",
    feature = "acacia-water"
))]
mod render_frame;
#[cfg(all(unix, feature = "package-parity", feature = "acacia-rendering3d"))]
mod rendered_geometry;
#[cfg(all(unix, feature = "project-tests", feature = "acacia-rendering3d"))]
mod runtime_capture;
#[cfg(all(
    unix,
    feature = "package-parity",
    feature = "acacia-animation2d",
    feature = "acacia-animation3d",
    feature = "acacia-persistence",
    feature = "acacia-rendering2d",
    feature = "acacia-rendering3d",
    feature = "acacia-tilemap"
))]
mod runtime_configuration;
#[cfg(all(unix, feature = "package-parity", feature = "acacia-rendering3d"))]
mod runtime_hydration;
#[cfg(all(
    unix,
    feature = "editor-shell",
    feature = "acacia-rendering2d",
    feature = "acacia-rendering3d"
))]
mod shell_inspector;
#[cfg(all(unix, feature = "editor-shell", feature = "acacia-terrain2d"))]
mod terrain_point_overlay;
#[cfg(all(unix, feature = "editor-shell", feature = "acacia-terrain2d"))]
mod terrain_shape_tool;
#[cfg(all(unix, feature = "editor-shell", feature = "acacia-tilemap3d"))]
mod tilemap_palette;
#[cfg(all(
    unix,
    feature = "acacia-timeline",
    feature = "acacia-animation3d",
    feature = "import-worker-fixtures"
))]
mod timeline_animation3d;
#[cfg(all(
    feature = "import-worker-fixtures",
    feature = "acacia-ui",
    feature = "acacia-rendering3d"
))]
mod ui_ux_snapshots;
#[cfg(all(unix, feature = "acacia-ui", feature = "acacia-video"))]
mod ui_video_source;

#[cfg(all(unix, feature = "editor-shell"))]
#[allow(dead_code)]
#[path = "../../../acacia-editor-app/src/tests/editor_driver.rs"]
mod editor_driver;

#[cfg(all(
    unix,
    feature = "import-worker-fixtures",
    feature = "acacia-animation3d",
    any(feature = "acacia-graph", feature = "acacia-timeline")
))]
#[allow(dead_code)]
#[path = "../../../acacia-animation3d-editor/src/tests/project/retarget/transaction/fixture.rs"]
mod rig;

#[allow(dead_code)]
#[path = "../../../acacia-editor-test-support/tests/support/editor_registry.rs"]
mod editor_registry;

#[allow(dead_code)]
fn initialize_editor_registry() {
    editor_registry::install(|_registry| {
        #[cfg(all(unix, feature = "editor-shell"))]
        acacia_editor_app::register(_registry);
    });
}

/// Authored `[graphics] software_adapter` value matching `ACACIA_GPU_TEST_ADAPTER`.
#[cfg(feature = "acacia-rendering")]
#[allow(dead_code)]
pub(crate) fn manifest_software_adapter() -> &'static str {
    match acacia_gpu::test_helpers::gpu_test_adapter_policy() {
        acacia_core::SoftwareAdapterPolicy::Require => "require",
        // No authored allow exists; a test-support build replaces forbid with the env policy.
        acacia_core::SoftwareAdapterPolicy::Forbid | acacia_core::SoftwareAdapterPolicy::Allow => "forbid",
    }
}
