//! Headless engine-path proof for the editor viewport.
//!
//! Builds a `ViewportRenderer` (no window), loads a world, drives the editor
//! camera, and asserts the offscreen FrameTarget readback reflects it: an empty
//! renderer draws the editor grid, missing mesh references stay unresolved, the
//! editor camera still drives the frame, and resizing changes the readback
//! dimensions. Lives in the shell crate (which depends on the render stack) and
//! shares `src/viewport.rs` via `#[path]`. Skips when no GPU adapter is
//! available.

// The binary drives the full camera (pan/look/fly/frame via input callbacks);
// this test only exercises orbit/zoom, so allow the rest to read as unused here.
#[allow(dead_code)]
#[path = "../src/viewport_world.rs"]
mod viewport_world;

#[allow(dead_code)]
#[path = "../src/viewport_contract.rs"]
mod viewport_contract;

#[allow(dead_code)]
#[path = "../src/viewport.rs"]
mod viewport;

use acacia_node::NodeFile;
use std::time::Duration;
use viewport::ViewportRenderer;

const WIDTH: u32 = 320;
const HEIGHT: u32 = 240;

// A camera plus a box whose mesh/material do not exist on disk. The renderer must
// not replace this with fake geometry; it should remain an unresolved renderable.
const CUBE_SCENE: &str = r#"[node_file]
id = "00000000-0000-0000-0000-0000000000ab"
name = "CubeTest"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000d0"
name = "World"
order = 0
dimension = "3d"

[[node]]
id = "00000000-0000-0000-0000-0000000000d1"
name = "Camera"
order = 0
parent = "00000000-0000-0000-0000-0000000000d0"
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 3.0]

[node.components.Camera3D]
ClearMode = "SolidColor"
ClearColorR = 0.04
ClearColorG = 0.04
ClearColorB = 0.08
ClearColorA = 1.0

[[node]]
id = "00000000-0000-0000-0000-0000000000d2"
name = "Box"
order = 1
parent = "00000000-0000-0000-0000-0000000000d0"
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]

[node.components.MeshFilter3D]
Mesh = "00000000-0000-0000-0000-0000000000f0"

[node.components.MeshRenderer3D]
Material = "00000000-0000-0000-0000-0000000000f1"
Enabled = true
"#;

fn cube_world() -> NodeFile {
    toml::from_str(CUBE_SCENE).expect("parse cube world")
}

// A world with only a root node and no renderable geometry. Reloading this over
// the cube world must leave just the editor camera's flat clear.
const EMPTY_SCENE: &str = r#"[node_file]
id = "00000000-0000-0000-0000-0000000000ac"
name = "EmptyTest"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000e0"
name = "World"
order = 0
dimension = "general"
"#;

fn empty_world() -> NodeFile {
    toml::from_str(EMPTY_SCENE).expect("parse empty world")
}

const UI_DOCUMENT_ID: &str = "11111111-1111-4111-8111-111111111111";

const UI_SCENE: &str = r#"[node_file]
id = "00000000-0000-0000-0000-0000000000ad"
name = "UiOverlayTest"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000f2"
name = "HUD Canvas"
order = 0
dimension = "general"

[node.components.UICanvas]
Document = "11111111-1111-4111-8111-111111111111"
RenderMode = "ScreenSpaceOverlay"
ScaleMode = "ConstantPixelSize"
TargetWindow = 0
SortOrder = 0
ReferenceResolution = [960.0, 540.0]
ScreenMatchMode = "MatchWidthOrHeight"
MatchWidthOrHeight = 0.5
PixelsPerUnit = 100.0
WorldSize = [1.0, 1.0]
DepthTest = true
FaceCamera = false
"#;

fn ui_world() -> NodeFile {
    toml::from_str(UI_SCENE).expect("parse UI world")
}

const CAMERA_UI_SCENE: &str = r#"[node_file]
id = "00000000-0000-0000-0000-0000000000af"
name = "CameraUiTest"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000c1"
name = "UI Camera"
order = 0
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

[node.components.Camera2D]
Enabled = true
BackgroundR = 0.0
BackgroundG = 0.0
BackgroundB = 0.0
BackgroundA = 1.0
Zoom = 1.0
Priority = 0

[[node]]
id = "00000000-0000-0000-0000-0000000000c2"
name = "HUD Camera Canvas"
order = 1
dimension = "general"

