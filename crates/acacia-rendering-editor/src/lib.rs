//! Rendering support linked into the editor and its Play host.

#![forbid(unsafe_code)]

#[cfg(feature = "host")]
pub mod startup;
#[cfg(feature = "host")]
pub mod viewport;
#[cfg(feature = "host")]
pub mod viewport_world;
#[cfg(feature = "host")]
#[doc(hidden)]
pub mod world_view_factory;

#[cfg(any(feature = "runtime", feature = "host"))]
mod frame_slots;
#[cfg(feature = "runtime")]
#[doc(hidden)]
pub mod gpu;
#[cfg(feature = "runtime")]
#[doc(hidden)]
pub mod graphics;
#[cfg(feature = "runtime")]
mod offscreen_render;
#[cfg(feature = "runtime")]
mod present;
#[cfg(any(feature = "runtime", feature = "host"))]
mod project_shaders;

#[cfg(feature = "graph")]
mod shader;

#[cfg(feature = "graph")]
pub use shader::ShaderGraphSchema;

#[cfg(all(test, feature = "graph"))]
#[path = "tests/shader.rs"]
mod shader_tests;

#[cfg(all(test, feature = "host", feature = "graph", feature = "rendering3d-test-support"))]
#[path = "tests/shader_extension_hooks.rs"]
mod shader_extension_hooks_tests;

#[cfg(all(test, feature = "runtime"))]
mod tests;

#[cfg(all(test, feature = "host"))]
#[path = "tests/world_retention.rs"]
mod world_retention_tests;

#[cfg(all(test, feature = "host"))]
#[path = "tests/renderer_assembly.rs"]
mod renderer_assembly_tests;

#[cfg(all(feature = "host", feature = "test-support"))]
pub mod play_tick_workload;
#[cfg(all(feature = "host", feature = "test-support"))]
pub mod startup_workload;

#[cfg(all(test, feature = "host", feature = "test-control"))]
#[path = "tests/play_snapshot.rs"]
mod play_snapshot_tests;

#[cfg(all(test, feature = "host", feature = "test-control"))]
#[path = "tests/presented_game_view.rs"]
mod presented_game_view_tests;

#[cfg(all(test, feature = "host", feature = "test-control"))]
#[path = "tests/render_tick_gpu.rs"]
mod render_tick_gpu_tests;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {
    #[cfg(feature = "runtime")]
    present::register(_registry);
    #[cfg(feature = "host")]
    viewport_world::register(_registry);
}

#[cfg(all(test, feature = "host"))]
fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|registry| {
        register(registry);
        #[cfg(feature = "graph")]
        acacia_graph_editor::register(registry);
        // The 3D package marks its lights and cameras with icons; the tests
        // here link no package editor, so they mark the two they draw.
        for (component, kind) in [
            (
                "acacia.render3d.PointLight3D",
                acacia_editor_protocol::viewport::GizmoKind::Light,
            ),
            (
                "acacia.render3d.Camera3D",
                acacia_editor_protocol::viewport::GizmoKind::Camera,
            ),
        ] {
            registry.add(acacia_editor_protocol::viewport::GizmoIconComponent { component, kind });
        }
    });
}
