#[cfg(all(unix, feature = "acacia-editor", feature = "acacia-rendering"))]
use acacia_rendering_editor as _;
#[cfg(all(unix, feature = "acacia-editor", feature = "acacia-rendering2d"))]
use acacia_rendering2d_editor as _;
// The 3D renderer's editor registers the 3D view of the World View and the
// renderer every World View frame draws with.
#[cfg(feature = "world-view-tests")]
use acacia_rendering3d_editor as _;

// Each module builds only with the features it needs, so a step that turns on
// a module's packages alone compiles no other package.

// The shader corpus spans every rendering package's shaders.
#[cfg(feature = "acacia-rendering")]
mod package_shaders;
#[cfg(feature = "acacia-rendering")]
mod shader_library;
#[cfg(feature = "acacia-rendering")]
mod shader_selection;

#[path = "../../../acacia-editor-test-support/tests/support/editor_registry.rs"]
mod editor_registry;

fn initialize_editor_registry() {
    editor_registry::install(|_registry| {
        #[cfg(all(unix, feature = "world-view-tests", not(feature = "acacia-rendering3d")))]
        acacia_rendering3d_editor::register(_registry);
    });
}
