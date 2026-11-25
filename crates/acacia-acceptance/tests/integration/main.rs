// Each module builds only with the features it needs, so a step that turns on
// a module's packages alone compiles no other package.

// The checked-in Gherkin corpus against the scenario harness.
#[cfg(feature = "harness")]
mod feature_contract;
#[cfg(feature = "harness")]
#[path = "../steps/mod.rs"]
mod steps;

// The render compositions span render packages no single crate's package
// reaches.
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

// Render, physics, audio and input installed through the facade in one app,
// and a node of all of them saved and loaded back.
#[cfg(all(
    feature = "facade",
    feature = "acacia-audio",
    feature = "acacia-input",
    feature = "acacia-physics3d",
    feature = "acacia-rendering3d"
))]
mod core_vertical;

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
mod graph_animation3d;
#[cfg(all(feature = "acacia-graph", feature = "acacia-audio"))]
mod graph_audio;
#[cfg(all(feature = "harness", feature = "acacia-import-aseprite"))]
mod import_aseprite_catalog;
#[cfg(all(feature = "harness", feature = "acacia-rendering3d"))]
mod import_baked_lighting;
#[cfg(all(
    feature = "harness",
    feature = "acacia-graph",
    feature = "acacia-rendering"
))]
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
#[cfg(all(
    feature = "harness",
    feature = "acacia-animation2d",
    feature = "acacia-animation3d"
))]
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
#[cfg(all(feature = "acacia-navigation2d", feature = "acacia-navigation3d"))]
mod navigation_dimensions;
#[cfg(all(feature = "acacia-terrain2d", feature = "acacia-physics2d"))]
mod terrain2d_physics2d;
#[cfg(all(feature = "acacia-tilemap3d", feature = "acacia-physics3d"))]
mod tilemap3d_physics3d;
#[cfg(all(feature = "acacia-tilemap", feature = "acacia-physics2d"))]
mod tilemap_physics2d;
#[cfg(all(feature = "acacia-water", feature = "acacia-physics3d"))]
mod water_physics3d;
