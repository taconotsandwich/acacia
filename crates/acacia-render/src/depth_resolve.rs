//! Resolve of a multisampled depth attachment, and of the integer colour
//! attachments drawn beside it, into their single-sampled companions, for
//! the passes that sample what multisampled passes drew.
//!
//! A render pass resolves its multisampled float colour attachments into
//! their companions, but has no portable resolve for depth and none at all
//! for integer colour. So before a pass samples a multisampled depth or
//! integer target that a pass drew into since the last resolve, the graph
//! draws one: a fullscreen triangle writing each pixel's nearest depth
//! sample as that pixel's depth, or the integer value of that sample.

use std::collections::{BTreeSet, HashMap};
use std::sync::Mutex;

use acacia_ecs::{Resource, World};
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, ColorTargetState, CommandEncoder,
    DepthStencilState, FragmentState, LoadOp, Operations, PipelineCompilationOptions,
    PipelineLayout, PipelineLayoutDescriptor, RenderPassColorAttachment,
    RenderPassDepthStencilAttachment, RenderPassDescriptor, RenderPipeline,
    RenderPipelineDescriptor, ShaderModule, ShaderModuleDescriptor, StoreOp, Texture,
    TextureViewDescriptor, VertexState,
};
use acacia_gpu::{
    Color, ColorWrites, CompareFunction, GpuDevice, GpuError, MultisampleState, PrimitiveState,
    ShaderArtifactPackage, ShaderStages, StencilState, TextureAspect, TextureFormat,
    TextureSampleType, TextureViewDimension,
};
use acacia_shader::{ShaderVariantCache, VariantKey};

use crate::allocator::{sample_resolve, SampleResolve};
use crate::graph::RenderGraph;
use crate::pass::PassId;
use crate::resource::VirtualResourceId;

/// The shader variant set the resolve draws with.
pub(crate) const DEPTH_RESOLVE_SHADER: &str = "depth_resolve";

/// The GPU objects that resolve multisampled depth and its integer
/// companions, with one pipeline per depth or companion format.
pub struct DepthResolveGpu {
    bind_group_layout: BindGroupLayout,
    pipeline_layout: PipelineLayout,
    companion_bind_group_layout: BindGroupLayout,
    companion_pipeline_layout: PipelineLayout,
    shader: ShaderModule,
    pipelines: Mutex<HashMap<TextureFormat, RenderPipeline>>,
}

impl Resource for DepthResolveGpu {}

