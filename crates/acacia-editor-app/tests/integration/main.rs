//! Headless engine-path proof for the editor viewport.
//!
//! Builds a `ViewportRenderer` (no window), loads a world, drives the editor
//! camera, and asserts the offscreen FrameTarget readback reflects it: an empty
//! renderer draws the editor grid, missing mesh references stay unresolved, the
//! editor camera still drives the frame, and resizing changes the readback
//! dimensions. Drives the renderer of `acacia_rendering_editor::viewport`. Skips
//! when no GPU adapter is available.

use acacia_asset::REGISTRY_SCHEMA as FIXTURE_REGISTRY_SCHEMA;

use acacia_rendering_editor::viewport;
// The 2D package registers the 2D view and the 2D camera the 2D authoring
// view draws through.
use acacia_rendering2d_editor as _;
// The 3D package registers the 3D view and the renderer the World View
// draws with.
use acacia_rendering3d_editor as _;
// The UI package registers the canvas stages these renderers draw.
use acacia_ui_editor as _;

use acacia_node::NodeFile;
use std::time::Duration;
use viewport::ViewportRenderer;

const WIDTH: u32 = 320;
const HEIGHT: u32 = 240;

fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|registry| {
        acacia_editor_app::register(registry);
        acacia_rendering2d_editor::register(registry);
        acacia_rendering3d_editor::register(registry);
        acacia_rendering_editor::register(registry);
        acacia_ui_editor::register(registry);
    });
}

// A camera plus a box whose mesh/material do not exist on disk. The renderer must
// not replace this with fake geometry; it should remain an unresolved renderable.
fn cube_scene() -> String {
    format!(
        r#"[node_file]
id = "00000000-0000-0000-0000-0000000000ab"
name = "CubeTest"
format_version = {node_format}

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

[node.components.MeshFilter]
Mesh = "00000000-0000-0000-0000-0000000000f0"

[node.components.MeshRenderer]
Material = "00000000-0000-0000-0000-0000000000f1"
"#,
        node_format = acacia_node::NODE_FILE_FORMAT
    )
}

fn cube_world() -> NodeFile {
    toml::from_str(&cube_scene()).expect("parse cube world")
}

// A world with only a root node and no renderable geometry. Reloading this over
// the cube world must leave just the editor camera's flat clear.
fn empty_scene() -> String {
    format!(
        r#"[node_file]
id = "00000000-0000-0000-0000-0000000000ac"
name = "EmptyTest"
format_version = {node_format}

[[node]]
id = "00000000-0000-0000-0000-0000000000e0"
name = "World"
order = 0
dimension = "general"
"#,
        node_format = acacia_node::NODE_FILE_FORMAT
    )
}

fn empty_world() -> NodeFile {
    toml::from_str(&empty_scene()).expect("parse empty world")
}

const UI_DOCUMENT_ID: &str = "11111111-1111-4111-8111-111111111111";

fn ui_scene() -> String {
    format!(
        r#"[node_file]
id = "00000000-0000-0000-0000-0000000000ad"
name = "UIOverlayTest"
format_version = {node_format}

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
"#,
        node_format = acacia_node::NODE_FILE_FORMAT
    )
}

fn ui_world() -> NodeFile {
    toml::from_str(&ui_scene()).expect("parse UI world")
}

fn camera_ui_scene() -> String {
    format!(
        r#"[node_file]
id = "00000000-0000-0000-0000-0000000000af"
name = "CameraUITest"
format_version = {node_format}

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
"#,
        node_format = acacia_node::NODE_FILE_FORMAT
    )
}

fn camera_ui_world() -> NodeFile {
    toml::from_str(&camera_ui_scene()).expect("parse camera UI world")
}

fn world_ui_scene() -> String {
    format!(
        r#"[node_file]
id = "00000000-0000-0000-0000-0000000000ae"
name = "WorldUITest"
format_version = {node_format}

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
"#,
        node_format = acacia_node::NODE_FILE_FORMAT
    )
}

fn world_ui_world() -> NodeFile {
    toml::from_str(&world_ui_scene()).expect("parse world UI world")
}

/// Whether any pixel's RGB differs from the first pixel's, i.e. the frame is more
/// than a flat clear color (geometry actually rasterized).
fn non_blank(bytes: &[u8]) -> bool {
    let first = &bytes[0..3];
    bytes.as_chunks::<4>().0.iter().any(|px| &px[0..3] != first)
}

fn has_red_ui_pixel(bytes: &[u8]) -> bool {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .any(|px| px[0] > 180 && px[1] < 80 && px[2] < 80 && px[3] == 255)
}

fn render_ready(renderer: &mut ViewportRenderer) -> Vec<u8> {
    render_ready_with(renderer, non_blank)
}

