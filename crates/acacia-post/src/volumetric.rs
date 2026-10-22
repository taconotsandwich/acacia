//! Froxel-based volumetric lighting feature.
//!
//! Three passes are registered in the render graph:
//!
//! 1. `"volumetric_scatter"` – scatters light contributions into a 3D froxel
//!    grid buffer (`vec4<f32>` per cell: RGB = inscattered light, A = extinction).
//! 2. `"volumetric_integrate"` – integrates each froxel column front to back
//!    into `"volumetric_volume"`, a grid-sized Rgba16Float volume texture whose
//!    slice z holds the fog from the eye to that slice's far edge.
//! 3. `"volumetric_apply"` – samples the volume at each pixel's depth and
//!    blends the fog over the lit scene in `"hdr"`.

use std::sync::Arc;

use acacia_ecs::World;
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, Buffer, BufferBindingType,
    BufferInitDescriptor, ColorTargetState, ComputePipeline, ComputePipelineDescriptor, FilterMode,
    FragmentState, PipelineCompilationOptions, PipelineLayoutDescriptor, RenderPipeline,
    RenderPipelineDescriptor, Sampler, SamplerBindingType, SamplerDescriptor,
    ShaderModuleDescriptor, StorageTextureAccess, TextureDescriptor, TextureSampleType,
    TextureView, TextureViewDescriptor, TextureViewDimension, VertexState,
};
use acacia_gpu::{
    BlendComponent, BlendFactor, BlendOperation, BlendState, BufferUsages, ColorWrites,
    CompareFunction, Extent3d, GpuDevice, GpuError, MultisampleState, PrimitiveState,
    PrimitiveTopology, ShaderArtifactPackage, ShaderStages, StreamedBuffer, TextureDimension,
    TextureFormat, TextureUsages,
};
use acacia_light3d::shadow::ShadowUniformBuffer;
use acacia_render::camera::CurrentRenderCameraOutput;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::{RenderTargetSettings, ResourceSizing};
use acacia_render3d::render_camera3d;
use glam::{Mat4, UVec3, Vec2};

mod uniforms;
use uniforms::*;

use crate::pipeline_cache::{PostPipelineCell, PostPipelineKey};
use crate::VolumetricConfig;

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
    apply_params: StreamedBuffer,
    // Each pipeline is built on the first frame that needs it.
    cluster_params: Arc<PostPipelineCell<VolumetricClusterParamsPipeline>>,
    scatter: Arc<PostPipelineCell<VolumetricScatterPipeline>>,
    scatter_clustered: Arc<PostPipelineCell<VolumetricScatterPipeline>>,
    integrate: Arc<PostPipelineCell<VolumetricIntegratePipeline>>,
    apply: Arc<PostPipelineCell<VolumetricApplyPipeline>>,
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
            apply_params: uniform("volumetric_apply_params"),
            cluster_params: PostPipelineCell::new(),
            scatter: PostPipelineCell::new(),
            scatter_clustered: PostPipelineCell::new(),
            integrate: PostPipelineCell::new(),
            apply: PostPipelineCell::new(),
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
include!("volumetric/apply.rs");
include!("volumetric/build.rs");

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

    volumetric_build!();

    fn is_active(&self) -> bool {
        self.config.enabled
    }
}

#[cfg(test)]
#[path = "tests/volumetric/mod.rs"]
mod tests;