[node.components.UICanvas]
Document = "11111111-1111-4111-8111-111111111111"
RenderMode = "ScreenSpaceCamera"
ScaleMode = "ScaleWithScreenSize"
TargetWindow = 0
SortOrder = 0
ReferenceResolution = [960.0, 540.0]
ScreenMatchMode = "MatchWidthOrHeight"
MatchWidthOrHeight = 0.5
PixelsPerUnit = 100.0
WorldSize = [1.0, 1.0]
DepthTest = false
FaceCamera = false
TargetCamera = "00000000-0000-0000-0000-0000000000c1"
"#;

fn camera_ui_world() -> NodeFile {
    toml::from_str(CAMERA_UI_SCENE).expect("parse camera UI world")
}

const WORLD_UI_SCENE: &str = r#"[node_file]
id = "00000000-0000-0000-0000-0000000000ae"
name = "WorldUiTest"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000f3"
name = "HUD Placement"
order = 0
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

[[node]]
id = "00000000-0000-0000-0000-0000000000f4"
name = "HUD World Canvas"
order = 1
dimension = "general"

[node.components.UICanvas]
Document = "11111111-1111-4111-8111-111111111111"
RenderMode = "WorldSpace"
ScaleMode = "ConstantPixelSize"
TargetWindow = 0
SortOrder = 0
ReferenceResolution = [960.0, 540.0]
ScreenMatchMode = "MatchWidthOrHeight"
MatchWidthOrHeight = 0.5
PixelsPerUnit = 100.0
WorldSize = [2.0, 1.0]
DepthTest = false
FaceCamera = false
WorldPlacement = "00000000-0000-0000-0000-0000000000f3"
"#;

fn world_ui_world() -> NodeFile {
    toml::from_str(WORLD_UI_SCENE).expect("parse world UI world")
}

/// Whether any pixel's RGB differs from the first pixel's, i.e. the frame is more
/// than a flat clear color (geometry actually rasterized).
fn non_blank(bytes: &[u8]) -> bool {
    let first = &bytes[0..3];
    bytes.chunks_exact(4).any(|px| &px[0..3] != first)
}

fn has_red_ui_pixel(bytes: &[u8]) -> bool {
    bytes
        .chunks_exact(4)
        .any(|px| px[0] > 180 && px[1] < 80 && px[2] < 80 && px[3] == 255)
}

fn render_ready(renderer: &mut ViewportRenderer) -> Vec<u8> {
    let mut latest = Vec::new();
    for _ in 0..8 {
        let fallback = renderer.render();
        latest = renderer
            .wait_for_pending_readback(Duration::from_secs(1))
            .unwrap_or(fallback);
        if non_blank(&latest) {
            break;
        }
    }
    latest
}

fn write_ui_fixture(project: &std::path::Path) -> std::path::PathBuf {
    let ui_dir = project.join("assets/ui");
    std::fs::create_dir_all(&ui_dir).expect("create UI dir");
    let hud_html = r##"
        <html>
          <head>
            <style>
              #hud-panel {
                width: 96px;
                height: 48px;
                margin: 16px;
                background-color: #ff0000;
              }
            </style>
          </head>
          <body>
            <panel id="hud-panel"></panel>
          </body>
        </html>
        "##;
    std::fs::write(ui_dir.join("hud.html"), hud_html).expect("write UI document");
    std::fs::write(
        project.join("assets.registry"),
        format!(
            r#"schema = 1

[[assets]]
id = "{UI_DOCUMENT_ID}"
path = "assets/ui/hud.html"
key = "project://assets/ui/hud.html"
type_name = "UIDocument"
"#
        ),
    )
    .expect("write registry");
    // The viewport hydrates UI documents from the project import cache (not the
    // raw source), so author the imported artifact the renderer reads back and
    // return the exact-target import directory the test points the viewport at.
    author_ui_import_cache(project, UI_DOCUMENT_ID, hud_html)
}

