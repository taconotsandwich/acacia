#[cfg(all(unix, feature = "acacia-editor", feature = "acacia-rendering"))]
use acacia_rendering_editor as _;
#[cfg(all(unix, feature = "acacia-editor", feature = "acacia-rendering2d"))]
use acacia_rendering2d_editor as _;
// The 3D renderer's editor registers the 3D view of the World View and the
// renderer every World View frame draws with.
#[cfg(any(
    feature = "world-view-tests",
    feature = "shell-overlays",
    all(feature = "shell-panels", feature = "acacia-rendering3d")
))]
use acacia_rendering3d_editor as _;

// Each module builds only with the features it needs, so a step that turns on
// a module's packages alone compiles no other package.

// The inspection providers the package editors link; acceptance depends on
// the package editors on unix only.
#[cfg(all(unix, feature = "acacia-editor"))]
mod inspection;

// Play against a packaged player, across every package this build links.
#[cfg(all(unix, feature = "package-parity"))]
mod package_parity;

// The runtime's offscreen frames of the geometry the 3D package's editor
// hydrates or stands in for.
#[cfg(all(unix, feature = "package-parity", feature = "acacia-rendering3d"))]
mod rendered_geometry;

#[cfg(all(unix, feature = "package-parity", feature = "acacia-rendering3d"))]
mod runtime_hydration;

// The package editors driven through a live editor host, with the import
// worker fixture its project loads use.
#[cfg(all(unix, feature = "acacia-graph", feature = "import-worker-fixtures"))]
mod package_windows;

// The generated glTF rig the animation inspector and the timeline previews
// import.
#[cfg(all(
    unix,
    feature = "acacia-animation3d",
    feature = "import-worker-fixtures",
    any(feature = "acacia-graph", feature = "acacia-timeline")
))]
#[path = "../../../acacia-animation3d-editor/src/tests/project/retarget/transaction/fixture.rs"]
mod rig;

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

// C# scripts in an in-process Play session of a 3D project, reading the
// input the editor sends through the input and window package editors.
#[cfg(all(
    unix,
    feature = "acacia-editor",
    feature = "acacia-input",
    feature = "acacia-rendering3d",
    feature = "acacia-window"
))]
mod managed_play;

#[cfg(all(
    feature = "acacia-tweening",
    feature = "acacia-rendering2d",
    feature = "acacia-rendering3d"
))]
mod tween_camera_targets;

// Each module below spans two packages.
#[cfg(all(feature = "acacia-rendering2d", feature = "acacia-rendering3d"))]
#[cfg(feature = "world-view-rendering2d-tests")]
mod world_view_rendering_dimensions;

#[cfg(all(
    feature = "acacia-editor",
    feature = "acacia-animation2d",
    feature = "acacia-animation3d",
    feature = "acacia-audio"
))]
mod animation2d_audio;
// The Animation panel's 3D previews in the editor shell, which the 3D renderer
// draws: a skeletal clip's pose, and an inverse kinematics target dragged in
// the asset preview.
#[cfg(all(unix, feature = "shell-panels", feature = "acacia-rendering3d"))]
mod animation3d_rendering3d;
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
// Audio in Play beside input, and beside the Game View it presents into. The
// audio editor is a dependency on unix only.
#[cfg(all(
    unix,
    feature = "acacia-editor",
    feature = "acacia-audio",
    any(feature = "acacia-input", feature = "acacia-rendering")
))]
mod audio_play;
// The Graph panel authoring 3D animation graphs in the editor shell, through a
// live editor host, with the Animation panel that previews them.
#[cfg(all(unix, feature = "shell-panels"))]
mod graph_animation3d;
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
// The package editors' overlays in the editor shell, through a live editor host
// and the managed editor, and the editor driver the shell's own tests use. The
// overlay tests share it, and with it their turn at the one managed editor
// session; the package panels' tests use it too. The shell and the package
// editors are dependencies on unix only.
#[cfg(all(unix, any(feature = "shell-overlays", feature = "shell-panels")))]
#[allow(dead_code)]
#[path = "../../../acacia-editor-app/src/tests/editor_driver.rs"]
mod editor_driver;
// The shell's frontend, which presents the overlays' managed UI.
#[cfg(all(unix, feature = "shell-overlays"))]
extern crate acacia_editor_app;
// The shell's inspector over the packages' components, which the frontend
// presents too: the component picker's list, long with them, and the 2D
// renderer's fieldless Y Sort.
#[cfg(all(unix, feature = "shell-overlays", feature = "acacia-rendering2d"))]
mod shell_inspector;
#[cfg(all(unix, feature = "shell-overlays"))]
mod terrain_point_overlay;
#[cfg(all(unix, feature = "shell-overlays"))]
mod terrain_shape_tool;
#[cfg(all(feature = "acacia-tilemap3d", feature = "acacia-physics3d"))]
mod tilemap3d_physics3d;
#[cfg(all(feature = "acacia-tilemap", feature = "acacia-navigation2d"))]
mod tilemap_navigation;
#[cfg(all(unix, feature = "shell-overlays"))]
mod tilemap_palette;
#[cfg(all(feature = "acacia-tilemap", feature = "acacia-physics2d"))]
mod tilemap_physics2d;
// The timeline editor beside 3D clips and montages, and beside materials.
#[cfg(all(
    unix,
    feature = "acacia-timeline",
    feature = "acacia-animation3d",
    feature = "import-worker-fixtures"
))]
mod timeline_animation3d;
#[cfg(all(
    unix,
    feature = "acacia-editor",
    feature = "acacia-timeline",
    feature = "acacia-rendering"
))]
mod timeline_rendering;
#[cfg(all(feature = "acacia-water", feature = "acacia-physics3d"))]
mod water_physics3d;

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

// The editor's UX contract snapshots and its workflows open projects from the
// default 3D template, whose camera and light come from the 3D rendering
// package.
#[cfg(all(feature = "import-worker-fixtures", feature = "acacia-rendering3d"))]
mod editor_ux_snapshots;

#[cfg(all(feature = "import-worker-fixtures", feature = "acacia-rendering3d"))]
mod editor_workflows;

#[cfg(all(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
mod particle_dimensions;

#[cfg(all(feature = "acacia-ui", feature = "acacia-particles2d"))]
mod ui_particles;

#[cfg(all(unix, feature = "acacia-behavior", feature = "acacia-graph"))]
pub mod behavior_authored;

#[cfg(all(unix, feature = "package-parity"))]
mod project_frames;
#[cfg(all(unix, feature = "package-parity"))]
mod render_frame;
#[cfg(all(unix, feature = "project-tests"))]
mod runtime_capture;
#[cfg(all(unix, feature = "package-parity"))]
mod runtime_configuration;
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
    feature = "import-worker-fixtures",
    feature = "acacia-ui",
    feature = "acacia-rendering3d"
))]
mod ui_ux_snapshots;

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

#[path = "../support/editor_registry.rs"]
mod editor_registry;

fn initialize_editor_registry() {
    editor_registry::install();
}
