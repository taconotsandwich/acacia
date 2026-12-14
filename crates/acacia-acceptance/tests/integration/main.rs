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

// The route registry with the package routes the editor app links.
#[cfg(all(
    unix,
    feature = "acacia-graph",
    feature = "acacia-animation3d",
    feature = "acacia-terrain2d",
    feature = "acacia-tilemap3d",
    any(feature = "acacia-navigation2d", feature = "acacia-navigation3d")
))]
mod route_registry;

// The checked-in Gherkin corpus against the scenario harness.
#[cfg(feature = "harness")]
mod feature_contract;
#[cfg(feature = "harness")]
#[path = "../steps/mod.rs"]
mod steps;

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
#[cfg(all(feature = "acacia-animation3d", feature = "acacia-physics3d"))]
mod animation_physics3d;
#[cfg(all(feature = "acacia-graph", feature = "acacia-animation3d"))]
mod graph_animation3d_import;
#[cfg(all(feature = "acacia-graph", feature = "acacia-audio"))]
mod graph_audio;
#[cfg(all(feature = "harness", feature = "acacia-rendering3d"))]
mod import_baked_lighting;
#[cfg(all(feature = "harness", feature = "acacia-graph", feature = "acacia-rendering"))]
mod import_graph_pipeline;
#[cfg(all(feature = "harness", feature = "acacia-rendering"))]
mod import_image_algorithm;
#[cfg(all(
    feature = "harness",
    any(
        feature = "acacia-import-obj",
        all(feature = "acacia-import-gltf", feature = "acacia-animation3d")
    )
))]
mod import_model_dirty_tracking;
#[cfg(all(
    feature = "harness",
    feature = "acacia-import-gltf",
    feature = "acacia-import-fbx",
    feature = "acacia-animation3d"
))]
mod import_model_parity;
#[cfg(all(feature = "harness", feature = "acacia-animation2d", feature = "acacia-animation3d"))]
mod import_sprite;
#[cfg(all(feature = "harness", feature = "acacia-rendering2d"))]
mod import_sprite_sheet;
#[cfg(feature = "harness")]
mod import_support;
#[cfg(all(feature = "harness", feature = "acacia-terrain3d"))]
mod import_terrain;
#[cfg(all(feature = "harness", feature = "acacia-ui"))]
mod import_ui_copy_assets;
#[cfg(all(feature = "harness", feature = "acacia-ui"))]
mod import_ui_documents;
#[cfg(all(unix, feature = "harness", feature = "acacia-video"))]
mod import_video_supervisor;
#[cfg(all(
    feature = "acacia-navigation2d",
    feature = "acacia-physics2d",
    feature = "acacia-tilemap"
))]
mod navigation2d_physics2d;
#[cfg(all(feature = "acacia-navigation2d", feature = "acacia-navigation3d"))]
mod navigation_dimensions;
#[cfg(all(feature = "acacia-terrain2d", feature = "acacia-physics2d"))]
mod terrain2d_physics2d;
#[cfg(all(feature = "acacia-tilemap3d", feature = "acacia-physics3d"))]
mod tilemap3d_physics3d;
#[cfg(all(feature = "acacia-tilemap", feature = "acacia-navigation2d"))]
mod tilemap_navigation;
#[cfg(all(feature = "acacia-tilemap", feature = "acacia-physics2d"))]
mod tilemap_physics2d;
#[cfg(all(feature = "acacia-rendering2d", feature = "acacia-rendering3d"))]
#[cfg(feature = "world-view-rendering2d-tests")]
mod world_view_rendering_dimensions;
// The timeline editor beside materials.
#[cfg(all(
    unix,
    feature = "acacia-editor",
    feature = "acacia-timeline",
    feature = "acacia-rendering"
))]
mod timeline_rendering;
#[cfg(all(feature = "acacia-water", feature = "acacia-physics3d"))]
mod water_physics3d;

// A file written while Play runs reaches the game through a live editor host:
// the game's canvas shows the UI package's document, which the World View
// tests' UI fixtures read back.
#[cfg(all(
    unix,
    feature = "import-worker-fixtures",
    feature = "world-view-tests",
    feature = "acacia-ui"
))]
mod editor_ui_play_imports;

#[cfg(all(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
mod particle_dimensions;

#[cfg(all(unix, feature = "project-tests"))]
mod runtime_editor_capture;
#[cfg(all(unix, feature = "package-parity"))]
mod runtime_present;
#[cfg(all(unix, feature = "package-parity"))]
mod runtime_ui;
#[cfg(all(unix, feature = "acacia-editor", feature = "acacia-video"))]
mod video_presentation;

#[cfg(all(feature = "acacia-ui", feature = "acacia-video"))]
mod ui_video_source;

#[cfg(all(
    feature = "world-view-tests",
    feature = "acacia-rendering",
    feature = "acacia-rendering3d"
))]
mod world_view_rendering_rendering3d;

#[cfg(all(
    feature = "world-view-rendering2d-tests",
    feature = "acacia-rendering2d",
    feature = "acacia-ui"
))]
mod world_view_rendering2d_ui;

#[cfg(all(
    feature = "world-view-tilemap-tests",
    feature = "acacia-tilemap",
    feature = "acacia-rendering3d"
))]
mod world_view_tilemap_rendering3d;

#[cfg(all(
    feature = "world-view-rendering2d-tests",
    feature = "acacia-rendering",
    feature = "acacia-rendering2d"
))]
mod world_view_rendering_rendering2d;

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

#[cfg(all(feature = "world-view-tests", feature = "acacia-rendering", feature = "acacia-ui"))]
mod world_view_rendering_ui;

#[cfg(all(feature = "world-view-tests", feature = "acacia-rendering3d", feature = "acacia-ui"))]
mod world_view_rendering3d_ui;

#[cfg(all(
    feature = "world-view-navigation3d-tests",
    feature = "acacia-rendering",
    feature = "acacia-navigation3d"
))]
mod world_view_rendering_navigation3d;

#[cfg(all(
    feature = "world-view-rendering2d-tests",
    feature = "world-view-environment3d-tests",
    feature = "acacia-rendering2d",
    feature = "acacia-environment3d"
))]
mod world_view_rendering2d_environment3d;

#[cfg(all(
    feature = "world-view-rendering2d-tests",
    feature = "world-view-post-tests",
    feature = "acacia-rendering2d",
    feature = "acacia-post"
))]
mod world_view_rendering2d_post;

#[cfg(all(
    feature = "world-view-terrain2d-tests",
    feature = "acacia-rendering",
    feature = "acacia-terrain2d"
))]
mod world_view_rendering_terrain2d;

#[cfg(all(
    feature = "world-view-tilemap-tests",
    feature = "acacia-rendering",
    feature = "acacia-tilemap"
))]
mod world_view_rendering_tilemap;

#[cfg(all(
    feature = "world-view-tilemap3d-tests",
    feature = "acacia-rendering",
    feature = "acacia-tilemap3d"
))]
mod world_view_rendering_tilemap3d;

#[cfg(all(
    feature = "world-view-animation3d-tests",
    feature = "acacia-rendering3d",
    feature = "acacia-animation3d"
))]
mod world_view_rendering3d_animation3d;

#[cfg(all(
    feature = "world-view-tests",
    feature = "acacia-editor",
    feature = "acacia-rendering3d"
))]
mod world_view_editor_rendering3d;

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