// Author the imported UI-document artifact the viewport reads from the project
// import cache: the exact output bytes under the default target profile plus the
// manifest entry that validates and locates them. Returns the exact-target import
// directory (`cache_root/<profile>`) for `set_mesh_cache_dir`.
fn author_ui_import_cache(
    project_root: &std::path::Path,
    asset_id: &str,
    html: &str,
) -> std::path::PathBuf {
    use acacia_asset::{ImportManifest, ImportRecord, ImportTarget, ManifestOutput};
    let cache_root = acacia_asset::project_import_cache_dir(project_root);
    let profile = ImportTarget::default().cache_key();
    let profile_dir = cache_root.join(&profile);
    std::fs::create_dir_all(&profile_dir).expect("create import profile dir");
    let output_path = profile_dir.join(format!("{asset_id}.uidoc"));
    std::fs::write(&output_path, html.as_bytes()).expect("write imported UI document");
    let mut manifest = ImportManifest::new();
    manifest
        .upsert(ImportRecord {
            source_path: "assets/ui/hud.html".to_string(),
            profile_name: profile,
            importer_id: "test.viewport_render".to_string(),
            algorithm_version: "1".to_string(),
            input_fingerprint: format!("input-{asset_id}"),
            fingerprint_inputs: Vec::new(),
            dependency_snapshots: Vec::new(),
            outputs: vec![ManifestOutput {
                asset_id: asset_id.parse().expect("valid asset id"),
                subasset: None,
                type_name: "UIDocument".to_string(),
                output_path: output_path.to_string_lossy().to_string(),
                output_hash: acacia_asset::hash_file(&output_path).expect("hash output"),
                dependencies: Vec::new(),
            }],
        })
        .expect("record import output");
    std::fs::write(
        cache_root.join("import.manifest"),
        manifest.to_toml().expect("manifest toml"),
    )
    .expect("write import manifest");
    profile_dir
}

#[test]
fn editor_viewport_renders_screen_space_overlay_pixels() {
    let mut renderer = ViewportRenderer::new(WIDTH, HEIGHT);
    if !renderer.gpu_ready() {
        eprintln!("skipping editor UI overlay render test: no GPU adapter available");
        return;
    }

    let project = tempfile::tempdir().expect("create temp project");
    let cache_dir = write_ui_fixture(project.path());

    renderer.set_project_root(project.path().to_path_buf());
    renderer.set_mesh_cache_dir(cache_dir);
    renderer.set_world(&ui_world()).expect("load UI world");

    let bytes = render_ready(&mut renderer);
    let (canvases, cached_documents, loaded_documents, mounted, entries, batches, rects) =
        renderer.ui_overlay_debug_counts();
    assert!(
        has_red_ui_pixel(&bytes),
        "World View must render authored screen-space UI; canvases={canvases}, cached_documents={cached_documents}, loaded_documents={loaded_documents}, mounted={mounted}, entries={entries}, batches={batches}, rects={rects}"
    );
}

#[test]
fn editor_viewport_renders_screen_space_camera_pixels_in_2d_authoring_view() {
    let mut renderer = ViewportRenderer::new(WIDTH, HEIGHT);
    if !renderer.gpu_ready() {
        eprintln!("skipping editor screen-space camera UI render test: no GPU adapter available");
        return;
    }

    let project = tempfile::tempdir().expect("create temp project");
    let cache_dir = write_ui_fixture(project.path());

    renderer.set_project_root(project.path().to_path_buf());
    renderer.set_mesh_cache_dir(cache_dir);
    renderer
        .set_world(&camera_ui_world())
        .expect("load screen-space camera UI world");

    let bytes = render_ready(&mut renderer);
    let (canvases, cached_documents, loaded_documents, mounted, entries, batches, rects) =
        renderer.ui_screen_camera_debug_counts();
    assert!(
        has_red_ui_pixel(&bytes),
        "World View must render 2D ScreenSpaceCamera UI through the editor authoring preview; canvases={canvases}, cached_documents={cached_documents}, loaded_documents={loaded_documents}, mounted={mounted}, entries={entries}, batches={batches}, rects={rects}"
    );
}

#[test]
fn editor_viewport_renders_world_space_ui_pixels() {
    let mut renderer = ViewportRenderer::new(WIDTH, HEIGHT);
    if !renderer.gpu_ready() {
        eprintln!("skipping editor world-space UI render test: no GPU adapter available");
        return;
    }

    let project = tempfile::tempdir().expect("create temp project");
    let cache_dir = write_ui_fixture(project.path());

    renderer.set_project_root(project.path().to_path_buf());
    renderer.set_mesh_cache_dir(cache_dir);
    renderer
        .set_world(&world_ui_world())
        .expect("load world-space UI world");

    let bytes = render_ready(&mut renderer);
    let (canvases, cached_documents, loaded_documents, mounted, entries, batches, rects) =
        renderer.ui_world_space_debug_counts();
    assert!(
        has_red_ui_pixel(&bytes),
        "World View must render authored world-space UI through WorldPlacement; canvases={canvases}, cached_documents={cached_documents}, loaded_documents={loaded_documents}, mounted={mounted}, entries={entries}, batches={batches}, rects={rects}"
    );
}

