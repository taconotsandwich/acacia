//! Integration test harness for cross-package editor, play, inspection, and
//! rendering suites.

#[cfg(all(
    unix,
    feature = "acacia-editor",
    feature = "acacia-audio",
    any(feature = "acacia-input", feature = "acacia-rendering")
))]
mod audio_play;
#[cfg(all(unix, feature = "acacia-behavior", feature = "acacia-graph"))]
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
    feature = "import-worker-fixtures",
    feature = "acacia-ui",
    feature = "acacia-rendering3d"
))]
mod ui_ux_snapshots;

#[allow(dead_code)]
#[path = "../../../acacia-editor-test-support/tests/support/editor_registry.rs"]
mod editor_registry;

#[allow(dead_code)]
fn initialize_editor_registry() {
    editor_registry::install(|_| {});
}
