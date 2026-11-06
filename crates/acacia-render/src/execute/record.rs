use acacia_ecs::World;
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureStore,
    api::{
        CommandBuffer, CommandEncoderDescriptor, ComputePassDescriptor, LoadOp, Operations,
        RenderPassColorAttachment, RenderPassDepthStencilAttachment, RenderPassDescriptor, StoreOp,
        TextureView, TextureViewDescriptor, TextureViewDimension,
    },
};
use smallvec::SmallVec;

use crate::allocator::{PhysicalResource, ResourceAllocations};
use crate::context::{ComputePassContext, RenderPassContext, RenderResources};
use crate::depth_resolve::{DepthResolve, DepthResolveGpu, ResolvePair};
use crate::graph::{
    ComputeExecuteFn, ComputeExecuteWithWorldFn, RenderExecuteFn, RenderExecuteWithWorldFn,
    RenderGraph,
};
use crate::pass::{PassId, PassKind};
use crate::resource::{VirtualResourceDesc, VirtualResourceId};

pub(super) enum PassCallbacks {
    Render {
        plain: Option<RenderExecuteFn>,
        world: Option<RenderExecuteWithWorldFn>,
    },
    Compute {
        plain: Option<ComputeExecuteFn>,
        world: Option<ComputeExecuteWithWorldFn>,
    },
}

pub(crate) struct PassJob {
    pass_id: PassId,
    callbacks: PassCallbacks,
    /// The multisampled depths to resolve before the pass samples them.
    depth_resolves: SmallVec<[DepthResolve; 1]>,
}

impl PassJob {
    pub(super) fn take(
        graph: &mut RenderGraph,
        pass_id: PassId,
        depth_resolves: SmallVec<[DepthResolve; 1]>,
    ) -> Self {
        let callbacks = match graph.passes[pass_id.0 as usize].kind {
            PassKind::Render => PassCallbacks::Render {
                plain: graph.render_callbacks.remove(&pass_id),
                world: graph.render_world_callbacks.remove(&pass_id),
            },
            PassKind::Compute => PassCallbacks::Compute {
                plain: graph.compute_callbacks.remove(&pass_id),
                world: graph.compute_world_callbacks.remove(&pass_id),
            },
        };
        Self {
            pass_id,
            callbacks,
            depth_resolves,
        }
    }
}

struct ColorAttachmentPlan {
    view_index: usize,
    resolve_index: Option<usize>,
    load: LoadOp<acacia_gpu::Color>,
    store: StoreOp,
}

struct DepthAttachmentPlan {
    view_index: usize,
    load: LoadOp<f32>,
    stencil_ops: Option<Operations<u32>>,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn record_pass(
    graph: &RenderGraph,
    job: PassJob,
    gpu: &GpuDevice,
    textures: &TextureStore,
    buffers: &BufferStore,
    pipelines: &PipelineCache,
    bind_groups: &BindGroupStore,
    samplers: &SamplerCache,
    allocations: &ResourceAllocations,
    depth_resolve: Option<&DepthResolveGpu>,
    world: &World,
) -> CommandBuffer {
    let pass_desc = &graph.passes[job.pass_id.0 as usize];
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some(&pass_desc.name),
    });
    if let Some(depth_resolve) = depth_resolve {
        for resolve in &job.depth_resolves {
            resolve_depth(
                graph,
                resolve,
                gpu,
                &mut encoder,
                textures,
                allocations,
                depth_resolve,
            );
        }
    }
    #[cfg(feature = "profiler-tracy")]
    let _cpu_span = acacia_profiler::tracy::scope(&pass_desc.name);

    let resources = RenderResources {
        gpu,
        buffers,
        textures,
        pipelines,
        bind_groups,
        samplers,
        allocations,
        resource_names: &graph.resource_names,
    };
    match job.callbacks {
        PassCallbacks::Render {
            plain,
            world: with_world,
        } => record_render_pass(
            graph,
            job.pass_id,
            &mut encoder,
            &resources,
            world,
            plain,
            with_world,
        ),
        PassCallbacks::Compute {
            plain,
            world: with_world,
        } => {
            let compute_pass = encoder.begin_compute_pass(&ComputePassDescriptor {
                label: Some(&pass_desc.name),
                ..Default::default()
            });
            let mut context = ComputePassContext::new(compute_pass);
            if let Some(callback) = plain {
                callback(&mut context, &resources);
            }
            if let Some(callback) = with_world {
                callback(&mut context, world, &resources);
            }
        }
    }

    encoder.finish()
}