#[test]
fn empty_world_renders_clear_plus_ground_grid() {
    let mut renderer = ViewportRenderer::new(WIDTH, HEIGHT);
    if !renderer.gpu_ready() {
        eprintln!("skipping viewport clear test: no GPU adapter available");
        return;
    }

    let bytes = render_ready(&mut renderer);

    assert_eq!(
        bytes.len(),
        (WIDTH * HEIGHT * 4) as usize,
        "readback must be tightly packed width*height*4"
    );
    // Even with no world, the editor camera clears the frame and the persistent
    // ground grid rasterizes over it: the frame is opaque and non-blank.
    assert!(
        bytes.iter().any(|&b| b != 0),
        "frame must not be all-zero (the editor camera clear should have written content)"
    );
    for (i, px) in bytes.chunks_exact(4).enumerate() {
        assert_eq!(px[3], 255, "pixel {i} alpha must be 255, got {}", px[3]);
    }
    assert!(
        non_blank(&bytes),
        "the ground grid should make the empty-world frame non-uniform"
    );
}

#[test]
fn missing_mesh_world_does_not_fake_geometry() {
    let mut renderer = ViewportRenderer::new(WIDTH, HEIGHT);
    if !renderer.gpu_ready() {
        eprintln!("skipping viewport missing-mesh test: no GPU adapter available");
        return;
    }

    renderer.set_world(&cube_world()).expect("load cube world");
    let bytes = render_ready(&mut renderer);

    assert_eq!(bytes.len(), (WIDTH * HEIGHT * 4) as usize);
    assert_eq!(
        renderer.loaded_world_mesh_count(),
        0,
        "missing mesh references must not be replaced with editor geometry"
    );
    assert!(
        non_blank(&bytes),
        "the editor grid should still render even when project geometry is missing"
    );
}

#[test]
fn camera_move_changes_frame() {
    let mut renderer = ViewportRenderer::new(WIDTH, HEIGHT);
    if !renderer.gpu_ready() {
        eprintln!("skipping viewport camera test: no GPU adapter available");
        return;
    }

    renderer.set_world(&cube_world()).expect("load cube world");
    let before = render_ready(&mut renderer);

    // Orbit and zoom the editor camera, then re-render: the editor grid should
    // land on different pixels.
    renderer.camera().orbit(160.0, 70.0);
    renderer.camera().zoom(120.0);
    let after = render_ready(&mut renderer);

    assert!(
        before != after,
        "moving the editor camera should change the rendered frame"
    );
}

#[test]
fn reload_world_replaces_geometry() {
    let mut renderer = ViewportRenderer::new(WIDTH, HEIGHT);
    if !renderer.gpu_ready() {
        eprintln!("skipping viewport reload test: no GPU adapter available");
        return;
    }

    renderer.set_world(&cube_world()).expect("load cube world");
    let _ = render_ready(&mut renderer);
    assert_eq!(renderer.loaded_world_mesh_count(), 0);

    // Reload an empty world: the unresolved renderable entities must be despawned.
    // The frame still shows the persistent ground grid; the entity count proves
    // the reflect loop replaces, never stacks on, the prior world.
    renderer.reload_world(&empty_world()).expect("reload empty");
    assert_eq!(renderer.world_entity_count(), 1);
}

#[test]
fn reload_world_does_not_accumulate_entities() {
    // GPU-independent: entity tracking happens regardless of an adapter.
    let mut renderer = ViewportRenderer::new(WIDTH, HEIGHT);
    renderer.set_world(&cube_world()).expect("load cube world");
    let first = renderer.world_entity_count();
    assert!(first > 0, "cube world should spawn entities");

    for _ in 0..5 {
        renderer
            .reload_world(&cube_world())
            .expect("reload cube world");
    }
    assert_eq!(
        renderer.world_entity_count(),
        first,
        "reloading the same world must clear the prior load, not accumulate entities"
    );
}

