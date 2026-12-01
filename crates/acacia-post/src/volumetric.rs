//! Froxel-based volumetric lighting feature.
//!
//! Three passes are registered in the render graph:
//!
//! 1. `"volumetric_scatter"` – scatters light contributions into a 3D froxel
//!    grid buffer (`vec4<f32>` per cell: RGB = inscattered light, A = extinction).
//! 2. `"volumetric_integrate"` – integrates each froxel column front to back
//!    into `"volumetric_volume"`, a grid-sized Rgba16Float volume texture whose
//!    slice z holds the fog from the eye to that slice's far edge.
//! 3. `"atmosphere_apply"` – samples the volume at each pixel's depth and
//!    blends the fog over the lit scene in `"hdr"`.

use std::sync::Arc;

use acacia_core::{CompareFunction, FilterMode};
use acacia_ecs::World;
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, Buffer, BufferInitDescriptor,
    ComputePipeline, ComputePipelineDescriptor, PipelineCompilationOptions, PipelineLayoutDescriptor, Sampler,
    ShaderModuleDescriptor, TextureView,
};
use acacia_gpu::{GpuDevice, GpuError, StreamedBuffer, api::ShaderArtifactPackage};
use acacia_light3d::shadow::ShadowUniformBuffer;
use acacia_render::ResourceSizing;
use acacia_render::camera::CurrentRenderCameraOutput;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render3d::render_camera3d;
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, SamplerBindingType,
    SamplerDescriptor, StorageTextureAccess, TextureDescriptor, TextureSampleType, TextureViewDescriptor,
    TextureViewDimension,
};
use acacia_rhi::{BufferUsages, Extent3d, ShaderStages, TextureDimension, TextureFormat, TextureUsages};
use glam::{Mat4, UVec3, Vec2};

mod uniforms;
use uniforms::*;

use crate::VolumetricConfig;
use crate::pipeline_cache::{PostPipelineCell, PostPipelineKey};

/// Froxel-based volumetric fog and god rays.
///
/// Scatters the lights into a froxel grid, integrates it into a volume along
/// each view ray, and fogs the lit scene in `hdr` by each pixel's depth, on
/// every rendering path that lights `hdr` and writes `depth`.
pub struct VolumetricFeature {
    config: VolumetricConfig,
    // Each frame's parameters stream into retained copies.
    scatter_params: StreamedBuffer,
    integrate_params: StreamedBuffer,
    // Each pipeline is built on the first frame that needs it.
    cluster_params: Arc<PostPipelineCell<VolumetricClusterParamsPipeline>>,
    scatter: Arc<PostPipelineCell<VolumetricScatterPipeline>>,
    scatter_clustered: Arc<PostPipelineCell<VolumetricScatterPipeline>>,
    integrate: Arc<PostPipelineCell<VolumetricIntegratePipeline>>,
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
            integrate_params: uniform("volumetric_integrate_params"),
            cluster_params: PostPipelineCell::new(),
            scatter: PostPipelineCell::new(),
            scatter_clustered: PostPipelineCell::new(),
            integrate: PostPipelineCell::new(),
        }
    }
}

impl Default for VolumetricFeature {
    fn default() -> Self {
        Self::new()
    }
}

include!("volumetric/resources.rs");
include!("volumetric/pipelines.rs");
include!("volumetric/integrate.rs");
include!("volumetric/build.rs");
include!("volumetric/warmup.rs");

impl RenderFeature for VolumetricFeature {
    fn in_capture(&self) -> bool {
        false
    }

    fn id(&self) -> &'static str {
        "acacia::volumetric"
    }

    fn name(&self) -> &str {
        "Volumetric Lighting"
    }

    fn description(&self) -> &str {
        "Froxel-based volumetric fog and god rays"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Buffer("light_buffer".into()),
            PipelineSlot::Color("hdr".into()),
            PipelineSlot::Depth("depth".into()),
        ]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }

    fn warm(&self, world: &World, _path: acacia_render::feature::RenderingPath) -> Result<(), String> {
        self.warm_pipelines(world)
    }

    volumetric_build!();

    fn is_active(&self) -> bool {
        self.config.enabled
    }
}

#[cfg(test)]
#[path = "tests/volumetric/mod.rs"]
mod tests;
