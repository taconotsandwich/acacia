//! Froxel-based volumetric lighting feature.
//!
//! Two compute passes are registered in the render graph:
//!
//! 1. `"volumetric_scatter"` – scatters light contributions into a 3D froxel
//!    grid buffer (`vec4<f32>` per cell: RGB = inscattered light, A = extinction).
//! 2. `"volumetric_integrate"` – front-to-back ray marches through the froxel
//!    grid to produce a screen-space `"volumetric_result"` (Rgba16Float) texture.

use std::sync::Arc;

use acacia_ecs::World;
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayoutDescriptor, BindGroupLayoutEntry,
    BindingResource, BindingType, Buffer, BufferBindingType, ComputePipelineDescriptor, FilterMode,
    PipelineCompilationOptions, PipelineLayoutDescriptor, SamplerBindingType, SamplerDescriptor,
    ShaderModuleDescriptor, StorageTextureAccess, TextureDescriptor, TextureSampleType,
    TextureViewDescriptor, TextureViewDimension,
};
use acacia_gpu::{
    BufferUsages, CompareFunction, Extent3d, ShaderArtifactPackage, ShaderStages, StreamedBuffer,
    TextureDimension, TextureUsages,
};
use acacia_light3d::shadow::ShadowUniformBuffer;
use acacia_render::feature::{PipelineSlot, RenderFeature, RenderingPath, RenderingPaths};
use acacia_render::graph::RenderGraph;
use acacia_render3d::render_camera3d;
use glam::{Mat4, UVec3, Vec2};

mod uniforms;
use uniforms::*;

use crate::VolumetricConfig;

/// Froxel-based volumetric fog and god rays.
///
/// Creates two compute passes: a 3D scatter pass that writes light contributions
/// into a froxel grid buffer, and a 2D integration pass that ray-marches through
/// the grid to produce a screen-space volumetric result texture.
pub struct VolumetricFeature {
    config: VolumetricConfig,
    scatter_params: StreamedBuffer,
    no_shadow_uniforms: StreamedBuffer,
    integrate_params: StreamedBuffer,
}

impl VolumetricFeature {
    pub fn new() -> Self {
        Self::with_config(VolumetricConfig::default())
    }

    pub fn with_config(config: VolumetricConfig) -> Self {
        let uniform = |label| StreamedBuffer::new(label, BufferUsages::UNIFORM);
        Self {
            config,
            scatter_params: uniform("volumetric_scatter_params"),
            no_shadow_uniforms: uniform("volumetric_scatter_dummy_shadow_uniforms"),
            integrate_params: uniform("volumetric_integrate_params"),
        }
    }
}

impl Default for VolumetricFeature {
    fn default() -> Self {
        Self::new()
    }
}

include!("volumetric/resources.rs");
include!("volumetric/integrate.rs");
include!("volumetric/build.rs");

impl RenderFeature for VolumetricFeature {
    fn in_capture(&self) -> bool {
        false
    }

    fn id(&self) -> &'static str {
        "acacia::volumetric"
    }

    // Only deferred lighting reads the volumetric result.
    fn rendering_paths(&self) -> RenderingPaths {
        RenderingPaths::only(RenderingPath::Deferred)
    }

    fn name(&self) -> &str {
        "Volumetric Lighting"
    }

    fn description(&self) -> &str {
        "Froxel-based volumetric fog and god rays"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Buffer("light_buffer".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("volumetric_result".into())]
    }

    volumetric_build!();

    fn is_active(&self) -> bool {
        self.config.enabled
    }
}

#[cfg(test)]
#[path = "tests/volumetric/mod.rs"]
mod tests;