#[test]
fn reload_world_preserves_editor_camera() {
    let mut renderer = ViewportRenderer::new(WIDTH, HEIGHT);
    if !renderer.gpu_ready() {
        eprintln!("skipping viewport reload-camera test: no GPU adapter available");
        return;
    }

    renderer.set_world(&cube_world()).expect("load cube world");
    renderer
        .reload_world(&cube_world())
        .expect("reload cube world");

    // The editor camera survived the reload: moving it still changes the grid
    // frame even without fake project geometry.
    let before = render_ready(&mut renderer);
    assert!(
        non_blank(&before),
        "the editor grid should still render through the editor camera after a reload"
    );
    renderer.camera().orbit(160.0, 70.0);
    let after = render_ready(&mut renderer);
    assert!(
        before != after,
        "the editor camera should still drive the view after a reload"
    );
}

#[test]
fn play_snapshot_overlay_preserves_geometry() {
    use acacia_editor::play::PlayModeBackend;
    use acacia_editor::session::overlay_live_transforms;
    use acacia_editor_runtime::RuntimePlayBackend;

    // Run the real play runtime, snapshot its live world (the physics tier drops
    // render components, so the snapshot has no meshes), then overlay those live
    // transforms onto the authored world. The authored render components must
    // remain in the base node file; the overlay must only patch live transforms.
    let mut backend = RuntimePlayBackend::new();
    backend
        .enter(&cube_world(), std::path::Path::new("."))
        .expect("enter play");
    backend.step(5).expect("step play");
    let live = backend.snapshot().expect("snapshot play world");

    let mut base = cube_world();
    overlay_live_transforms(&mut base, &live);

    let box_node = base
        .nodes
        .iter()
        .find(|node| node.name == "Box")
        .expect("box node remains authored");
    assert!(
        box_node.components.contains_key("MeshFilter3D"),
        "overlay must preserve the authored mesh component"
    );
    assert!(
        box_node.components.contains_key("MeshRenderer3D"),
        "overlay must preserve the authored renderer component"
    );
}

#[test]
fn play_overlay_applies_live_transform() {
    use acacia_editor::session::overlay_live_transforms;

    // A live snapshot that moved the Box: overlaying its transform onto the
    // authoring world (which keeps authored components) must move only the node
    // transform in the base node file.
    let mut live = cube_world();
    if let Some(box_node) = live.nodes.iter_mut().find(|node| node.name == "Box") {
        box_node.transform_3d.as_mut().unwrap().position = [1.5, 0.0, 0.0];
    }
    let mut base = cube_world();
    overlay_live_transforms(&mut base, &live);

    let box_node = base
        .nodes
        .iter()
        .find(|node| node.name == "Box")
        .expect("box node remains authored");
    assert_eq!(
        box_node.transform_3d.as_ref().unwrap().position,
        [1.5, 0.0, 0.0]
    );
    assert!(
        box_node.components.contains_key("MeshFilter3D"),
        "overlaying live transform must not drop authored render components"
    );
}

#[test]
fn execute_command_runs_builtins_on_preview_world() {
    // GPU-independent: the console registry runs against the world regardless of
    // an adapter, so this exercises the command path even in headless CI.
    let mut renderer = ViewportRenderer::new(WIDTH, HEIGHT);

    // A builtin that produces output.
    match renderer.execute_command("help") {
        acacia_console::CommandResult::Ok(_) => {}
        other => panic!("`help` should succeed, got {other:?}"),
    }
    // A world-mutating builtin actually reaches the preview world.
    match renderer.execute_command("spawn-empty") {
        acacia_console::CommandResult::Ok(_) => {}
        other => panic!("`spawn-empty` should succeed, got {other:?}"),
    }
    // Unknown commands surface an error instead of panicking.
    assert!(matches!(
        renderer.execute_command("definitely-not-a-command"),
        acacia_console::CommandResult::Error(_)
    ));
}

#[test]
fn resize_changes_readback_dimensions() {
    let mut renderer = ViewportRenderer::new(WIDTH, HEIGHT);
    if !renderer.gpu_ready() {
        eprintln!("skipping viewport resize test: no GPU adapter available");
        return;
    }

    let _ = render_ready(&mut renderer);
    renderer.resize(200, 150);
    assert_eq!(renderer.width(), 200);
    assert_eq!(renderer.height(), 150);

    let bytes = render_ready(&mut renderer);
    assert_eq!(
        bytes.len(),
        (200 * 150 * 4) as usize,
        "readback length must follow the resized dimensions"
    );
    assert!(
        bytes.iter().any(|&b| b != 0),
        "resized frame must not be blank"
    );
}
