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
#[cfg(feature = "runtime")]
mod render_preview;

#[cfg(all(test, feature = "runtime"))]
mod tests;

#[cfg(all(test, feature = "host"))]
#[path = "tests/world_retention.rs"]
mod world_retention_tests;

#[cfg(all(
    feature = "host",
    any(test, feature = "test-support", feature = "benchmarks")
))]
pub mod play_tick_workload;
#[cfg(all(
    feature = "host",
    any(test, feature = "test-support", feature = "benchmarks")
))]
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
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}
