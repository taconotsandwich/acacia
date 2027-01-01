use std::collections::{HashMap, HashSet};

use acacia_gpu::{
    BufferAliasScope, BufferPool, BufferStore, GpuBufferId, GpuDevice, GpuTextureId, TextureAliasScope, TexturePool,
    TextureStore,
};
use acacia_rhi::{
    BufferDescriptor, BufferUsages, Extent3d, MemoryIntent, TextureAspect, TextureDescriptor, TextureDimension,
    TextureSampleClass, TextureUsages,
};

use crate::compile::{CompiledGraph, ResourceLifetime};
use crate::error::RenderGraphError;
use crate::graph::RhiRenderGraph;
use crate::motion::MOTION;
use crate::pass::PassKind;
use crate::resource::{ResourceSizing, VirtualResourceDesc, VirtualResourceId};

/// A physical GPU resource backing a virtual resource.
#[derive(Debug, Clone)]
pub enum PhysicalResource {
    Texture {
        sampled: GpuTextureId,
        attachment: Option<GpuTextureId>,
        /// Whether the render pass drawing `attachment` resolves it into
        /// `sampled`. A depth or integer attachment is resolved by a draw
        /// before a pass samples it instead.
        pass_resolves: bool,
    },
    Buffer(GpuBufferId),
    Imported(GpuTextureId),
    ImportedBuffer(acacia_gpu::api::Buffer),
    ImportedGpuBuffer(GpuBufferId),
}

/// Maps virtual resource IDs to their allocated physical resources.
pub struct ResourceAllocations {
    map: HashMap<VirtualResourceId, PhysicalResource>,
    owned_textures: Vec<GpuTextureId>,
    owned_buffers: Vec<GpuBufferId>,
}

struct AllocationInputs<'a> {
    compiled: &'a CompiledGraph,
    graph: &'a RhiRenderGraph,
    sizes: &'a HashMap<VirtualResourceId, (u32, u32)>,
    imported_buffers: &'a mut HashMap<VirtualResourceId, acacia_gpu::api::Buffer>,
    tex_scope: TextureAliasScope<'a>,
    buf_scope: BufferAliasScope<'a>,
    textures: &'a mut TextureStore,
    buffers: &'a mut BufferStore,
    gpu: &'a GpuDevice,
}

