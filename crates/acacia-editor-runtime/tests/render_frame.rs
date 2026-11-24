//! Headless offscreen rendering: render a world to an image and read back a
//! cheap content summary. Proves the editor can hand an agent a rendered frame
//! without a window. Tests skip when no GPU adapter opens unless
//! `ACACIA_REQUIRE_GPU=1` makes the adapter mandatory:
//!
//! ```text
//! cargo test -p acacia-editor-runtime --test render_frame
//! ```

use std::sync::{Mutex, MutexGuard};

use acacia_editor_play::PlayModeBackend;
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_gpu_test_support::{GpuRequirement, gpu_requirement};
use acacia_node::NodeFile;

// Rendering worlds whose geometry only the project's import store can serve.
#[cfg(all(
    feature = "editor-package-acacia-import-fbx",
    feature = "editor-package-acacia-animation3d"
))]
#[path = "render_frame/imported_fbx.rs"]
mod imported_fbx;

#[path = "render_frame/activity.rs"]
mod activity;

// The play child presenting the game through the player's own assembly.
#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-ui",
    feature = "editor-package-acacia-window"
))]
#[path = "render_frame/player_parity.rs"]
mod player_parity;

// The editor's Game View showing what the real play child presents.
#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-ui",
    feature = "editor-package-acacia-window"
))]
#[path = "render_frame/game_view.rs"]
mod game_view;

#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-ui",
    feature = "editor-package-acacia-rendering3d",
    feature = "editor-package-acacia-post",
    feature = "editor-package-acacia-window"
))]
#[path = "render_frame/game_view_camera_effects.rs"]
mod game_view_camera_effects;

// The Game View showing the sky the play child draws.
#[cfg(all(
    feature = "editor-package-acacia-environment3d",
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-ui",
    feature = "editor-package-acacia-window"
))]
#[path = "render_frame/game_view_sky.rs"]
mod game_view_sky;

// The Game View showing the water the play child draws.
#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-ui",
    feature = "editor-package-acacia-water",
    feature = "editor-package-acacia-window"
))]
#[path = "render_frame/game_view_water.rs"]
mod game_view_water;

// Frames the play child copies into GPU textures the editor shares.
#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-ui",
    feature = "editor-package-acacia-window"
))]
#[path = "render_frame/shared_frames.rs"]
mod shared_frames;

const CAMERA_SCENE: &str = r#"[node_file]
id = "00000000-0000-0000-0000-0000000000aa"
name = "RenderTest"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000c1"
name = "Camera"
order = 0
dimension = "3d"

[node.components.Camera3D]
ClearMode = "SolidColor"
ClearColorR = 0.05
ClearColorG = 0.55
ClearColorB = 0.65
ClearColorA = 1.0
"#;

// A camera looking down -Z at a box at the origin. The box references a mesh and
// material that do not exist on disk; `render_frame` stands in a placeholder
// cube, so this exercises geometry rendering through the route.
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

# Node-forward is local +Z, so a camera at +Z looks away from the origin. Rotate
# it 180 degrees about Y (quat [0,1,0,0]) so it faces -Z back at the box.
[node.transform_3d]
position = [0.0, 0.0, 3.0]
rotation = [0.0, 1.0, 0.0, 0.0]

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

[node.components.MeshFilter3D]
Mesh = "00000000-0000-0000-0000-0000000000f0"

[node.components.MeshRenderer3D]
Material = "00000000-0000-0000-0000-0000000000f1"
"#;

// A camera plus an animated node, written the way the editor saves a scene:
// components keyed by stable descriptor id rather than by name. Canonicalization
// passes a descriptor-id key through untouched, so `Animator3D`
// (267c3952-600c-59c9-a66a-1cdf91bddbbb) reaches the world loader as-is and the
// load fails with "unknown component" unless the project's
// `acacia-animation3d` engine package registered it first.
const ANIMATED_SCENE: &str = r#"[node_file]
id = "00000000-0000-0000-0000-0000000000ae"
name = "AnimatedTest"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000e1"
name = "Camera"
order = 0
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 3.0]
rotation = [0.0, 1.0, 0.0, 0.0]

[node.components.Camera3D]
ClearMode = "SolidColor"
ClearColorR = 0.05
ClearColorG = 0.55
ClearColorB = 0.65
ClearColorA = 1.0

[[node]]
id = "00000000-0000-0000-0000-0000000000e2"
name = "Animated"
order = 1
dimension = "3d"

# Animator3D: Speed = 1.0, LodLevel = 0.
[node.components.267c3952-600c-59c9-a66a-1cdf91bddbbb.fields]
17ed646f-2c2e-5b4e-b8c7-55108950a3ee = 1.0
2003feab-64c3-541d-b854-4d0debbbe0cc = 0
"#;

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

