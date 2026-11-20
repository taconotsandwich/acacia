//! Resolve of a multisampled depth attachment into its single-sampled
//! companion, for the passes that sample what multisampled passes drew.
//!
//! A render pass resolves its multisampled colour attachments into their
//! companions, but has no portable resolve for depth. So before a pass
//! samples a multisampled depth that a pass drew into since the last
//! resolve, the graph draws one: a fullscreen triangle writing each pixel's
//! nearest sample as that pixel's depth. The [`MOTION`] drawn against that
//! depth resolves with it, taking the nearest sample's motion, so a pixel
//! moves with the surface it shows.

mod packed;
mod warmup;
use packed::PackedResolveGpu;

use std::collections::HashMap;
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

use crate::allocator::{SampleResolve, is_multisampled_motion, sample_resolve};
use crate::graph::RenderGraph;
use crate::motion::MOTION;
use crate::pass::PassId;
use crate::resource::VirtualResourceId;

/// The shader variant set the resolve draws with.
pub(crate) const DEPTH_RESOLVE_SHADER: &str = "depth_resolve";

/// The define of the variant that also resolves [`MOTION`].
pub(crate) const MOTION_DEFINE: &str = "MOTION";
pub(crate) const NEAREST_ALPHA_DEFINE: &str = "NEAREST_ALPHA";

/// A resolve the graph draws before the pass at `position` in its pass
/// order: of the multisampled `depth`, and of the multisampled `motion` when
/// a pass drew motion since the last resolve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DepthResolve {
    pub(crate) position: usize,
    pub(crate) depth: VirtualResourceId,
    pub(crate) motion: Option<VirtualResourceId>,
    /// An integer target resolved independently from the same nearest sample.
    pub(crate) companion: Option<VirtualResourceId>,
    /// Raw model source for a classified float-alpha companion.
    pub(crate) alpha_model: Option<VirtualResourceId>,
}

/// A multisampled texture and the single-sampled one it resolves into.
#[derive(Clone, Copy)]
pub(crate) struct ResolvePair<'a> {
    pub(crate) source: &'a Texture,
    pub(crate) target: &'a Texture,
    pub(crate) format: TextureFormat,
}

/// One variant of the resolve shader and the layouts it binds.
struct ResolveShader {
    bind_group_layout: BindGroupLayout,
    pipeline_layout: PipelineLayout,
    shader: ShaderModule,
}

impl ResolveShader {
    fn new(
        gpu: &GpuDevice,
        package: &ShaderArtifactPackage,
        companion: Option<TextureSampleType>,
        material_alpha: bool,
    ) -> Result<Self, GpuError> {
        let texture = |binding, sample_type| BindGroupLayoutEntry {
            binding,
            visibility: ShaderStages::FRAGMENT,
            ty: BindingType::Texture {
                sample_type,
                view_dimension: TextureViewDimension::D2,
                multisampled: true,
            },
            count: None,
        };
        let entries = [
            texture(0, TextureSampleType::Depth),
            texture(1, companion.unwrap_or(TextureSampleType::Uint)),
            texture(2, TextureSampleType::Uint),
        ];
        let bind_group_layout = gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("acacia.depth_resolve.layout"),
            entries: &entries[..if material_alpha {
                3
            } else if companion.is_some() {
                2
            } else {
                1
            }],
        })?;
        let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("acacia.depth_resolve.pipeline_layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        })?;
        let shader = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("acacia.depth_resolve.shader"),
            package,
        })?;
        Ok(Self {
            bind_group_layout,
            pipeline_layout,
            shader,
        })
    }
}

/// The GPU objects that resolve multisampled depth, with one pipeline per
/// depth format and motion format.
pub struct DepthResolveGpu {
    depth: ResolveShader,
    motion: ResolveShader,
    companion: ResolveShader,
    nearest_alpha: ResolveShader,
    packed: Option<PackedResolveGpu>,
    pipelines: Mutex<HashMap<(TextureFormat, Option<TextureFormat>), RenderPipeline>>,
}

