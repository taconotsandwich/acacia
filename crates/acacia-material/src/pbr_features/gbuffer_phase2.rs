//! Two-phase Deferred G-buffer split around the mid-frame HiZ pyramid rebuild.

use std::sync::{Arc, Mutex};

use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, ComputePipeline, ComputePipelineDescriptor,
    PipelineCompilationOptions, PipelineLayoutDescriptor, ShaderArtifactPackage, ShaderModuleDescriptor,
};
use acacia_gpu::{GpuDevice, GpuError, StreamedBuffer};
use acacia_render::RenderPassEvent;
use acacia_render::engine::RhiRenderGraph;
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferUsages, ShaderStages, StorageTextureAccess,
    TextureAspect, TextureFormat, TextureSampleType, TextureViewDescriptor, TextureViewDimension,
};
use acacia_shader::ShaderVariantCache;

use crate::opaque_batches::compact::{CachedCompactPipeline, warm_opaque_compaction_pipeline};
use crate::opaque_batches::hiz_cull::add_hiz_phase2_compaction_passes;
use crate::pbr::PbrPass;

use super::gbuffer::declare_gbuffer_attachments;
use super::*;

fn build_depth_copy_pipeline(
    gpu: &GpuDevice,
    shader_package: &ShaderArtifactPackage,
) -> Result<(BindGroupLayout, ComputePipeline), GpuError> {
    let bind_group_layout = gpu.create_bind_group_layout(
        &BindGroupLayoutDescriptor::new(vec![
            BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Depth,
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 1,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::StorageTexture {
                    access: StorageTextureAccess::WriteOnly,
                    format: TextureFormat::R32Float,
                    view_dimension: TextureViewDimension::D2,
                },
                count: None,
            },
        ])
        .with_label("hiz_depth_copy_bgl"),
    )?;
    let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some("hiz_depth_copy_layout"),
        bind_group_layouts: &[Some(&bind_group_layout)],
        immediate_size: 0,
    })?;
    let shader_module = gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some("hiz_depth_copy_shader"),
        package: shader_package,
    })?;
    let pipeline = gpu.create_compute_pipeline(&ComputePipelineDescriptor {
        label: Some("hiz_depth_copy_pipeline"),
        layout: Some(&pipeline_layout),
        module: &shader_module,
        entry_point: Some("cs_main"),
        compilation_options: PipelineCompilationOptions::default(),
        cache: None,
    })?;
    Ok((bind_group_layout, pipeline))
}

pub(super) fn warm_depth_copy_pipeline(world: &World) -> Result<(), acacia_render::PipelineWarmupError> {
    let Some(gpu) = world.get_resource::<GpuDevice>() else {
        return Ok(());
    };
    let Some(cache) = world.get_resource::<ShaderVariantCache>() else {
        return Ok(());
    };
    let Ok(package) = crate::shader_package::fixed(cache.library(), "depth_copy") else {
        return Ok(());
    };
    build_depth_copy_pipeline(&gpu, &package)?;
    Ok(())
}

/// Add a compute pass that copies single-sampled `depth` into `depth_linear`
/// for HiZ pyramid construction without claiming SSR's `DepthCopy` producer slot.
pub(super) fn add_depth_copy_compute_pass(graph: &mut RhiRenderGraph, world: &World, pass_name: &'static str) {
    let vp_width = graph.viewport_width();
    let vp_height = graph.viewport_height();
    let shader_package = world
        .get_resource::<ShaderVariantCache>()
        .and_then(|cache| crate::shader_package::fixed(cache.library(), "depth_copy").ok());

    graph.add_compute_pass(pass_name, |b| {
        let source_id = b.read("depth");
        let depth_id = b.write_color("depth_linear", TextureFormat::R32Float);
        b.set_compute_execute(move |ctx, res| {
            let Some(source_handle) = res.allocations.texture_handle(source_id) else {
                return;
            };
            let Some(depth_handle) = res.allocations.texture_handle(depth_id) else {
                return;
            };
            let Ok(source) = res.textures.texture(source_handle) else {
                return;
            };
            let source_view = source.create_view(&TextureViewDescriptor {
                label: Some("hiz_depth_copy_source_view".into()),
                aspect: TextureAspect::DepthOnly,
                ..Default::default()
            });
            let Ok(depth_view) = res.textures.view(depth_handle) else {
                return;
            };
            let Some(shader_package) = shader_package.as_ref() else {
                return;
            };
            let Ok((bind_group_layout, pipeline)) = build_depth_copy_pipeline(res.gpu, shader_package) else {
                return;
            };
            let Ok(bind_group) = res.gpu.create_bind_group(&BindGroupDescriptor {
                lifetime: acacia_rhi::BindGroupLifetime::Transient,
                label: Some("hiz_depth_copy_bg"),
                layout: &bind_group_layout,
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: BindingResource::TextureView(&source_view),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: BindingResource::TextureView(depth_view),
                    },
                ],
            }) else {
                return;
            };
            let pass = ctx.pass();
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(vp_width.div_ceil(8), vp_height.div_ceil(8), 1);
        });
    });
}

/// Copies phase-1 Deferred scene depth into `depth_linear` so `AcaciaHiZBuildFeature`
/// can rebuild the max-depth occlusion pyramid before [`AcaciaGBufferPhase2Feature`].
#[derive(Default)]
pub(crate) struct AcaciaPhase1DepthCopyFeature;