/// Pump frames until `ready` accepts a readback. Waiting on the caller's own
/// assertion condition matters for the UI tests: the authoring grid makes the
/// very first frame non-blank, but the UI document mounts asynchronously, so a
/// generic non-blank gate can capture a frame from before the UI draws when
/// sibling tests keep the adapter busy.
fn render_ready_with(renderer: &mut ViewportRenderer, ready: fn(&[u8]) -> bool) -> Vec<u8> {
    let mut latest = Vec::new();
    for _ in 0..8 {
        let fallback = renderer.render();
        latest = renderer
            .wait_for_pending_readback(Duration::from_secs(1))
            .unwrap_or(fallback);
        if ready(&latest) {
            break;
        }
    }
    latest
}

/// The bytes an import writes for `markup`. The fixture stages the same
/// compiled document the importer would have staged, because that is the only
/// form the authoring preview mounts.
fn compiled_ui_document(markup: &str) -> Vec<u8> {
    let manifest =
        acacia_ui_compiler::assemble_authoring_manifest(&[]).expect("the engine's own authoring surface merges");
    let asset = acacia_ui_compiler::compile_ui_document("assets/ui/hud.html", markup, &manifest)
        .unwrap_or_else(|errors| panic!("fixture markup must compile:\n{errors}"));
    acacia_node::binary::write::write_binary(acacia_node::engine::node_asset_file(&asset))
        .expect("UI NodeAsset encodes")
}

fn write_ui_fixture(project: &std::path::Path) {
    let ui_dir = project.join("assets/ui");
    std::fs::create_dir_all(&ui_dir).expect("create UI dir");
    let hud_html = r##"<!DOCTYPE html>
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
            <div id="hud-panel"></div>
          </body>
        </html>
        "##;
    std::fs::write(ui_dir.join("hud.html"), hud_html).expect("write UI document");
    let asset_id = UI_DOCUMENT_ID.parse().expect("valid UI document id");
    let target = acacia_asset::ImportTarget::default();
    let mut write = acacia_asset::ProjectImportStore::begin_write(project).expect("begin project import write");
    *write.registry_mut() = acacia_asset::AssetRegistry::from_toml(&format!(
        r#"schema = {FIXTURE_REGISTRY_SCHEMA}

[[assets]]
id = "{UI_DOCUMENT_ID}"
path = "assets/ui/hud.html"
key = "project://assets/ui/hud.html"
type_name = "acacia.node.nodeasset"

[assets.importer]
importer_id = "ui-document"

[assets.importer.settings]
"#
    ))
    .expect("parse registry");
    let savepoint = write.begin_savepoint().expect("begin savepoint");
    let staged = savepoint.output_dir().join(format!("{asset_id}.uidocdata"));
    std::fs::write(&staged, compiled_ui_document(hud_html)).expect("stage UI document");
    let prepared = savepoint
        .prepare(std::slice::from_ref(&staged))
        .expect("prepare UI document");
    let output = prepared.outputs().next().unwrap();
    let object_sha256 = output.object_sha256().clone();
    write
        .manifest_mut(&target)
        .upsert(acacia_asset::ImportRecord {
            action: acacia_asset::ImportActionIdentity::new(
                acacia_asset::ImportPrimaryInput::new(
                    asset_id,
                    acacia_asset::AssetKey::project("assets/ui/hud.html").unwrap(),
                    acacia_asset::hash_file(&ui_dir.join("hud.html")).unwrap(),
                )
                .unwrap(),
                Vec::new(),
                Vec::new(),
                acacia_asset::ImporterSettings::empty(),
                target.clone(),
                acacia_asset::ImporterActionIdentity::new(
                    "ui-document",
                    "1",
                    "test",
                    "acacia-ui",
                    "acacia-test-engine",
                    acacia_asset::ImporterImplementation::BuiltIn,
                )
                .unwrap(),
            )
            .unwrap(),
            outputs: vec![acacia_asset::ManifestOutput {
                asset_id,
                subasset: None,
                type_name: "acacia.node.nodeasset".to_string(),
                object_sha256,
                dependencies: Vec::new(),
                references: Vec::new(),
            }],
        })
        .expect("record UI import");
    write.publish_savepoint(prepared).expect("publish UI document");
    write.commit().expect("commit project import generation");
}

#[test]
fn editor_viewport_renders_screen_space_overlay_pixels() {
    initialize_editor_registry();
    let mut renderer = ViewportRenderer::new(WIDTH, HEIGHT);
    if !renderer.gpu_ready() {
        eprintln!("skipping editor UI overlay render test: no GPU adapter available");
        return;
    }
    renderer
        .apply_authored_renderer(&acacia_loader::RendererManifest::default())
        .unwrap();

    let project = tempfile::tempdir().expect("create temp project");
    write_ui_fixture(project.path());

    renderer.set_project_root(project.path().to_path_buf());
    renderer
        .set_project_import_store(project.path().to_path_buf(), acacia_asset::ImportTarget::default())
        .expect("open project import store");
    renderer.set_world(&ui_world()).expect("load UI world");

    let bytes = render_ready_with(&mut renderer, has_red_ui_pixel);
    let (canvases, cached_documents, loaded_documents, mounted, entries, batches, rects) =
        renderer.ui_overlay_debug_counts();
    assert!(
        has_red_ui_pixel(&bytes),
        "World View must render authored screen-space UI; canvases={canvases}, cached_documents={cached_documents}, loaded_documents={loaded_documents}, mounted={mounted}, entries={entries}, batches={batches}, rects={rects}"
    );
}