impl Resource for DepthResolveGpu {}

impl DepthResolveGpu {
    /// Builds the resolve from the packages of the depth-only variant and
    /// of the variant that also resolves motion.
    pub fn new(
        gpu: &GpuDevice,
        depth: &ShaderArtifactPackage,
        motion: &ShaderArtifactPackage,
        nearest_alpha: &ShaderArtifactPackage,
    ) -> Result<Self, GpuError> {
        Ok(Self {
            packed: None,
            depth: ResolveShader::new(gpu, depth, None, false)?,
            motion: ResolveShader::new(
                gpu,
                motion,
                Some(TextureSampleType::Float { filterable: false }),
                false,
            )?,
            companion: ResolveShader::new(gpu, depth, Some(TextureSampleType::Uint), false)?,
            nearest_alpha: ResolveShader::new(
                gpu,
                nearest_alpha,
                Some(TextureSampleType::Float { filterable: false }),
                true,
            )?,
            pipelines: Mutex::new(HashMap::new()),
        })
    }

    /// Records into `encoder`, for each of the `layers` array layers, a
    /// pass writing the nearest of each pixel's samples in the multisampled
    /// `depth` source as that pixel's depth in its single-sampled target,
    /// and that sample's `motion`, if given, as the pixel's motion.
    pub(crate) fn record(
        &self,
        gpu: &GpuDevice,
        encoder: &mut CommandEncoder,
        depth: ResolvePair<'_>,
        motion: Option<ResolvePair<'_>>,
        layers: u32,
    ) -> Result<(), GpuError> {
        let pipeline = self.pipeline(gpu, depth.format, motion.map(|motion| motion.format))?;
        let resolve = if motion.is_some() {
            &self.motion
        } else {
            &self.depth
        };
        for layer in 0..layers {
            let layer_view = |aspect| TextureViewDescriptor {
                dimension: Some(TextureViewDimension::D2),
                aspect,
                base_array_layer: layer,
                array_layer_count: Some(1),
                ..Default::default()
            };
            let depth_source = depth
                .source
                .create_view(&layer_view(TextureAspect::DepthOnly));
            let motion_views = motion.map(|motion| {
                (
                    motion.source.create_view(&layer_view(TextureAspect::All)),
                    motion.target.create_view(&layer_view(TextureAspect::All)),
                )
            });
            let mut entries = vec![BindGroupEntry {
                binding: 0,
                resource: BindingResource::TextureView(&depth_source),
            }];
            if let Some((source, _)) = &motion_views {
                entries.push(BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(source),
                });
            }
            let bind_group = gpu.create_bind_group(&BindGroupDescriptor {
                label: Some("acacia.depth_resolve.bind_group"),
                layout: &resolve.bind_group_layout,
                entries: &entries,
            })?;
            let depth_target = depth.target.create_view(&layer_view(TextureAspect::All));
            // The triangle covers every pixel, so nothing is loaded.
            let color_attachments: Vec<_> = motion_views
                .iter()
                .map(|(_, target)| {
                    Some(RenderPassColorAttachment {
                        view: target,
                        depth_slice: None,
                        resolve_target: None,
                        ops: Operations {
                            load: LoadOp::Clear(Color::TRANSPARENT),
                            store: StoreOp::Store,
                        },
                    })
                })
                .collect();
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("acacia.depth_resolve"),
                color_attachments: &color_attachments,
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: &depth_target,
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

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn record_companion(
        &self,
        gpu: &GpuDevice,
        encoder: &mut CommandEncoder,
        depth: &Texture,
        source: &Texture,
        target: &Texture,
        format: TextureFormat,
        model: Option<&Texture>,
        packed: Option<crate::resource::PackedColorKind>,
        layers: u32,
    ) -> Result<(), GpuError> {
        if let Some(kind) = packed {
            return self
                .packed
                .as_ref()
                .ok_or_else(|| GpuError::Command("packed carrier resolver unavailable".into()))?
                .record(
                    gpu, encoder, depth, source, target, format, kind, model, layers,
                );
        }
        let pipeline = self.pipeline(gpu, format, None)?;
        let model = if format.sample_class(TextureAspect::All)
            == Some(acacia_gpu::TextureSampleClass::Float)
        {
            Some(model.ok_or_else(|| {
                GpuError::Command("material alpha resolve needs its raw model source".into())
            })?)
        } else {
            None
        };
        let resolve = if format.sample_class(TextureAspect::All)
            == Some(acacia_gpu::TextureSampleClass::Float)
        {
            &self.nearest_alpha
        } else {
            &self.companion
        };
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
            let model = model.map(|model| model.create_view(&layer_view(TextureAspect::All)));
            let mut entries = vec![
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&depth),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(&source),
                },
            ];
            if let Some(model) = &model {
                entries.push(BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::TextureView(model),
                });
            }
            let bind_group = gpu.create_bind_group(&BindGroupDescriptor {
                label: Some("acacia.depth_resolve.companion_bind_group"),
                layout: &resolve.bind_group_layout,
                entries: &entries,
            })?;
            let target = target.create_view(&layer_view(TextureAspect::All));
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("acacia.depth_resolve.companion"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &target,
                    depth_slice: None,
                    resolve_target: None,
                    // A float companion keeps the native RGB resolve and overwrites alpha alone.
                    ops: Operations {
                        load: if format.sample_class(TextureAspect::All)
                            == Some(acacia_gpu::TextureSampleClass::Float)
                        {
                            LoadOp::Load
                        } else {
                            LoadOp::Clear(Color::TRANSPARENT)
                        },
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

    fn pipeline(
        &self,
        gpu: &GpuDevice,
        format: TextureFormat,
        motion_format: Option<TextureFormat>,
    ) -> Result<RenderPipeline, GpuError> {
        let mut pipelines = self.pipelines.lock().unwrap();
        if let Some(pipeline) = pipelines.get(&(format, motion_format)) {
            return Ok(pipeline.clone());
        }
        let is_depth = format.has_depth_aspect();
        let resolve = if !is_depth
            && format.sample_class(TextureAspect::All)
                == Some(acacia_gpu::TextureSampleClass::Float)
        {
            &self.nearest_alpha
        } else if !is_depth {
            &self.companion
        } else if motion_format.is_some() {
            &self.motion
        } else {
            &self.depth
        };
        let targets: Vec<_> = motion_format
            .or_else(|| (!is_depth).then_some(format))
            .into_iter()
            .map(|format| {
                Some(ColorTargetState {
                    format,
                    blend: None,
                    write_mask: if !is_depth
                        && format.sample_class(TextureAspect::All)
                            == Some(acacia_gpu::TextureSampleClass::Float)
                    {
                        ColorWrites::ALPHA
                    } else {
                        ColorWrites::ALL
                    },
                })
            })
            .collect();
        let pipeline = gpu.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("acacia.depth_resolve"),
            layout: Some(&resolve.pipeline_layout),
            vertex: VertexState {
                module: &resolve.shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: PipelineCompilationOptions::default(),
            },
            fragment: Some(FragmentState {
                module: &resolve.shader,
                entry_point: Some(if is_depth { "fs_main" } else { "fs_companion" }),
                targets: &targets,
                compilation_options: PipelineCompilationOptions::default(),
            }),
            primitive: PrimitiveState::default(),
            depth_stencil: is_depth.then(|| DepthStencilState {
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
        pipelines.insert((format, motion_format), pipeline.clone());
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
        let package = |defines: &[&str]| {
            let defines = defines.iter().map(|define| define.to_string()).collect();
            shaders
                .library()
                .package(&VariantKey::new(DEPTH_RESOLVE_SHADER, defines))
                .ok()
        };
        let (Some(depth), Some(motion), Some(nearest_alpha)) = (
            package(&[]),
            package(&[MOTION_DEFINE]),
            package(&[NEAREST_ALPHA_DEFINE]),
        ) else {
            return;
        };
        match DepthResolveGpu::new(&gpu, depth, motion, nearest_alpha) {
            Ok(mut resolve) => {
                resolve.packed = match PackedResolveGpu::new(&gpu, shaders.library()) {
                    Ok(packed) => Some(packed),
                    Err(error) => {
                        tracing::error!("packed carrier resolve unavailable: {error}");
                        return;
                    }
                };
                resolve
            }
            Err(error) => {
                tracing::error!("multisampled depth resolve unavailable: {error}");
                return;
            }
        }
    };
    world.insert_resource(resolve);
}

/// Where the graph resolves its multisampled depth, in pass order: before
/// each pass that samples a multisampled depth some pass drew into since it
/// was last resolved, or the multisampled [`MOTION`] some pass drew against
/// that depth since then. A pass that samples the depth it also draws over
/// samples the resolve of what the passes before it drew.
pub(crate) fn plan_depth_resolves(graph: &RenderGraph, pass_order: &[PassId]) -> Vec<DepthResolve> {
    let motion = graph
        .resource_names
        .get(MOTION)
        .copied()
        .filter(|&motion| is_multisampled_motion(graph, motion));
    let mut resolves = Vec::new();
    for index in 0..graph.resources.len() {
        let depth = VirtualResourceId(index as u32);
        if sample_resolve(graph, depth) != Some(SampleResolve::NearestDepth) {
            continue;
        }
        let (mut depth_drawn, mut motion_drawn) = (false, false);
        for (position, pass) in pass_order.iter().enumerate() {
            let pass = &graph.passes[pass.0 as usize];
            let samples = |resource: VirtualResourceId| pass.sampled.contains(&resource);
            if (depth_drawn && samples(depth)) || (motion_drawn && motion.is_some_and(samples)) {
                resolves.push(DepthResolve {
                    position,
                    depth,
                    motion: motion.filter(|_| motion_drawn),
                    companion: None,
                    alpha_model: None,
                });
                (depth_drawn, motion_drawn) = (false, false);
            }
            if pass.depth_output == Some(depth) {
                depth_drawn = true;
                motion_drawn |= motion.is_some_and(|motion| pass.color_outputs.contains(&motion));
            }
        }
    }
    // Material companions use their producer's raw inputs. Changed inputs
    // invalidate the prior result even when the colour itself was not drawn.
    let default_depth = graph.resource_names.get("depth").copied();
    for index in 0..graph.resources.len() {
        let resource = VirtualResourceId(index as u32);
        if Some(resource) == motion
            || !matches!(
                sample_resolve(graph, resource),
                Some(SampleResolve::NearestSample | SampleResolve::AverageWithNearestAlpha)
            )
        {
            continue;
        }
        let inputs = graph.resources[index].packed_alpha;
        let packed = graph.resources[index].packed_color;
        let extra = inputs
            .map(|inputs| inputs.model)
            .or_else(|| packed.and_then(|inputs| inputs.normal));
        let Some(depth) = inputs
            .map(|inputs| inputs.depth)
            .or_else(|| packed.map(|inputs| inputs.depth))
            .or(default_depth)
        else {
            continue;
        };
        let mut drawn = false;
        for (position, &pass_id) in pass_order.iter().enumerate() {
            let pass = &graph.passes[pass_id.0 as usize];
            if drawn && pass.sampled.contains(&resource) {
                resolves.push(DepthResolve {
                    position,
                    depth,
                    motion: None,
                    companion: Some(resource),
                    alpha_model: extra,
                });
                drawn = false;
            }
            drawn |= [Some(resource), Some(depth), extra]
                .into_iter()
                .flatten()
                .any(|input| graph.resources[input.0 as usize].writers.contains(&pass_id));
        }
    }
    resolves.sort_unstable_by_key(|resolve| resolve.position);
    resolves
}

#[cfg(test)]
#[path = "tests/depth_resolve/mod.rs"]
mod tests;