impl AllocationInputs<'_> {
    fn allocate_resource(&mut self, res_id: VirtualResourceId) -> PhysicalResource {
        let resource = &self.graph.resources[res_id.0 as usize];
        match &resource.desc {
            VirtualResourceDesc::Texture {
                format,
                sizing: _,
                dimension,
                depth_or_array_layers,
                mip_levels,
                sample_count: _,
                default_clear_color: _,
            } => {
                let (width, height) = self.sizes[&res_id];
                let usage = accumulate_texture_usage(self.graph, self.compiled, res_id);
                let sampled = self.tex_scope.acquire(
                    self.textures,
                    self.gpu,
                    &TextureDescriptor::new(
                        Extent3d {
                            width,
                            height,
                            depth_or_array_layers: *depth_or_array_layers,
                        },
                        *dimension,
                        *format,
                        usage,
                    )
                    .with_mip_level_count(*mip_levels)
                    .with_label(&resource.name),
                );
                let resolve = sample_resolve(self.graph, res_id);
                let attachment_samples = effective_sample_count(self.graph, res_id);
                let attachment = if let Some(resolve) = resolve {
                    let sampled_by_pass = self.graph.passes.iter().enumerate().any(|(index, pass)| {
                        self.compiled.live_passes.contains(&crate::pass::PassId(index as u32))
                            && pass.sampled_multisampled.contains(&res_id)
                    });
                    // A resolve draw samples the multisampled depth, for
                    // the depth itself and for each integer companion,
                    // and the integer attachment it resolves.
                    let sampled_by_resolve = match resolve {
                        SampleResolve::Average => false,
                        SampleResolve::NearestDepth => !self.compiled.depth_resolves.is_empty(),
                        SampleResolve::NearestSample | SampleResolve::AverageWithNearestAlpha => self
                            .compiled
                            .depth_resolves
                            .iter()
                            .any(|resolve| resolve.motion == Some(res_id) || resolve.companion == Some(res_id)),
                    };
                    let usage = if sampled_by_resolve || sampled_by_pass {
                        TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING
                    } else {
                        TextureUsages::RENDER_ATTACHMENT
                    };
                    // A multisampled color attachment is resolved into its
                    // single-sample `sampled` companion, which later passes
                    // sample. Unless a pass loads its samples to draw over
                    // them, they live only within each pass. The renderer
                    // expresses that lifetime as a memory intent; each RHI
                    // backend maps it to its native memoryless/transient
                    // mechanism.
                    let memory =
                        if resolve == SampleResolve::Average && !self.graph.loads_color(res_id) && !sampled_by_pass {
                            MemoryIntent::TransientAttachment
                        } else {
                            MemoryIntent::GpuOnly
                        };
                    Some(
                        self.tex_scope.acquire(
                            self.textures,
                            self.gpu,
                            &TextureDescriptor::new(
                                Extent3d {
                                    width,
                                    height,
                                    depth_or_array_layers: *depth_or_array_layers,
                                },
                                *dimension,
                                *format,
                                usage,
                            )
                            .with_label(format!("{}_msaa", resource.name))
                            .with_sample_count(attachment_samples)
                            .with_memory(memory),
                        ),
                    )
                } else {
                    None
                };
                PhysicalResource::Texture {
                    sampled,
                    attachment,
                    pass_resolves: matches!(
                        resolve,
                        Some(SampleResolve::Average | SampleResolve::AverageWithNearestAlpha)
                    ),
                }
            }
            VirtualResourceDesc::Buffer { usage, size } => {
                let handle = self.buf_scope.acquire(
                    self.buffers,
                    self.gpu,
                    &BufferDescriptor::labeled(&resource.name, *size, *usage | BufferUsages::COPY_SRC),
                );
                PhysicalResource::Buffer(handle)
            }
            VirtualResourceDesc::ImportedTexture { handle } => PhysicalResource::Imported(*handle),
            VirtualResourceDesc::ImportedBuffer { .. } => {
                let buffer = self
                    .imported_buffers
                    .remove(&res_id)
                    .expect("pre-allocated imported buffer");
                PhysicalResource::ImportedBuffer(buffer)
            }
            VirtualResourceDesc::ImportedGpuBuffer { handle } => PhysicalResource::ImportedGpuBuffer(*handle),
            VirtualResourceDesc::PendingRuntimeRenderTexture { .. }
            | VirtualResourceDesc::PendingComputeBuffer { .. } => {
                unreachable!("pending imports are rejected before allocation")
            }
        }
    }

    fn retire_resource(&mut self, physical: Option<&PhysicalResource>) {
        match physical {
            Some(PhysicalResource::Texture {
                sampled, attachment, ..
            }) => {
                self.tex_scope.retire(*sampled);
                if let Some(att) = attachment {
                    self.tex_scope.retire(*att);
                }
            }
            Some(PhysicalResource::Buffer(handle)) => {
                self.buf_scope.retire(*handle);
            }
            Some(
                PhysicalResource::Imported(_)
                | PhysicalResource::ImportedBuffer(_)
                | PhysicalResource::ImportedGpuBuffer(_),
            )
            | None => {}
        }
    }
}