#[test]
fn editor_viewport_renders_screen_space_camera_pixels_in_2d_authoring_view() {
    initialize_editor_registry();
    let mut renderer = ViewportRenderer::new(WIDTH, HEIGHT);
    if !renderer.gpu_ready() {
        eprintln!("skipping editor screen-space camera UI render test: no GPU adapter available");
        return;
    }
    renderer
        .apply_authored_renderer(&acacia_loader::RendererManifest::default())
        .unwrap();

    let project = tempfile::tempdir().expect("create temp project");
    write_ui_fixture(project.path());

    renderer.set_project_root(project.path().to_path_buf());
    renderer
        .set_project_import_store(project.path().to_path_buf(), acacia_asset::ImportTarget::default())
        .expect("open project import store");
    renderer
        .set_world(&camera_ui_world())
        .expect("load screen-space camera UI world");

    let bytes = render_ready_with(&mut renderer, has_red_ui_pixel);
    let (canvases, cached_documents, loaded_documents, mounted, entries, batches, rects) =
        renderer.ui_screen_camera_debug_counts();
    assert!(
        has_red_ui_pixel(&bytes),
        "World View must render 2D ScreenSpaceCamera UI through the editor authoring preview; canvases={canvases}, cached_documents={cached_documents}, loaded_documents={loaded_documents}, mounted={mounted}, entries={entries}, batches={batches}, rects={rects}"
    );
}

#[test]
fn editor_viewport_renders_world_space_ui_pixels() {
    initialize_editor_registry();
    let mut renderer = ViewportRenderer::new(WIDTH, HEIGHT);
    if !renderer.gpu_ready() {
        eprintln!("skipping editor world-space UI render test: no GPU adapter available");
        return;
    }
    renderer
        .apply_authored_renderer(&acacia_loader::RendererManifest::default())
        .unwrap();

    let project = tempfile::tempdir().expect("create temp project");
    write_ui_fixture(project.path());

    renderer.set_project_root(project.path().to_path_buf());
    renderer
        .set_project_import_store(project.path().to_path_buf(), acacia_asset::ImportTarget::default())
        .expect("open project import store");
    renderer
        .set_world(&world_ui_world())
        .expect("load world-space UI world");

    let bytes = render_ready_with(&mut renderer, has_red_ui_pixel);
    let (canvases, cached_documents, loaded_documents, mounted, entries, batches, rects) =
        renderer.ui_world_space_debug_counts();
    assert!(
        has_red_ui_pixel(&bytes),
        "World View must render authored world-space UI through WorldPlacement; canvases={canvases}, cached_documents={cached_documents}, loaded_documents={loaded_documents}, mounted={mounted}, entries={entries}, batches={batches}, rects={rects}"
    );
}

#[test]
fn empty_world_renders_clear_plus_ground_grid() {
    initialize_editor_registry();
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
    for (i, px) in bytes.as_chunks::<4>().0.iter().enumerate() {
        assert_eq!(px[3], 255, "pixel {i} alpha must be 255, got {}", px[3]);
    }
    assert!(
        non_blank(&bytes),
        "the ground grid should make the empty-world frame non-uniform"
    );
}

#[test]
fn missing_mesh_world_does_not_fake_geometry() {
    initialize_editor_registry();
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
    initialize_editor_registry();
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
    initialize_editor_registry();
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
    initialize_editor_registry();
    // GPU-independent: entity tracking happens regardless of an adapter.
    let mut renderer = ViewportRenderer::new(WIDTH, HEIGHT);
    renderer.set_world(&cube_world()).expect("load cube world");
    let first = renderer.world_entity_count();
    assert!(first > 0, "cube world should spawn entities");

    for _ in 0..5 {
        renderer.reload_world(&cube_world()).expect("reload cube world");
    }
    assert_eq!(
        renderer.world_entity_count(),
        first,
        "reloading the same world must clear the prior load, not accumulate entities"
    );
}

#[test]
fn reload_world_preserves_editor_camera() {
    initialize_editor_registry();
    let mut renderer = ViewportRenderer::new(WIDTH, HEIGHT);
    if !renderer.gpu_ready() {
        eprintln!("skipping viewport reload-camera test: no GPU adapter available");
        return;
    }

    renderer.set_world(&cube_world()).expect("load cube world");
    renderer.reload_world(&cube_world()).expect("reload cube world");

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

mod photometric_exposure;
mod play_overlay;
mod texture_sources;
