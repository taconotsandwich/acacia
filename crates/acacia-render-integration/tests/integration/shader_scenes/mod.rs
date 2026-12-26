#[cfg(any(
    all(feature = "acacia-tilemap", feature = "acacia-rendering3d"),
    feature = "acacia-environment3d"
))]
use acacia_shader_groups::{CrateRegistry, ShaderRegistry};

#[cfg(any(
    all(feature = "acacia-tilemap", feature = "acacia-rendering3d"),
    feature = "acacia-environment3d"
))]
pub(super) fn shader_registry(registries: Vec<CrateRegistry>) -> ShaderRegistry {
    ShaderRegistry {
        registries,
        groups: Vec::new(),
    }
}

#[cfg(feature = "acacia-compute")]
mod compute_bridge;
#[cfg(feature = "acacia-rendering3d")]
mod frame_streaming;
#[cfg(all(feature = "acacia-tilemap", feature = "acacia-rendering3d"))]
mod mixed_camera_jobs;
#[cfg(all(feature = "acacia-tilemap", feature = "acacia-rendering3d", feature = "acacia-ui"))]
mod mixed_camera_ui;
#[cfg(feature = "acacia-tilemap")]
mod render2d_camera_jobs;
#[cfg(feature = "acacia-tilemap")]
mod render2d_frame;
#[cfg(feature = "acacia-environment3d")]
mod render3d_bindings;
#[cfg(all(
    feature = "gpu-timings",
    feature = "acacia-rendering3d",
    feature = "acacia-particles3d",
    feature = "acacia-tilemap"
))]
mod render_pass_scenes;
#[cfg(feature = "acacia-animation2d")]
mod skeleton2d;