/// Records the resolve of a multisampled depth, and the motion drawn
/// against it, into the single-sampled textures the pass samples.
fn resolve_depth(
    graph: &RenderGraph,
    resolve: &DepthResolve,
    gpu: &GpuDevice,
    encoder: &mut acacia_gpu::api::CommandEncoder,
    textures: &TextureStore,
    allocations: &ResourceAllocations,
    depth_resolve: &DepthResolveGpu,
) {
    let resource = &graph.resources[resolve.depth.0 as usize];
    let pair = |id: VirtualResourceId| {
        let (
            Some(&PhysicalResource::Texture {
                sampled,
                attachment: Some(multisampled),
                ..
            }),
            VirtualResourceDesc::Texture {
                format,
                depth_or_array_layers,
                ..
            },
        ) = (allocations.get(id), &graph.resources[id.0 as usize].desc)
        else {
            return None;
        };
        let pair = textures.texture(multisampled).and_then(|source| {
            Ok(ResolvePair {
                source,
                target: textures.texture(sampled)?,
                format: *format,
            })
        });
        Some((pair, *depth_or_array_layers))
    };
    let Some((depth, layers)) = pair(resolve.depth) else {
        return;
    };
    let motion = resolve.motion.and_then(pair).map(|(motion, _)| motion);
    let companion = resolve.companion.and_then(pair).map(|(pair, _)| pair);
    let model = resolve.alpha_model.and_then(pair).map(|(pair, _)| pair);
    let result = depth.and_then(|depth| {
        if let Some(companion) = companion {
            let companion = companion?;
            let model = model.transpose()?;
            return depth_resolve.record_companion(
                gpu,
                encoder,
                depth.source,
                companion.source,
                companion.target,
                companion.format,
                model.map(|model| model.source),
                resolve
                    .companion
                    .and_then(|id| graph.resources[id.0 as usize].packed_color)
                    .map(|inputs| inputs.kind),
                layers,
            );
        }
        let motion = motion.transpose()?;
        depth_resolve.record(gpu, encoder, depth, motion, layers)
    });
    if let Err(error) = result {
        tracing::error!(
            "resolving multisampled depth \"{}\" failed: {error}",
            resource.name
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn record_render_pass(
    graph: &RenderGraph,
    pass_id: PassId,
    encoder: &mut acacia_gpu::api::CommandEncoder,
    resources: &RenderResources<'_>,
    world: &World,
    callback: Option<RenderExecuteFn>,
    world_callback: Option<RenderExecuteWithWorldFn>,
) {
    let pass_desc = &graph.passes[pass_id.0 as usize];
    let mut attachment_views: SmallVec<[TextureView; 4]> = SmallVec::new();
    let mut color_plans: SmallVec<[ColorAttachmentPlan; 4]> = SmallVec::new();

    for &resource_id in &pass_desc.color_outputs {
        let Some(attachment_handle) = resources.allocations.attachment_handle(resource_id) else {
            continue;
        };
        let Ok(attachment_texture) = resources.textures.texture(attachment_handle) else {
            continue;
        };
        let load = graph.color_load(pass_id, resource_id);
        let view = attachment_texture.create_view(&TextureViewDescriptor::default());
        let view_index = attachment_views.len();
        attachment_views.push(view);
        // Only averaged color attachments resolve in the render pass.
        let resolve_index = resources
            .allocations
            .resolve_target_handle(resource_id)
            .and_then(|handle| {
                let texture = resources.textures.texture(handle).ok()?;
                let index = attachment_views.len();
                attachment_views.push(texture.create_view(&TextureViewDescriptor::default()));
                Some(index)
            });
        // Keep samples for later attachment loads, explicit multisample reads
        // and nearest-alpha resolution; ordinary readers need only the resolve.
        let store = if resolve_index.is_some()
            && !graph.next_color_writer_loads(pass_id, resource_id)
            && !graph.color_samples_needed_after(pass_id, resource_id)
        {
            StoreOp::Discard
        } else {
            StoreOp::Store
        };
        color_plans.push(ColorAttachmentPlan {
            view_index,
            resolve_index,
            load,
            store,
        });
    }

    let color_attachments: SmallVec<[Option<RenderPassColorAttachment<'_>>; 4]> = color_plans
        .iter()
        .map(|plan| {
            Some(RenderPassColorAttachment {
                view: &attachment_views[plan.view_index],
                depth_slice: None,
                resolve_target: plan.resolve_index.map(|index| &attachment_views[index]),
                ops: Operations {
                    load: plan.load,
                    store: plan.store,
                },
            })
        })
        .collect();

    let multiview = pass_desc.multiview;
    let multiview_mask =
        multiview.and_then(|config| std::num::NonZeroU32::new((1_u32 << config.layer_count) - 1));
    debug_assert!(multiview_mask.is_none() || resources.gpu.supports_multiview());
    debug_assert!(
        multiview.is_none_or(|config| {
            config.layer_count <= resources.gpu.max_multiview_view_count()
        })
    );

    let mut depth_views: SmallVec<[TextureView; 1]> = SmallVec::new();
    let depth_plan = pass_desc.depth_output.and_then(|resource_id| {
        let handle = resources.allocations.attachment_handle(resource_id)?;
        let texture = resources.textures.texture(handle).ok()?;
        let view = match multiview {
            Some(config) => texture.create_view(&TextureViewDescriptor {
                dimension: Some(TextureViewDimension::D2Array),
                base_array_layer: config.base_layer,
                array_layer_count: Some(config.layer_count),
                ..Default::default()
            }),
            None => texture.create_view(&match pass_desc.depth_layer {
                Some(layer) => TextureViewDescriptor {
                    dimension: Some(TextureViewDimension::D2),
                    base_array_layer: layer,
                    array_layer_count: Some(1),
                    ..Default::default()
                },
                None => TextureViewDescriptor::default(),
            }),
        };
        let view_index = depth_views.len();
        depth_views.push(view);
        Some(DepthAttachmentPlan {
            view_index,
            load: graph.depth_load(pass_id, resource_id),
            stencil_ops: pass_desc.stencil_config.as_ref().map(|config| Operations {
                load: config.load,
                store: config.store,
            }),
        })
    });
    let depth_attachment = depth_plan
        .as_ref()
        .map(|plan| RenderPassDepthStencilAttachment {
            view: &depth_views[plan.view_index],
            depth_ops: Some(Operations {
                load: plan.load,
                store: StoreOp::Store,
            }),
            stencil_ops: plan.stencil_ops,
        });

    let render_pass = encoder.begin_render_pass(&RenderPassDescriptor {
        label: Some(&pass_desc.name),
        color_attachments: &color_attachments,
        depth_stencil_attachment: depth_attachment,
        multiview_mask,
        ..Default::default()
    });
    let mut context = RenderPassContext::new(render_pass);
    if let Some(callback) = callback {
        callback(&mut context, resources);
    }
    if let Some(callback) = world_callback {
        callback(&mut context, world, resources);
    }
}
