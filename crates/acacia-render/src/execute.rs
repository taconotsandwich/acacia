use acacia_ecs::World;
use acacia_gpu::{
    BindGroupStore, BufferPool, BufferStore, GpuDevice, PipelineCache, SamplerCache, TexturePool,
    TextureStore, TimestampQueryPool,
};

use crate::allocator::ResourceAllocations;
use crate::context::{ComputePassContext, RenderPassContext, RenderResources};
use crate::error::RenderGraphError;
use crate::graph::RenderGraph;
use crate::pass::PassKind;
use smallvec::SmallVec;

struct ColorAttachmentPlan {
    view_index: usize,
    resolve_index: Option<usize>,
    load: wgpu::LoadOp<wgpu::Color>,
}

struct DepthAttachmentPlan {
    view_index: usize,
    load: wgpu::LoadOp<f32>,
    stencil_ops: Option<wgpu::Operations<u32>>,
}

impl RenderGraph {
    /// Compile, allocate resources, execute all live passes, and release resources.
    #[allow(clippy::too_many_arguments)]
    pub fn execute(
        &mut self,
        gpu: &GpuDevice,
        pool: &mut TexturePool,
        buffer_pool: &mut BufferPool,
        textures: &mut TextureStore,
        buffers: &mut BufferStore,
        pipelines: &PipelineCache,
        bind_groups: &BindGroupStore,
        samplers: &SamplerCache,
    ) -> Result<(), RenderGraphError> {
        let world = World::new();
        self.execute_inner(
            gpu,
            pool,
            buffer_pool,
            textures,
            buffers,
            pipelines,
            bind_groups,
            samplers,
            &world,
            None,
            None,
        )
    }

    /// Compile, allocate resources, execute all live passes with ECS world access,
    /// and release resources.
    ///
    /// The `world` reference is forwarded to each pass callback registered via
    /// `set_execute_with_world` / `set_compute_execute_with_world`, enabling
    /// render and compute passes to query ECS data (visibility, transforms,
    /// draw commands, etc.) at execution time. Plain callbacks registered via
    /// `set_execute` / `set_compute_execute` are also invoked, without world access.
    #[allow(clippy::too_many_arguments)]
    pub fn execute_with_world(
        &mut self,
        gpu: &GpuDevice,
        pool: &mut TexturePool,
        buffer_pool: &mut BufferPool,
        textures: &mut TextureStore,
        buffers: &mut BufferStore,
        pipelines: &PipelineCache,
        bind_groups: &BindGroupStore,
        samplers: &SamplerCache,
        world: &World,
    ) -> Result<(), RenderGraphError> {
        self.execute_inner(
            gpu,
            pool,
            buffer_pool,
            textures,
            buffers,
            pipelines,
            bind_groups,
            samplers,
            world,
            None,
            None,
        )
    }

