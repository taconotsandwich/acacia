//! Rendering support linked into the editor and its Play host.

#![forbid(unsafe_code)]

#[cfg(all(feature = "host", feature = "rendering3d"))]
pub mod startup;
#[cfg(all(feature = "host", feature = "rendering3d"))]
pub mod viewport;
#[cfg(all(feature = "host", feature = "rendering3d"))]
pub mod viewport_world;
#[cfg(all(feature = "host", feature = "rendering3d"))]
mod world_view_factory;

#[cfg(feature = "runtime")]
mod gpu;
#[cfg(feature = "runtime")]
mod graphics;
#[cfg(feature = "runtime")]
mod offscreen_render;
#[cfg(feature = "runtime")]
mod present;
#[cfg(feature = "runtime")]
mod render_preview;

#[cfg(feature = "project-tests")]
mod editor_capture;

#[cfg(all(test, feature = "runtime"))]
mod tests;

#[cfg(all(test, feature = "host", feature = "rendering3d"))]
#[path = "tests/world_retention.rs"]
mod world_retention_tests;

#[cfg(all(test, feature = "host", feature = "rendering3d"))]
#[path = "tests/agentic_offscreen.rs"]
mod agentic_offscreen_tests;

#[cfg(all(
    feature = "host",
    feature = "rendering3d",
    any(test, feature = "test-support", feature = "benchmarks")
))]
pub mod play_tick_workload;
#[cfg(all(
    feature = "host",
    feature = "rendering3d",
    any(test, feature = "test-support", feature = "benchmarks")
))]
pub mod startup_workload;

#[cfg(all(
    test,
    feature = "host",
    feature = "rendering3d",
    feature = "test-control"
))]
#[path = "tests/play_snapshot.rs"]
mod play_snapshot_tests;

#[cfg(all(
    test,
    feature = "host",
    feature = "rendering3d",
    feature = "test-control"
))]
#[path = "tests/presented_game_view.rs"]
mod presented_game_view_tests;

#[cfg(all(
    test,
    feature = "host",
    feature = "rendering3d",
    feature = "test-control"
))]
#[path = "tests/readback_presentation.rs"]
mod readback_presentation_tests;

#[cfg(all(
    test,
    feature = "host",
    feature = "rendering3d",
    feature = "test-control"
))]
#[path = "tests/render_tick_gpu.rs"]
mod render_tick_gpu_tests;