// Every `render_frame` call in this binary builds its own app stack: a fresh
// graphics instance, an adapter enumeration, and pipelines, all torn down again
// before the call returns. Several of those at once in one process crash the
// Vulkan loader: on Linux/Mesa the binary takes SIGSEGV in
// `loader_get_icd_and_device` under `vkSetDebugUtilsObjectNameEXT` while other
// threads sit in `vkEnumerateDeviceExtensionProperties`. Measured: 3 of 3 runs
// crash at default parallelism, 7 of 7 tests pass under `--test-threads=1`, and
// disabling the validation layers does not help, so the loader is the culprit
// and not a layer. Production opens one instance per app, so this is the test
// harness's hazard alone; this lock keeps the binary to one instance at a time.
// `acacia-gpu-test-support` answers the sibling problem by handing out clones of
// one process-wide device, which these tests cannot use because `render_frame`
// builds its stack internally.
static RENDER_FRAME_LOCK: Mutex<()> = Mutex::new(());

// A panicking test poisons the lock; recovering keeps that one failure from
// cascading into six spurious ones.
fn one_render_at_a_time() -> MutexGuard<'static, ()> {
    RENDER_FRAME_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The packages a 3D world renders with.
const RENDER_3D: &[&str] = &["acacia-rendering", "acacia-rendering3d"];

#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-ui",
    feature = "editor-package-acacia-window"
))]
fn graphics_config() -> acacia_gpu::GraphicsConfig {
    let mut config = acacia_gpu::test_helpers::gpu_test_graphics_config();
    if let Some(backend) =
        acacia_runtime::graphics_backend_override().expect("the launch backend is valid")
    {
        config.backend = backend;
    }
    config
}

#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-ui",
    feature = "editor-package-acacia-window"
))]
fn shares_textures(gpu: &acacia_gpu::GpuDevice) -> bool {
    gpu.create_shared_texture(&acacia_gpu::api::TextureDescriptor {
        label: Some("play frame slot"),
        size: acacia_gpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: acacia_gpu::TextureDimension::D2,
        format: acacia_gpu::TextureFormat::Rgba8UnormSrgb,
        usage: acacia_editor_play::frame_handles::FRAME_SLOT_USAGE,
        view_formats: &[],
    })
    .is_ok()
}

/// A project manifest enabling `packages`, on the adapter the GPU tests run
/// on.
fn project_manifest(name: &str, packages: &[&str]) -> String {
    let software_adapter = if acacia_gpu::test_helpers::gpu_test_adapter_policy()
        == acacia_gpu::SoftwareAdapterPolicy::Require
    {
        "require"
    } else {
        "forbid"
    };
    let packages = packages
        .iter()
        .map(|package| format!("{package:?}"))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        r#"[project]
name = "{name}"

[engine]
version = "test-engine"

[engine.packages]
enabled = [{packages}]

[graphics]
software_adapter = "{software_adapter}"
"#
    )
}

/// An empty project enabling `packages`.
fn scratch_project(packages: &[&str]) -> tempfile::TempDir {
    let project = tempfile::tempdir().expect("create temp project");
    std::fs::write(
        project.path().join("acacia.toml"),
        project_manifest("render-test", packages),
    )
    .expect("write project manifest");
    project
}

fn skip_if_no_gpu(err: &acacia_editor_play::PlayError) -> bool {
    let msg = err.to_string();
    if msg.contains("no GPU adapter") {
        return match gpu_requirement() {
            GpuRequirement::Optional => {
                eprintln!("skip: {msg}");
                true
            }
            GpuRequirement::Required => panic!("{err}"),
        };
    }
    false
}

#[test]
fn render_camera_clear_to_image() {
    let world: NodeFile = toml::from_str(CAMERA_SCENE).expect("parse world");
    let project = scratch_project(RENDER_3D);
    let mut backend = RuntimePlayBackend::new();
    let out = std::env::temp_dir().join("acacia-render-test-camera.png");
    let _ = std::fs::remove_file(&out);

    let rendered = {
        let _serial = one_render_at_a_time();
        backend.render_frame(&world, project.path(), 320, 180, &out)
    };
    let frame = match rendered {
        Ok(frame) => frame,
        Err(err) if skip_if_no_gpu(&err) => return,
        Err(err) => panic!("render failed: {err}"),
    };

    eprintln!(
        "camera clear -> nonBlank={} meanLuma={:.4} ({}x{})",
        frame.non_blank, frame.mean_luma, frame.width, frame.height
    );
    assert!(out.is_file(), "image file should be written");
    assert_eq!((frame.width, frame.height), (320, 180));
    assert!(
        frame.mean_luma > 0.05,
        "expected a non-black clear color, got mean luma {}",
        frame.mean_luma
    );
}

/// The HUD this test authors: one red panel, sized and coloured by an embedded
/// rule so a rendered frame either carries red pixels or does not.
const HUD_MARKUP: &str = r##"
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

/// The bytes an import writes for `markup`. The fixture stages the same
/// compiled document the importer would have staged, because that is the only
/// form a runtime mount reads.
fn compiled_ui_document(markup: &str) -> Vec<u8> {
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[])
        .expect("the engine's own authoring surface merges");
    acacia_ui_compiler::compile_ui_document("assets/ui/hud.html", markup, &manifest)
        .unwrap_or_else(|errors| panic!("fixture markup must compile:\n{errors}"))
        .to_bytes()
}