    /// Like `execute_with_world`, but additionally records GPU timestamps
    /// around each pass using the provided `TimestampQueryPool`.
    ///
    /// Pass `None` for `timestamp_pool` to skip profiling. The number of passes
    /// that can be timed is limited by the pool's capacity; excess passes are
    /// silently skipped. When `timed_pass_names` is `Some`, the name of each
    /// timed pass is pushed (in slot order) so the caller can map the resolved
    /// timestamps back to pass labels.
    #[allow(clippy::too_many_arguments)]
    pub fn execute_with_world_profiled(
        &mut self,
        gpu: &GpuDevice,
        pool: &mut TexturePool,
        buffer_pool: &mut BufferPool,
        textures: &mut TextureStore,
        buffers: &mut BufferStore,
        pipelines: &PipelineCache,
        bind_groups: &BindGroupStore,
        samplers: &SamplerCache,
        world: &World,
        timestamp_pool: Option<&TimestampQueryPool>,
        timed_pass_names: Option<&mut Vec<String>>,
    ) -> Result<(), RenderGraphError> {
        self.execute_inner(
            gpu,
            pool,
            buffer_pool,
            textures,
            buffers,
            pipelines,
            bind_groups,
            samplers,
            world,
            timestamp_pool,
            timed_pass_names,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn execute_inner(
        &mut self,
        gpu: &GpuDevice,
        pool: &mut TexturePool,
        buffer_pool: &mut BufferPool,
        textures: &mut TextureStore,
        buffers: &mut BufferStore,
        pipelines: &PipelineCache,
        bind_groups: &BindGroupStore,
        samplers: &SamplerCache,
        world: &World,
        timestamp_pool: Option<&TimestampQueryPool>,
        mut timed_pass_names: Option<&mut Vec<String>>,
    ) -> Result<(), RenderGraphError> {
        // Skip rendering entirely if the GPU device has been lost. Attempting to
        // record or submit commands on a lost device produces undefined results.
        if gpu.is_device_lost() {
            return Ok(());
        }

        // 1. Compile the graph, reusing the structural plan when the rebuilt
        // graph matches the previous frame.
        let compiled = self.compile_cached()?;

        // 2. Allocate physical resources
        let mut allocations = ResourceAllocations::allocate(
            &compiled,
            self,
            pool,
            buffer_pool,
            textures,
            buffers,
            gpu,
        )?;

        // 3. Create a single command encoder for the frame
        let mut encoder = gpu
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("render_graph"),
            });

        // Track the next timestamp query index for profiling.
        let mut ts_index: u32 = 0;

        // 4. Execute each live pass in order
        for (pass_index, &pass_id) in compiled.pass_order.iter().enumerate() {
            let pass_desc = &self.passes[pass_id.0 as usize];

            // Write begin timestamp if profiling.
            let ts_slot = timestamp_pool.and_then(|tp| {
                if ts_index < tp.capacity() {
                    let slot = ts_index;
                    tp.write_timestamp(&mut encoder, slot * 2);
                    ts_index += 1;
                    Some(slot)
                } else {
                    None
                }
            });

            // Record the pass name in slot order so the caller can pair the
            // resolved (begin, end) timestamp pairs with their pass labels.
            if ts_slot.is_some() {
                if let Some(names) = timed_pass_names.as_mut() {
                    names.push(pass_desc.name.clone());
                }
            }

            match pass_desc.kind {
                PassKind::Render => {
                    let mut attachment_views: SmallVec<[wgpu::TextureView; 4]> = SmallVec::new();
                    let mut color_plans: SmallVec<[ColorAttachmentPlan; 4]> = SmallVec::new();

                    // Build color attachments. Camera3D color resources may have
                    // a persistent MSAA attachment plus a single-sample graph
                    // texture. The single-sample texture is always the sampled
                    // handle exposed to later passes.
                    for &res_id in &pass_desc.color_outputs {
                        let Some(attachment_handle) = allocations.attachment_handle(res_id) else {
                            continue;
                        };
                        let Ok(attachment_texture) = textures.texture(attachment_handle) else {
                            continue;
                        };

                        let load = if pass_desc.reads.contains(&res_id) {
                            wgpu::LoadOp::Load
                        } else {
                            self.color_clear
                                .map(wgpu::LoadOp::Clear)
                                .unwrap_or(wgpu::LoadOp::Load)
                        };

                        let view =
                            attachment_texture.create_view(&wgpu::TextureViewDescriptor::default());
                        let view_index = attachment_views.len();
                        attachment_views.push(view);
                        let resolve_index =
                            allocations
                                .resolve_target_handle(res_id)
                                .and_then(|resolve_handle| {
                                    // The resolve target is the single-sample
                                    // companion that later passes sample/read.
                                    // It must never be TRANSIENT (memoryless),
                                    // or that read would observe undefined data.
                                    debug_assert!(
                                        !textures
                                            .usage(resolve_handle)
                                            .map(|u| u.contains(wgpu::TextureUsages::TRANSIENT))
                                            .unwrap_or(false),
                                        "resolve target (a sampled texture) must not be TRANSIENT"
                                    );
                                    let resolve_texture = textures.texture(resolve_handle).ok()?;
                                    let resolve_view = resolve_texture
                                        .create_view(&wgpu::TextureViewDescriptor::default());
                                    let resolve_index = attachment_views.len();
                                    attachment_views.push(resolve_view);
                                    Some(resolve_index)
                                });

                        // Invariant: a TRANSIENT attachment is discarded after
                        // use, so it must be paired with a resolve target that
                        // captures its result. Marking it TRANSIENT without a
                        // resolve would store nothing usable downstream.
                        debug_assert!(
                            resolve_index.is_some()
                                || !textures
                                    .usage(attachment_handle)
                                    .map(|u| u.contains(wgpu::TextureUsages::TRANSIENT))
                                    .unwrap_or(false),
                            "TRANSIENT color attachment must have a resolve target"
                        );
                        color_plans.push(ColorAttachmentPlan {
                            view_index,
                            resolve_index,
                            load,
                        });
                    }

                    let color_attachments: SmallVec<
                        [Option<wgpu::RenderPassColorAttachment<'_>>; 4],
                    > = color_plans
                        .iter()
                        .map(|plan| {
                            // When a resolve target is present the attachment
                            // is a multisampled (and TRANSIENT) intermediate
                            // whose samples are fully captured by the resolve;
                            // discard them afterward. wgpu 28 *requires*
                            // StoreOp::Discard for TRANSIENT color attachments,
                            // and the resolve target retains the result for
                            // later sampling. Non-resolved attachments are the
                            // real, potentially-sampled targets and must Store.
                            let store = if plan.resolve_index.is_some() {
                                wgpu::StoreOp::Discard
                            } else {
                                wgpu::StoreOp::Store
                            };
                            Some(wgpu::RenderPassColorAttachment {
                                view: &attachment_views[plan.view_index],
                                depth_slice: None,
                                resolve_target: plan
                                    .resolve_index
                                    .map(|index| &attachment_views[index]),
                                ops: wgpu::Operations {
                                    load: plan.load,
                                    store,
                                },
                            })
                        })
                        .collect();

                    // For a multiview pass, every draw is broadcast across the
                    // contiguous layer window `[base_layer, base_layer +
                    // view_count)` of the (D2Array) depth attachment, with
                    // `@builtin(view_index)` (0-based within the pass) selecting
                    // the layer -- the physical layer written is `base_layer +
                    // view_index`. Plain MULTIVIEW (no SELECTIVE_MULTIVIEW)
                    // requires the full mask `(1 << view_count) - 1`; this must
                    // match the pipeline's `multiview_mask` exactly.
                    let multiview = pass_desc.multiview;
                    let multiview_mask = multiview
                        .and_then(|mv| std::num::NonZeroU32::new((1u32 << mv.layer_count) - 1));
                    debug_assert!(
                        multiview_mask.is_none() || gpu.supports_multiview(),
                        "pass \"{}\" requests multiview but the device lacks Features::MULTIVIEW",
                        pass_desc.name
                    );
                    debug_assert!(
                        multiview
                            .is_none_or(|mv| { mv.layer_count <= gpu.max_multiview_view_count() }),
                        "pass \"{}\" requests {} multiview views, exceeding the device cap of {}",
                        pass_desc.name,
                        multiview.map(|mv| mv.layer_count).unwrap_or(0),
                        gpu.max_multiview_view_count(),
                    );

                    let mut depth_views: SmallVec<[wgpu::TextureView; 1]> = SmallVec::new();
                    let depth_plan = pass_desc.depth_output.and_then(|res_id| {
                        let handle = allocations.attachment_handle(res_id)?;
                        let texture = textures.texture(handle).ok()?;
                        // A multiview pass targets a contiguous layer window of
                        // the array, so the attachment must be an explicit
                        // `D2Array` view restricted to `[base_layer, base_layer +
                        // view_count)`. wgpu derives the view count (and thus the
                        // required mask) from the view's layer span, and the HAL
                        // offsets each `view_index` from the view's base layer.
                        // Non-multiview passes keep the texture's default view.
                        let view = match multiview {
                            Some(mv) => texture.create_view(&wgpu::TextureViewDescriptor {
                                dimension: Some(wgpu::TextureViewDimension::D2Array),
                                base_array_layer: mv.base_layer,
                                array_layer_count: Some(mv.layer_count),
                                ..Default::default()
                            }),
                            None => texture.create_view(&wgpu::TextureViewDescriptor::default()),
                        };
                        let view_index = depth_views.len();
                        depth_views.push(view);
                        let load = if pass_desc.reads.contains(&res_id) || !self.clear_depth {
                            wgpu::LoadOp::Load
                        } else {
                            wgpu::LoadOp::Clear(1.0)
                        };
                        let stencil_ops =
                            pass_desc
                                .stencil_config
                                .as_ref()
                                .map(|cfg| wgpu::Operations {
                                    load: cfg.load,
                                    store: cfg.store,
                                });
                        Some(DepthAttachmentPlan {
                            view_index,
                            load,
                            stencil_ops,
                        })
                    });

                    let depth_attachment =
                        depth_plan
                            .as_ref()
                            .map(|plan| wgpu::RenderPassDepthStencilAttachment {
                                view: &depth_views[plan.view_index],
                                depth_ops: Some(wgpu::Operations {
                                    load: plan.load,
                                    store: wgpu::StoreOp::Store,
                                }),
                                stencil_ops: plan.stencil_ops,
                            });

                    {
                        let render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                            label: Some(&pass_desc.name),
                            color_attachments: &color_attachments,
                            depth_stencil_attachment: depth_attachment,
                            multiview_mask,
                            ..Default::default()
                        });

                        let mut ctx = RenderPassContext::new(render_pass);
                        let res = RenderResources {
                            gpu,
                            buffers,
                            textures,
                            pipelines,
                            bind_groups,
                            samplers,
                            allocations: &allocations,
                            resource_names: &self.resource_names,
                        };

                        if let Some(callback) = self.render_callbacks.remove(&pass_id) {
                            callback(&mut ctx, &res);
                        }
                        if let Some(callback) = self.render_world_callbacks.remove(&pass_id) {
                            callback(&mut ctx, world, &res);
                        }
                        // ctx (and the render pass) dropped here
                    }
                }
                PassKind::Compute => {
                    let compute_pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some(&pass_desc.name),
                        ..Default::default()
                    });

                    let mut ctx = ComputePassContext::new(compute_pass);
                    let res = RenderResources {
                        gpu,
                        buffers,
                        textures,
                        pipelines,
                        bind_groups,
                        samplers,
                        allocations: &allocations,
                        resource_names: &self.resource_names,
                    };

                    if let Some(callback) = self.compute_callbacks.remove(&pass_id) {
                        callback(&mut ctx, &res);
                    }
                    if let Some(callback) = self.compute_world_callbacks.remove(&pass_id) {
                        callback(&mut ctx, world, &res);
                    }
                    // ctx (and the compute pass) dropped here
                }
            }

            // Write end timestamp if profiling.
            if let (Some(tp), Some(slot)) = (timestamp_pool, ts_slot) {
                tp.write_timestamp(&mut encoder, slot * 2 + 1);
            }

            // Release resources whose last use was this pass.
            for (&res_id, _) in compiled
                .resource_lifetimes
                .iter()
                .filter(|(_, lt)| lt.last_use == pass_index)
            {
                allocations.release(res_id, pool, buffer_pool);
            }
        }

        // 5. Resolve timestamp queries if profiling.
        if let Some(tp) = timestamp_pool {
            tp.resolve(&mut encoder, ts_index * 2);
        }

        // 6. Submit commands
        gpu.submit(encoder.finish());

        // 7. Release any remaining resources (imports and resources not yet freed).
        allocations.release_all(pool, buffer_pool);

        Ok(())
    }
}

#[cfg(test)]
mod tests;