impl AcaciaRenderFeature for AcaciaPhase1DepthCopyFeature {
    fn in_capture(&self) -> bool {
        false
    }

    fn id(&self) -> &'static str {
        "acacia::phase1_depth_copy"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::GBuffer)
    }

    fn order(&self) -> i32 {
        100
    }

    fn rendering_paths(&self) -> RenderingPaths {
        RenderingPaths::only(RenderingPath::Deferred)
    }

    fn name(&self) -> &str {
        "Phase-1 Depth Copy"
    }

    fn description(&self) -> &str {
        "Copies phase-1 G-buffer depth into depth_linear before the mid-frame HiZ rebuild"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            if graph.sample_count() > 1 || !graph.has_resource("depth") {
                return;
            }
            add_depth_copy_compute_pass(graph, world, "depth_copy_phase1");
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaPhase1DepthCopyFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Depth("depth".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("depth_linear".into())]
    }

    fn warm(&self, world: &World, _path: RenderingPath) -> Result<(), acacia_render::PipelineWarmupError> {
        warm_depth_copy_pipeline(world)
    }

    fn required_by(&self) -> RenderingPaths {
        RenderingPaths::only(RenderingPath::Deferred)
    }
}

/// Phase-2 Deferred G-buffer pass running after the mid-frame HiZ rebuild to
/// persist HiZ history and draw phase-1 disocclusions into loaded G-buffer targets.
pub(crate) struct AcaciaGBufferPhase2Feature {
    hiz_params_stream: StreamedBuffer,
    compact_params_stream: StreamedBuffer,
    templates_stream: StreamedBuffer,
    pipeline: Arc<Mutex<Option<Arc<CachedCompactPipeline>>>>,
}

impl Default for AcaciaGBufferPhase2Feature {
    fn default() -> Self {
        Self {
            hiz_params_stream: StreamedBuffer::new(
                "opaque_hiz_phase2_params",
                BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            ),
            compact_params_stream: StreamedBuffer::new(
                "opaque_compact_phase2_params",
                BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            ),
            templates_stream: StreamedBuffer::new(
                "opaque_compact_phase2_templates",
                BufferUsages::COPY_DST | BufferUsages::COPY_SRC,
            ),
            pipeline: Arc::new(Mutex::new(None)),
        }
    }
}

impl AcaciaRenderFeature for AcaciaGBufferPhase2Feature {
    fn in_capture(&self) -> bool {
        false
    }

    fn id(&self) -> &'static str {
        "acacia::gbuffer_phase2"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::GBuffer)
    }

    fn order(&self) -> i32 {
        300
    }

    fn rendering_paths(&self) -> RenderingPaths {
        RenderingPaths::only(RenderingPath::Deferred)
    }

    fn name(&self) -> &str {
        "GBuffer Phase 2"
    }

    fn description(&self) -> &str {
        "Re-culls phase-1 HiZ rejections and draws disoccluded geometry into the G-buffer"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let has_phase2_draws = add_hiz_phase2_compaction_passes(
                graph,
                world,
                &self.hiz_params_stream,
                &self.compact_params_stream,
                &self.templates_stream,
                &self.pipeline,
            );
            if !has_phase2_draws {
                return;
            }

            let depth_format = world
                .get_resource::<RenderTargetSettings>()
                .map(|settings| *settings)
                .unwrap_or_default()
                .depth_format;

            graph.add_pass("gbuffer_phase2", |b| {
                acacia_render3d::depend_on_skinned_deformation(b);
                let phase2_buffers = crate::opaque_batches::draw::declare_opaque_phase2_reads(b);
                declare_gbuffer_attachments(b, depth_format);
                b.set_execute_with_world(move |ctx, world, res| {
                    let Some(pipeline_res) = world.get_resource::<PbrPipelineRes>() else {
                        return;
                    };
                    let Some(camera_ub) = world.get_resource::<CameraUniformBuffer>() else {
                        return;
                    };
                    let Ok(camera_bg) = res.bind_groups.get_group(camera_ub.bind_group) else {
                        return;
                    };
                    let pass = ctx.pass();
                    pass.set_bind_group(0, camera_bg, &[]);
                    pass.set_bind_group(1, &pipeline_res.empty_bg, &[]);
                    let _ = super::draw_pbr_opaque_buckets(
                        pass,
                        world,
                        res,
                        &pipeline_res,
                        super::PbrBucketPass::without_cookies(PbrPass::GBuffer),
                        &mut LightingGroups::default(),
                        phase2_buffers,
                        &[crate::OpaqueBucket::GBuffer],
                    );
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaGBufferPhase2Feature {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Buffer("hiz_pyramid".into()),
            PipelineSlot::Color("albedo".into()),
            PipelineSlot::Color("normal".into()),
            PipelineSlot::Color("metallic_roughness".into()),
            PipelineSlot::Color("emissive".into()),
            PipelineSlot::Color("model".into()),
            PipelineSlot::Depth("depth".into()),
        ]
    }

    fn warm(&self, world: &World, _path: RenderingPath) -> Result<(), acacia_render::PipelineWarmupError> {
        warm_opaque_compaction_pipeline(world)
    }

    fn required_by(&self) -> RenderingPaths {
        RenderingPaths::only(RenderingPath::Deferred)
    }
}