impl ResourceAllocations {
    /// Allocate physical resources for all live virtual resources.
    pub fn allocate(
        compiled: &CompiledGraph,
        graph: &RhiRenderGraph,
        pool: &mut TexturePool,
        buffer_pool: &mut BufferPool,
        textures: &mut TextureStore,
        buffers: &mut BufferStore,
        gpu: &GpuDevice,
    ) -> Result<Self, RenderGraphError> {
        for &id in compiled.resource_lifetimes.keys() {
            if matches!(
                graph.resources[id.0 as usize].desc,
                VirtualResourceDesc::PendingRuntimeRenderTexture { .. }
                    | VirtualResourceDesc::PendingComputeBuffer { .. }
            ) {
                return Err(RenderGraphError::InvalidHandle);
            }
        }
        let sizes: HashMap<_, _> = compiled
            .resource_lifetimes
            .keys()
            .filter_map(|id| match &graph.resources[id.0 as usize].desc {
                VirtualResourceDesc::Texture { sizing, .. } => {
                    Some(resolve_size(sizing, graph, textures, graph.resources.len()).map(|size| (*id, size)))
                }
                _ => None,
            })
            .collect::<Result<_, _>>()?;
        let mut imported_buffers: HashMap<VirtualResourceId, acacia_gpu::api::Buffer> = compiled
            .resource_lifetimes
            .keys()
            .filter_map(|&id| match &graph.resources[id.0 as usize].desc {
                VirtualResourceDesc::ImportedBuffer { buffer } => Some(
                    buffer
                        .allocate(gpu)
                        .map_err(crate::engine::render_graph_error_from_gpu)
                        .map(|buf| (id, buf)),
                ),
                _ => None,
            })
            .collect::<Result<_, _>>()?;

        let kept_ids: HashSet<VirtualResourceId> = graph
            .kept
            .iter()
            .filter_map(|name| graph.resource_names.get(name).copied())
            .chain(graph.kept_aliases.iter().map(|(_, id)| *id))
            .collect();
        let mut release_at: HashMap<VirtualResourceId, usize> = compiled
            .resource_lifetimes
            .iter()
            .map(|(&id, lt)| (id, lt.last_use))
            .collect();
        for resolve in &compiled.depth_resolves {
            for id in [
                Some(resolve.depth),
                resolve.motion,
                resolve.companion,
                resolve.alpha_model,
            ]
            .into_iter()
            .flatten()
            {
                if let Some(last) = release_at.get_mut(&id) {
                    *last = (*last).max(resolve.position);
                }
            }
        }

        let mut allocations_by_start: Vec<(VirtualResourceId, ResourceLifetime)> =
            compiled.resource_lifetimes.iter().map(|(&id, &lt)| (id, lt)).collect();
        allocations_by_start.sort_unstable_by_key(|&(id, lt)| (lt.first_use, id.0));

        let mut retirements: Vec<(VirtualResourceId, usize)> = release_at
            .into_iter()
            .filter(|(id, _)| !kept_ids.contains(id))
            .collect();
        retirements.sort_unstable_by_key(|&(id, release_pass)| (release_pass, id.0));

        let mut map = HashMap::with_capacity(allocations_by_start.len());
        let mut inputs = AllocationInputs {
            compiled,
            graph,
            sizes: &sizes,
            imported_buffers: &mut imported_buffers,
            tex_scope: pool.alias_scope(),
            buf_scope: buffer_pool.alias_scope(),
            textures,
            buffers,
            gpu,
        };

        let mut alloc_idx = 0;
        let mut retire_idx = 0;
        for pass_idx in 0..compiled.pass_order.len() {
            while let Some(&(res_id, lt)) = allocations_by_start.get(alloc_idx)
                && lt.first_use <= pass_idx
            {
                map.insert(res_id, inputs.allocate_resource(res_id));
                alloc_idx += 1;
            }
            while let Some(&(res_id, release_pass)) = retirements.get(retire_idx)
                && release_pass <= pass_idx
            {
                inputs.retire_resource(map.get(&res_id));
                retire_idx += 1;
            }
        }
        for &(res_id, _) in &allocations_by_start[alloc_idx..] {
            map.insert(res_id, inputs.allocate_resource(res_id));
        }

        let owned_textures = inputs.tex_scope.finish();
        let owned_buffers = inputs.buf_scope.finish();

        Ok(Self {
            map,
            owned_textures,
            owned_buffers,
        })
    }

