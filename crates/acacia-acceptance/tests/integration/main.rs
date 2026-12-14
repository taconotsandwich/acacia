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

// The render compositions span render packages no single crate's package
// reaches.
#[cfg(feature = "acacia-rendering")]
#[path = "../../../acacia-shader-test-support/src/fixtures/capture_outputs.rs"]
mod capture_outputs;
#[cfg(feature = "acacia-rendering3d")]
#[path = "../../../acacia-shader-test-support/src/fixtures/lighting.rs"]
mod lighting;
#[cfg(feature = "acacia-rendering")]
mod package_shaders;
#[cfg(feature = "acacia-rendering")]
mod shader_library;
#[cfg(any(feature = "acacia-rendering3d", feature = "acacia-tilemap"))]
mod shader_scenes;
#[cfg(feature = "acacia-rendering")]
mod shader_selection;
#[cfg(feature = "acacia-rendering3d")]
#[path = "../../../acacia-shader-test-support/src/fixtures/uniform_sky.rs"]
mod uniform_sky;

#[cfg(all(
    feature = "acacia-rendering2d",
    feature = "acacia-rendering3d",
    feature = "acacia-ui"
))]
mod authored_merge;
#[cfg(all(feature = "acacia-rendering2d", feature = "acacia-post"))]
mod post_2d_chain;
#[cfg(all(feature = "acacia-rendering3d", feature = "acacia-ui"))]
mod post_3d_chain;

// The scripting FFI readback contracts span the required scripting core and
// the rendering package FFI.
#[cfg(all(feature = "acacia-compute", feature = "acacia-rendering"))]
mod scripting_ffi_readback;

#[cfg(all(
    feature = "acacia-tweening",
    feature = "acacia-rendering2d",
    feature = "acacia-rendering3d"
))]
mod tween_camera_targets;

// Each module below spans two packages.
#[cfg(all(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
mod particle_dimensions;

#[cfg(all(unix, feature = "project-tests"))]
mod runtime_editor_capture;
#[cfg(all(unix, feature = "package-parity"))]
mod runtime_present;
#[cfg(all(unix, feature = "acacia-editor", feature = "acacia-video"))]
mod video_presentation;

#[cfg(all(
    feature = "world-view-tests",
    feature = "acacia-rendering",
    feature = "acacia-rendering3d"
))]
mod world_view_rendering_rendering3d;

#[cfg(all(
    feature = "world-view-environment3d-tests",
    feature = "acacia-rendering",
    feature = "acacia-environment3d"
))]
mod world_view_rendering_environment3d;

#[cfg(all(
    feature = "world-view-post-tests",
    feature = "acacia-rendering",
    feature = "acacia-post"
))]
mod world_view_rendering_post;

#[cfg(all(
    feature = "world-view-tests",
    feature = "acacia-tweening",
    feature = "acacia-rendering3d"
))]
mod world_view_tweening_rendering3d;

#[path = "../../../acacia-editor-test-support/tests/support/editor_registry.rs"]
mod editor_registry;

fn initialize_editor_registry() {
    editor_registry::install(|_registry| {
        #[cfg(all(unix, feature = "world-view-tests", not(feature = "acacia-rendering3d")))]
        acacia_rendering3d_editor::register(_registry);
    });
}
