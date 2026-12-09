//! Line and trail rendering components drawn as camera-facing ribbons.
//!
//! This crate provides [`LineRendererData`] and [`TrailRendererData`] ECS
//! components. Each keeps a [`LineRibbon`] of its points' positions, widths,
//! colours and distances; the GPU expands it into the ribbon in the vertex
//! stage, for the camera of each view it is drawn in.

#![forbid(unsafe_code)]

pub mod draw;
pub mod gpu;
pub mod line_renderer;
pub mod plugin;
pub mod render_feature;
pub mod ribbon;
#[cfg(feature = "shader-authoring")]
pub mod shader_registry;
pub mod trail_renderer;
pub mod types;

pub use draw::{LineDrawCommand, LineDrawLists, LineMaterialBinding, LineSource, line_renderer_collect_draws};
pub use gpu::{LineGpuResources, LineRenderTarget, prepare_line_gpu_resources};
pub use line_renderer::{LineRendererData, line_renderer_rebuild_meshes};
pub use plugin::LinePlugin;
pub use render_feature::{LINE_RENDER_FEATURE_ID, LineRenderFeature};
pub use ribbon::LineRibbon;
pub use trail_renderer::{
    TrailPoint, TrailRendererData, TrailRingBuffer, TrailSamplingState, trail_renderer_clear_deactivated,
    trail_renderer_rebuild_meshes, trail_renderer_update,
};
pub use types::{LineAlignment, TextureMode};