    /// Get the physical resource for a virtual resource ID.
    pub fn get(&self, id: VirtualResourceId) -> Option<&PhysicalResource> {
        self.map.get(&id)
    }

    /// Get the texture handle for a virtual resource, if it's a texture.
    pub fn texture_handle(&self, id: VirtualResourceId) -> Option<GpuTextureId> {
        match self.get(id)? {
            PhysicalResource::Texture { sampled, .. } | PhysicalResource::Imported(sampled) => Some(*sampled),
            PhysicalResource::Buffer(_)
            | PhysicalResource::ImportedBuffer(_)
            | PhysicalResource::ImportedGpuBuffer(_) => None,
        }
    }

    /// Get the store handle of a graph-owned or imported GPU buffer. Persistent buffers use [`Self::buffer`].
    pub fn buffer_handle(&self, id: VirtualResourceId) -> Option<GpuBufferId> {
        match self.get(id)? {
            PhysicalResource::Buffer(h) | PhysicalResource::ImportedGpuBuffer(h) => Some(*h),
            PhysicalResource::Texture { .. } | PhysicalResource::Imported(_) | PhysicalResource::ImportedBuffer(_) => {
                None
            }
        }
    }

    /// Resolve either a graph-owned or imported buffer.
    pub fn buffer<'a>(
        &'a self,
        id: VirtualResourceId,
        buffers: &'a BufferStore,
    ) -> Option<&'a acacia_gpu::api::Buffer> {
        match self.get(id)? {
            PhysicalResource::Buffer(handle) | PhysicalResource::ImportedGpuBuffer(handle) => buffers.get(*handle).ok(),
            PhysicalResource::ImportedBuffer(buffer) => Some(buffer),
            _ => None,
        }
    }

    /// Get the texture handle that should be bound as a render attachment.
    pub fn attachment_handle(&self, id: VirtualResourceId) -> Option<GpuTextureId> {
        match self.get(id)? {
            PhysicalResource::Texture {
                sampled, attachment, ..
            } => Some(attachment.unwrap_or(*sampled)),
            PhysicalResource::Imported(h) => Some(*h),
            PhysicalResource::Buffer(_)
            | PhysicalResource::ImportedBuffer(_)
            | PhysicalResource::ImportedGpuBuffer(_) => None,
        }
    }

    /// Get the single-sample resolve target for a multisampled color
    /// attachment the render pass drawing it resolves.
    pub fn resolve_target_handle(&self, id: VirtualResourceId) -> Option<GpuTextureId> {
        match self.get(id)? {
            PhysicalResource::Texture {
                sampled,
                attachment: Some(_),
                pass_resolves: true,
            } => Some(*sampled),
            PhysicalResource::Texture { .. }
            | PhysicalResource::Imported(_)
            | PhysicalResource::Buffer(_)
            | PhysicalResource::ImportedBuffer(_)
            | PhysicalResource::ImportedGpuBuffer(_) => None,
        }
    }

    /// Take the graph-owned texture backing `id` out of the allocations, so
    /// it outlives the graph run, and return its multisampled attachment,
    /// which only lives within the run, to `pool`. `None` for a buffer or an
    /// imported texture, which the graph does not own.
    pub(crate) fn take_texture(&mut self, id: VirtualResourceId, pool: &mut TexturePool) -> Option<GpuTextureId> {
        let PhysicalResource::Texture {
            sampled, attachment, ..
        } = self.map.get(&id)?.clone()
        else {
            return None;
        };
        self.map.remove(&id);
        remove_owned_handle(&mut self.owned_textures, sampled);
        if let Some(attachment) = attachment {
            remove_owned_handle(&mut self.owned_textures, attachment);
            pool.release(attachment);
        }
        Some(sampled)
    }

    /// Release graph-owned resources back to their pools after submission.
    pub fn release_all(self, pool: &mut TexturePool, buffer_pool: &mut BufferPool) {
        for handle in self.owned_textures {
            pool.release(handle);
        }
        for handle in self.owned_buffers {
            buffer_pool.release(handle);
        }
    }
}

