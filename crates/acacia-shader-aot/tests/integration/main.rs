//! The crate's one integration test binary.

#![recursion_limit = "256"]

mod auto_exposure;
mod emission;
mod frame_passes;
mod frame_streaming;
mod kept_passes;
mod lighting;
mod mixed_camera_jobs;
mod mixed_camera_ui;
mod motion_blur;
mod motion_vectors;
mod msaa_depth;
mod pipeline_cache;
mod render2d_camera_jobs;
mod render2d_frame;
mod render3d_bindings;
mod render3d_lights;
#[cfg(feature = "gpu-timings")]
mod render_pass_scenes;
mod runtime_graph;
mod shared_shader_library;
mod static_instances;
mod temporal_aa;
mod temporal_views;
mod terrain2d;
mod tilemap3d_frame;
// A plain `mod ui_pixels;` finds both ui_pixels.rs and ui_pixels/mod.rs (E0761).
#[path = "ui_pixels.rs"]
mod ui_pixels;
mod vfx_depth_collision;
mod vfx_particles;
mod vfx_particles_2d;
mod volumetric_fog;

mod capture_outputs;

mod graph_volumes;

mod output_sizing;