impl DepthResolveGpu {
    pub fn new(gpu: &GpuDevice, shader: &ShaderArtifactPackage) -> Result<Self, GpuError> {
        let multisampled = |binding, sample_type| BindGroupLayoutEntry {
            binding,
            visibility: ShaderStages::FRAGMENT,
            ty: BindingType::Texture {
                sample_type,
                view_dimension: TextureViewDimension::D2,
                multisampled: true,
            },
            count: None,
        };
        let bind_group_layout = gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("acacia.depth_resolve.layout"),
            entries: &[multisampled(0, TextureSampleType::Depth)],
        })?;
        let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("acacia.depth_resolve.pipeline_layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        })?;
        let companion_bind_group_layout =
            gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
                label: Some("acacia.depth_resolve.companion_layout"),
                entries: &[
                    multisampled(0, TextureSampleType::Depth),
                    multisampled(1, TextureSampleType::Uint),
                ],
            })?;
        let companion_pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("acacia.depth_resolve.companion_pipeline_layout"),
            bind_group_layouts: &[Some(&companion_bind_group_layout)],
            immediate_size: 0,
        })?;
        let shader = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("acacia.depth_resolve.shader"),
            package: shader,
        })?;
        Ok(Self {
            bind_group_layout,
            pipeline_layout,
            companion_bind_group_layout,
            companion_pipeline_layout,
            shader,
            pipelines: Mutex::new(HashMap::new()),
        })
    }

    /// Records into `encoder`, for each of the `layers` array layers, a
    /// pass writing the nearest of each pixel's samples in the multisampled
    /// `source` as that pixel's depth in the single-sampled `target`, both
    /// of `format`.
    pub(crate) fn record(
        &self,
        gpu: &GpuDevice,
        encoder: &mut CommandEncoder,
        source: &Texture,
        target: &Texture,
        format: TextureFormat,
        layers: u32,
    ) -> Result<(), GpuError> {
        let pipeline = self.pipeline(gpu, format)?;
        for layer in 0..layers {
            let layer_view = |aspect| TextureViewDescriptor {
                dimension: Some(TextureViewDimension::D2),
                aspect,
                base_array_layer: layer,
                array_layer_count: Some(1),
                ..Default::default()
            };
            let source = source.create_view(&layer_view(TextureAspect::DepthOnly));
            let bind_group = gpu.create_bind_group(&BindGroupDescriptor {
                label: Some("acacia.depth_resolve.bind_group"),
                layout: &self.bind_group_layout,
                entries: &[BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&source),
                }],
            })?;
            let target = target.create_view(&layer_view(TextureAspect::All));
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("acacia.depth_resolve"),
                color_attachments: &[],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: &target,
                    // The triangle covers every pixel, so nothing is loaded.
                    depth_ops: Some(Operations {
                        load: LoadOp::Clear(1.0),
                        store: StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        Ok(())
    }

    /// Records into `encoder`, for each of the `layers` array layers, a
    /// pass writing, at each pixel of the single-sampled `target`, the
    /// value the multisampled integer `source` holds at the pixel's nearest
    /// sample in the multisampled `depth`, the first of equally near ones.
    /// `source` and `target` are of the integer `format`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn record_companion(
        &self,
        gpu: &GpuDevice,
        encoder: &mut CommandEncoder,
        depth: &Texture,
        source: &Texture,
        target: &Texture,
        format: TextureFormat,
        layers: u32,
    ) -> Result<(), GpuError> {
        let pipeline = self.pipeline(gpu, format)?;
        for layer in 0..layers {
            let layer_view = |aspect| TextureViewDescriptor {
                dimension: Some(TextureViewDimension::D2),
                aspect,
                base_array_layer: layer,
                array_layer_count: Some(1),
                ..Default::default()
            };
            let depth = depth.create_view(&layer_view(TextureAspect::DepthOnly));
            let source = source.create_view(&layer_view(TextureAspect::All));
            let bind_group = gpu.create_bind_group(&BindGroupDescriptor {
                label: Some("acacia.depth_resolve.companion_bind_group"),
                layout: &self.companion_bind_group_layout,
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: BindingResource::TextureView(&depth),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: BindingResource::TextureView(&source),
                    },
                ],
            })?;
            let target = target.create_view(&layer_view(TextureAspect::All));
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("acacia.depth_resolve.companion"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &target,
                    depth_slice: None,
                    resolve_target: None,
                    // The triangle covers every pixel, so nothing is loaded.
                    ops: Operations {
                        load: LoadOp::Clear(Color::TRANSPARENT),
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                ..Default::default()
            });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        Ok(())
    }

    /// The pipeline resolving into `format`: a depth resolve for a depth
    /// format, a companion resolve for an integer colour one.
    fn pipeline(&self, gpu: &GpuDevice, format: TextureFormat) -> Result<RenderPipeline, GpuError> {
        let mut pipelines = self.pipelines.lock().unwrap();
        if let Some(pipeline) = pipelines.get(&format) {
            return Ok(pipeline.clone());
        }
        let depth = format.has_depth_aspect();
        let companion_targets = [Some(ColorTargetState {
            format,
            blend: None,
            write_mask: ColorWrites::ALL,
        })];
        let pipeline = gpu.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("acacia.depth_resolve"),
            layout: Some(if depth {
                &self.pipeline_layout
            } else {
                &self.companion_pipeline_layout
            }),
            vertex: VertexState {
                module: &self.shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: PipelineCompilationOptions::default(),
            },
            fragment: Some(FragmentState {
                module: &self.shader,
                entry_point: Some(if depth { "fs_main" } else { "fs_companion" }),
                targets: if depth { &[] } else { &companion_targets },
                compilation_options: PipelineCompilationOptions::default(),
            }),
            primitive: PrimitiveState::default(),
            depth_stencil: depth.then(|| DepthStencilState {
                format,
                depth_write_enabled: Some(true),
                depth_compare: Some(CompareFunction::Always),
                stencil: StencilState::default(),
                bias: Default::default(),
            }),
            multisample: MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        })?;
        pipelines.insert(format, pipeline.clone());
        Ok(pipeline)
    }
}

/// Builds the [`DepthResolveGpu`] once the world has a device and shaders.
pub fn prepare_depth_resolve_gpu(world: &mut World) {
    if world.get_resource::<DepthResolveGpu>().is_some() {
        return;
    }
    let resolve = {
        let Some(gpu) = world.get_resource::<GpuDevice>() else {
            return;
        };
        let Some(shaders) = world.get_resource::<ShaderVariantCache>() else {
            return;
        };
        let key = VariantKey::new(DEPTH_RESOLVE_SHADER, BTreeSet::new());
        let Ok(package) = shaders.library().package(&key) else {
            return;
        };
        match DepthResolveGpu::new(&gpu, package) {
            Ok(resolve) => resolve,
            Err(error) => {
                tracing::error!("multisampled depth resolve unavailable: {error}");
                return;
            }
        }
    };
    world.insert_resource(resolve);
}

/// Where the graph resolves its multisampled depth and integer targets:
/// `(index in pass_order, resource)` for each pass that samples one some
/// pass drew into since it was last resolved, in pass order. A pass that
/// samples the depth it also draws over samples the resolve of what the
/// passes before it drew. An integer target takes the value of the nearest
/// sample in the depth as it stands when the target is resolved.
pub(crate) fn plan_depth_resolves(
    graph: &RenderGraph,
    pass_order: &[PassId],
) -> Vec<(usize, VirtualResourceId)> {
    let mut resolves = Vec::new();
    for index in 0..graph.resources.len() {
        let resource = VirtualResourceId(index as u32);
        if !matches!(
            sample_resolve(graph, resource),
            Some(SampleResolve::NearestDepth | SampleResolve::NearestSample)
        ) {
            continue;
        }
        let mut drawn = false;
        for (position, pass) in pass_order.iter().enumerate() {
            let pass = &graph.passes[pass.0 as usize];
            if drawn && pass.sampled.contains(&resource) {
                resolves.push((position, resource));
                drawn = false;
            }
            if pass.depth_output == Some(resource) || pass.color_outputs.contains(&resource) {
                drawn = true;
            }
        }
    }
    resolves.sort_unstable_by_key(|&(position, _)| position);
    resolves
}

#[cfg(test)]
#[path = "tests/depth_resolve/mod.rs"]
mod tests;
