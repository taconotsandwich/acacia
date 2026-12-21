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

mod build;
mod integrate;
mod pipelines;
mod resources;
mod uniforms;
mod warmup;

use acacia_core::{SettingBlock, SettingSchema};
use acacia_render::config::FeatureSettingError;
use acacia_render::config::settings::{setting_u32, u32_field};
use std::sync::Arc;

use acacia_ecs::World;
use acacia_gpu::StreamedBuffer;
use acacia_render::RenderPassEvent;
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot};
use acacia_rhi::BufferUsages;

use crate::VolumetricConfig;
use crate::pipeline_cache::PostPipelineCell;

use self::pipelines::{VolumetricClusterParamsPipeline, VolumetricIntegratePipeline, VolumetricScatterPipeline};

/// Froxel-based volumetric fog and god rays.
///
/// Scatters the lights into a froxel grid, integrates it into a volume along
/// each view ray, and fogs the lit scene in `hdr` by each pixel's depth, on
/// every rendering path that lights `hdr` and writes `depth`.
pub struct AcaciaVolumetricFeature {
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

impl AcaciaVolumetricFeature {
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

impl Default for AcaciaVolumetricFeature {
    fn default() -> Self {
        Self::new()
    }
}

impl AcaciaRenderFeature for AcaciaVolumetricFeature {
    fn in_capture(&self) -> bool {
        false
    }

    fn id(&self) -> &'static str {
        "acacia::volumetric"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::AfterOpaques)
    }

    fn order(&self) -> i32 {
        100
    }

    fn name(&self) -> &str {
        "Volumetric Fog"
    }

    fn description(&self) -> &str {
        "Froxel-based volumetric fog and god rays"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            self.build_passes(graph, world);
        });
    }

    fn is_active(&self) -> bool {
        self.config.enabled
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaVolumetricFeature {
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

    fn warm(
        &self,
        world: &World,
        _path: acacia_render::feature::RenderingPath,
    ) -> Result<(), acacia_render::PipelineWarmupError> {
        self.warm_pipelines(world)
    }

    fn settings_schema(&self) -> SettingSchema {
        SettingSchema::new(
            self.id().to_owned(),
            vec![
                u32_field("grid_width", 160, 1, Some(256)),
                u32_field("grid_height", 90, 1, Some(256)),
                u32_field("depth_slices", 64, 1, Some(256)),
            ],
        )
        .expect("volumetric settings schema")
    }

    fn apply_settings(&mut self, settings: &SettingBlock) -> Result<(), FeatureSettingError> {
        self.config = VolumetricConfig {
            grid_size: glam::UVec3::new(
                setting_u32(settings, "grid_width")?,
                setting_u32(settings, "grid_height")?,
                setting_u32(settings, "depth_slices")?,
            ),
            enabled: true,
        };
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests/volumetric/mod.rs"]
mod tests;
