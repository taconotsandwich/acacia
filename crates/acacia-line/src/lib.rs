//! Line and trail rendering components with shared ribbon mesh generation.
//!
//! This crate provides [`LineRendererData`] and [`TrailRendererData`] ECS
//! components along with a CPU-side ribbon mesh generator that produces vertex
//! and index arrays suitable for GPU upload.

pub mod draw;
#[cfg(feature = "ffi")]
pub mod ffi;
pub mod gpu;
pub mod line_renderer;
pub mod mesh_gen;
pub mod plugin;
pub mod render_feature;
#[cfg(feature = "shader-authoring")]
pub mod shader_registry;
pub mod trail_renderer;
pub mod types;

pub use draw::{LineDrawCommand, LineDrawLists, LineMaterialBinding, line_renderer_collect_draws};
pub use gpu::{LineGpuResources, LineRenderTarget, prepare_line_gpu_resources};
pub use line_renderer::{LineMeshCache, LineRendererData, line_renderer_rebuild_meshes};
pub use mesh_gen::{RibbonOptions, RibbonVertex, generate_ribbon, generate_ribbon_with_options};
pub use plugin::LinePlugin;
pub use render_feature::{LINE_RENDER_FEATURE_ID, LineRenderFeature};
pub use trail_renderer::{
    TrailPoint, TrailRendererData, TrailRingBuffer, TrailSamplingState,
    trail_renderer_clear_deactivated, trail_renderer_rebuild_meshes, trail_renderer_update,
};
pub use types::{LineAlignment, TextureMode};