#[test]
fn render_ui_canvas_overlay_to_image() {
    let world: NodeFile = toml::from_str(UI_SCENE).expect("parse UI world");
    let project = scratch_project(&["acacia-rendering", "acacia-ui"]);
    let ui_dir = project.path().join("assets/ui");
    std::fs::create_dir_all(&ui_dir).expect("create UI dir");
    std::fs::write(ui_dir.join("hud.html"), HUD_MARKUP).expect("write UI document");
    let asset_id = UI_DOCUMENT_ID.parse().expect("valid UI document id");
    let target = acacia_asset::ImportTarget::default();
    let mut write = acacia_asset::ProjectImportStore::begin_write(project.path())
        .expect("begin project import write");
    *write.registry_mut() = acacia_asset::AssetRegistry::from_toml(&format!(
        r#"schema = 1

[[assets]]
id = "{UI_DOCUMENT_ID}"
path = "assets/ui/hud.html"
key = "project://assets/ui/hud.html"
type_name = "acacia.uicore.compileduidocument"

[assets.importer]
importer_id = "ui-document"

[assets.importer.settings]
"#
    ))
    .expect("parse registry");
    let savepoint = write.begin_savepoint().expect("begin savepoint");
    let staged = savepoint.output_dir().join(format!("{asset_id}.uidocdata"));
    std::fs::write(&staged, compiled_ui_document(HUD_MARKUP)).expect("stage UI document");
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
                    "v1",
                    "v1",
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
                type_name: "acacia.uicore.compileduidocument".to_string(),
                object_sha256,
                dependencies: Vec::new(),
            }],
        })
        .expect("record UI import");
    write
        .publish_savepoint(prepared)
        .expect("publish UI document");
    write.commit().expect("commit project import generation");

    let mut backend = RuntimePlayBackend::new();
    let out = std::env::temp_dir().join("acacia-render-test-ui.png");
    let _ = std::fs::remove_file(&out);

    let rendered = {
        let _serial = one_render_at_a_time();
        backend.render_frame(&world, project.path(), 320, 180, &out)
    };
    let frame = match rendered {
        Ok(frame) => frame,
        Err(err) if skip_if_no_gpu(&err) => return,
        Err(err) => panic!("render failed: {err}"),
    };

    assert!(out.is_file(), "image file should be written");
    assert_eq!((frame.width, frame.height), (320, 180));
    let image = image::open(&out)
        .expect("open rendered UI image")
        .to_rgba8();
    let has_red = image
        .pixels()
        .any(|px| px[0] > 180 && px[1] < 80 && px[2] < 80 && px[3] == 255);
    assert!(
        has_red,
        "expected rendered play UI overlay to produce red pixels"
    );
}

#[test]
fn render_cube_geometry_to_image() {
    let world: NodeFile = toml::from_str(CUBE_SCENE).expect("parse world");
    let project = scratch_project(RENDER_3D);
    let mut backend = RuntimePlayBackend::new();
    let out = std::env::temp_dir().join("acacia-render-test-cube.png");
    let _ = std::fs::remove_file(&out);

    let rendered = {
        let _serial = one_render_at_a_time();
        backend.render_frame(&world, project.path(), 320, 320, &out)
    };
    let frame = match rendered {
        Ok(frame) => frame,
        Err(err) if skip_if_no_gpu(&err) => return,
        Err(err) => panic!("render failed: {err}"),
    };

    eprintln!(
        "cube -> nonBlank={} meanLuma={:.4} (image at {})",
        frame.non_blank,
        frame.mean_luma,
        out.display()
    );
    assert!(out.is_file(), "image file should be written");
    // A lit cube on a dark background is not a flat color: some pixels differ
    // from the clear, proving geometry actually rasterized.
    assert!(
        frame.non_blank,
        "expected the placeholder cube to render visible geometry (non-uniform frame)"
    );
}

#[test]
fn render_animated_scene_installs_project_engine_packages() {
    let world: NodeFile = toml::from_str(ANIMATED_SCENE).expect("parse animated world");
    let project = scratch_project(&[
        "acacia-rendering",
        "acacia-rendering3d",
        "acacia-animation3d",
    ]);

    let mut backend = RuntimePlayBackend::new();
    let out = std::env::temp_dir().join("acacia-render-test-animated.png");
    let _ = std::fs::remove_file(&out);

    let rendered = {
        let _serial = one_render_at_a_time();
        backend.render_frame(&world, project.path(), 320, 180, &out)
    };
    let frame = match rendered {
        Ok(frame) => frame,
        Err(err) if skip_if_no_gpu(&err) => return,
        Err(err) => panic!("render failed: {err}"),
    };

    assert!(out.is_file(), "image file should be written");
    assert_eq!((frame.width, frame.height), (320, 180));
    assert!(
        frame.mean_luma > 0.05,
        "expected a non-black clear color, got mean luma {}",
        frame.mean_luma
    );
}