fn remove_owned_handle<T: PartialEq>(owned: &mut Vec<T>, handle: T) {
    if let Some(pos) = owned.iter().position(|item| *item == handle) {
        owned.swap_remove(pos);
    }
}

fn resolve_size(
    sizing: &ResourceSizing,
    graph: &RhiRenderGraph,
    textures: &TextureStore,
    remaining: usize,
) -> Result<(u32, u32), RenderGraphError> {
    let relative = |width: u32, height: u32, scale: f32| {
        (
            (width as f32 * scale).max(1.0) as u32,
            (height as f32 * scale).max(1.0) as u32,
        )
    };
    match sizing {
        ResourceSizing::ViewportRelative(scale) => Ok(relative(graph.viewport_width, graph.viewport_height, *scale)),
        ResourceSizing::OutputRelative(scale) => {
            let (_, _, width, height) = graph.native_output_rect();
            Ok(relative(width, height, *scale))
        }
        ResourceSizing::Fixed { width, height } => Ok((*width, *height)),
        ResourceSizing::Matching { resource: id, scale } => {
            if remaining == 0 {
                return Err(RenderGraphError::CyclicDependency);
            }
            let resource = graph
                .resources
                .get(id.0 as usize)
                .ok_or_else(|| RenderGraphError::ResourceNotFound(format!("sizing source {}", id.0)))?;
            match &resource.desc {
                VirtualResourceDesc::Texture { sizing, .. } => {
                    let (width, height) = resolve_size(sizing, graph, textures, remaining - 1)?;
                    Ok(relative(width, height, *scale))
                }
                VirtualResourceDesc::ImportedTexture { handle } => {
                    let texture = textures
                        .texture(*handle)
                        .map_err(crate::engine::render_graph_error_from_gpu)?;
                    Ok(relative(texture.width(), texture.height(), *scale))
                }
                VirtualResourceDesc::PendingRuntimeRenderTexture { .. } => Err(RenderGraphError::InvalidHandle),
                VirtualResourceDesc::Buffer { .. }
                | VirtualResourceDesc::ImportedBuffer { .. }
                | VirtualResourceDesc::ImportedGpuBuffer { .. }
                | VirtualResourceDesc::PendingComputeBuffer { .. } => {
                    Err(RenderGraphError::ResourceNotTexture(resource.name.clone()))
                }
            }
        }
    }
}

pub(crate) fn effective_sample_count(graph: &RhiRenderGraph, res_id: VirtualResourceId) -> u32 {
    if let VirtualResourceDesc::Texture {
        sample_count: Some(count),
        ..
    } = graph.resources[res_id.0 as usize].desc
    {
        return count;
    }
    graph.sample_count()
}

fn needs_msaa_attachment(graph: &RhiRenderGraph, res_id: VirtualResourceId) -> bool {
    let resource = &graph.resources[res_id.0 as usize];
    if let VirtualResourceDesc::Texture {
        sample_count: Some(count),
        dimension,
        ..
    } = resource.desc
    {
        return count > 1 && dimension != TextureDimension::D3;
    }
    if graph.sample_count() == 1 {
        return false;
    }

    if matches!(
        resource.desc,
        VirtualResourceDesc::Texture {
            dimension: TextureDimension::D3,
            ..
        }
    ) {
        return false;
    }
    let Some(&depth_id) = graph.resource_names.get("depth") else {
        return false;
    };

    if resource.name == "depth" {
        return graph.passes.iter().any(|pass| pass.depth_output == Some(res_id));
    }

    graph
        .passes
        .iter()
        .any(|pass| pass.depth_output == Some(depth_id) && pass.color_outputs.contains(&res_id))
}

