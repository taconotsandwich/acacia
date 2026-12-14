//! Headless offscreen frames of geometry a linked package fills in: the
//! runtime renders a world to an image, and the 3D package's editor hydrates
//! the world's imported meshes and materials or stands a placeholder in for
//! them. Tests skip when no GPU adapter opens unless `ACACIA_REQUIRE_GPU=1`
//! makes the adapter mandatory.

// The 3D package's hydrator and stand-in register with the runtime from this
// crate, which only a link brings into the binary.
extern crate acacia_rendering3d_editor;

use std::sync::{Mutex, MutexGuard};

use acacia_editor_play::PlayModeBackend;
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_gpu_test_support::{GpuRequirement, gpu_requirement};
use acacia_node::NodeFile;

mod activity;

// Rendering worlds whose geometry only the project's import store can serve.
#[cfg(all(feature = "acacia-import-fbx", feature = "acacia-animation3d"))]
mod imported_fbx;

// A camera looking down -Z at a box at the origin. The box references a mesh and
// material that do not exist on disk; `render_frame` stands in a placeholder
// cube, so this exercises geometry rendering through the route.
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
"#,
        node_format = acacia_node::NODE_FILE_FORMAT
    )
}

// Every `render_frame` call builds its own app stack: a fresh graphics
// instance, an adapter enumeration, and pipelines, all torn down again before
// the call returns. Several of those at once in one process crash the Vulkan
// loader: on Linux/Mesa the binary takes SIGSEGV in `loader_get_icd_and_device`
// under `vkSetDebugUtilsObjectNameEXT` while other threads sit in
// `vkEnumerateDeviceExtensionProperties`. Production opens one instance per
// app, so this is the test harness's hazard alone; this lock keeps these tests
// to one instance at a time.
static RENDER_FRAME_LOCK: Mutex<()> = Mutex::new(());

// A panicking test poisons the lock; recovering keeps that one failure from
// cascading into spurious ones.
fn one_render_at_a_time() -> MutexGuard<'static, ()> {
    RENDER_FRAME_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The packages a 3D world renders with.
const RENDER_3D: &[&str] = &["acacia-rendering", "acacia-rendering3d"];

/// A project manifest enabling `packages`, on the adapter the GPU tests run
/// on.
fn project_manifest(name: &str, packages: &[&str]) -> String {
    let software_adapter =
        if acacia_gpu::test_helpers::gpu_test_adapter_policy() == acacia_core::SoftwareAdapterPolicy::Require {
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
    acacia_editor_runtime::test_support::publish_empty_editor_imports(project.path());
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
fn render_cube_geometry_to_image() {
    crate::initialize_editor_registry();
    let world: NodeFile = toml::from_str(&cube_scene()).expect("parse world");
    let project = scratch_project(RENDER_3D);
    let mut backend = RuntimePlayBackend::new(&["acacia-rendering3d", "acacia-post"]);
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
