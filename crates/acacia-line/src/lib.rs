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

pub use draw::{line_renderer_collect_draws, LineDrawCommand, LineDrawLists, LineMaterialBinding};
pub use gpu::{prepare_line_gpu_resources, LineGpuResources, LineRenderTarget};
pub use line_renderer::{line_renderer_rebuild_meshes, LineMeshCache, LineRendererData};
pub use mesh_gen::{generate_ribbon, generate_ribbon_with_options, RibbonOptions, RibbonVertex};
pub use plugin::LinePlugin;
pub use render_feature::{LineRenderFeature, LINE_RENDER_FEATURE_ID};
pub use trail_renderer::{
    trail_renderer_clear_deactivated, trail_renderer_rebuild_meshes, trail_renderer_update,
    TrailPoint, TrailRendererData, TrailRingBuffer, TrailSamplingState,
};
pub use types::{LineAlignment, TextureMode};