/// How the samples of a multisampled attachment reach the single-sampled
/// texture later passes sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SampleResolve {
    /// A float color attachment, averaged by the render pass drawing it.
    ///
    /// Only these are eligible for `MemoryIntent::TransientAttachment`: their
    /// samples are never sampled or read back, and when no pass loads them
    /// the resolve consumes them and they are discarded.
    Average,
    /// A depth, which has no portable render pass resolve: a draw writes
    /// each pixel's nearest sample before a pass samples it.
    NearestDepth,
    /// An integer or motion attachment, which a render pass cannot resolve or
    /// averaging would corrupt: a draw writes the value of each pixel's
    /// nearest depth sample before a pass samples it.
    NearestSample,
    /// RGB average normally; a packed alpha follows the nearest depth sample.
    AverageWithNearestAlpha,
}

/// How the multisampled attachment of a virtual resource is resolved, or
/// `None` when the resource has no multisampled attachment.
pub(crate) fn sample_resolve(graph: &RhiRenderGraph, res_id: VirtualResourceId) -> Option<SampleResolve> {
    if !needs_msaa_attachment(graph, res_id) {
        return None;
    }
    // A resource is depth iff some pass declares it as its depth output.
    if graph.passes.iter().any(|pass| pass.depth_output == Some(res_id)) {
        return Some(SampleResolve::NearestDepth);
    }
    let integer = match &graph.resources[res_id.0 as usize].desc {
        VirtualResourceDesc::Texture { format, .. } => {
            matches!(format.sample_class(TextureAspect::All), Some(TextureSampleClass::Uint))
        }
        _ => false,
    };
    Some(if integer || graph.resources[res_id.0 as usize].name == MOTION {
        SampleResolve::NearestSample
    } else if graph.resources[res_id.0 as usize].packed_alpha.is_some() {
        SampleResolve::AverageWithNearestAlpha
    } else {
        SampleResolve::Average
    })
}

/// Whether the graph draws multisampled motion, resolved from nearest depth.
pub(crate) fn is_multisampled_motion(graph: &RhiRenderGraph, id: VirtualResourceId) -> bool {
    graph.resources[id.0 as usize].name == MOTION && sample_resolve(graph, id) == Some(SampleResolve::NearestSample)
}

/// Accumulate usage flags for a texture based on how it's used across passes.
fn accumulate_texture_usage(
    graph: &RhiRenderGraph,
    compiled: &CompiledGraph,
    res_id: VirtualResourceId,
) -> TextureUsages {
    let resource = &graph.resources[res_id.0 as usize];
    let mut usage = TextureUsages::empty();

    // Union writer usage across all live passes that write this resource.
    // Render writers need attachment usage, compute writers need storage usage.
    for &writer in &resource.writers {
        if !compiled.live_passes.contains(&writer) {
            continue;
        }

        let pass = &graph.passes[writer.0 as usize];
        match pass.kind {
            PassKind::Render => usage |= TextureUsages::RENDER_ATTACHMENT,
            PassKind::Compute => usage |= TextureUsages::STORAGE_BINDING,
        }
    }

    // If any live pass reads it
    for reader in &resource.readers {
        if compiled.live_passes.contains(reader) {
            usage |= TextureUsages::TEXTURE_BINDING;
        }
    }

    // Always allow copy and sampling -- textures allocated through the render
    // graph may be written in one pass and sampled in a later pass, and the
    // texture pool may reuse textures across frames.
    usage |= TextureUsages::COPY_SRC;
    usage |= TextureUsages::TEXTURE_BINDING;

    usage
}

#[cfg(test)]
#[path = "tests/allocator/mod.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/allocator/output_sizing.rs"]
mod output_sizing_tests;
