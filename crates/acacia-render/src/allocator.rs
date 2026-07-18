use std::collections::HashMap;

use acacia_gpu::{
    BufferDescriptor, BufferHandle, BufferPool, BufferStore, GpuDevice, TextureDescriptor,
    TextureHandle, TexturePool, TextureStore,
};

use crate::compile::CompiledGraph;
use crate::error::RenderGraphError;
use crate::graph::RenderGraph;
use crate::pass::PassKind;
use crate::resource::{ResourceSizing, VirtualResourceDesc, VirtualResourceId};

/// A physical GPU resource backing a virtual resource.
#[derive(Debug, Clone, Copy)]
pub enum PhysicalResource {
    Texture {
        sampled: TextureHandle,
        attachment: Option<TextureHandle>,
    },
    Buffer(BufferHandle),
    Imported(TextureHandle),
}

/// Maps virtual resource IDs to their allocated physical resources.
pub struct ResourceAllocations {
    map: HashMap<VirtualResourceId, PhysicalResource>,
}

impl ResourceAllocations {
    /// Allocate physical resources for all live virtual resources.
    pub fn allocate(
        compiled: &CompiledGraph,
        graph: &RenderGraph,
        pool: &mut TexturePool,
        buffer_pool: &mut BufferPool,
        textures: &mut TextureStore,
        buffers: &mut BufferStore,
        gpu: &GpuDevice,
    ) -> Result<Self, RenderGraphError> {
        let mut map = HashMap::new();

        for &res_id in compiled.resource_lifetimes.keys() {
            let resource = &graph.resources[res_id.0 as usize];
            let physical = match &resource.desc {
                VirtualResourceDesc::Texture {
                    format,
                    sizing,
                    array_layers,
                } => {
                    let (width, height) = resolve_size(sizing, graph);
                    let usage = accumulate_texture_usage(graph, compiled, res_id);
                    let sampled = pool.acquire(
                        textures,
                        gpu,
                        &TextureDescriptor {
                            label: &resource.name,
                            size: wgpu::Extent3d {
                                width,
                                height,
                                depth_or_array_layers: *array_layers,
                            },
                            format: *format,
                            usage,
                            mip_level_count: 1,
                            sample_count: 1,
                            dimension: wgpu::TextureDimension::D2,
                        },
                    );
                    let attachment = if needs_msaa_attachment(graph, res_id) {
                        // A multisampled color attachment is resolved into its
                        // single-sample `sampled` companion and its own samples
                        // are never sampled or read back, so it can be allocated
                        // as a TRANSIENT (memoryless on Apple/mobile) target that
                        // is discarded after the resolve. Multisampled depth has
                        // no resolve target and is stored, so it must NOT be
                        // transient. `execute.rs` pairs this with
                        // `StoreOp::Discard`, which wgpu 28 requires for TRANSIENT
                        // color attachments.
                        let mut msaa_usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
                        if is_resolved_color_attachment(graph, res_id) {
                            msaa_usage |= wgpu::TextureUsages::TRANSIENT;
                        }
                        Some(pool.acquire(
                            textures,
                            gpu,
                            &TextureDescriptor {
                                label: &format!("{}_msaa", resource.name),
                                size: wgpu::Extent3d {
                                    width,
                                    height,
                                    depth_or_array_layers: *array_layers,
                                },
                                format: *format,
                                usage: msaa_usage,
                                mip_level_count: 1,
                                sample_count: graph.sample_count(),
                                dimension: wgpu::TextureDimension::D2,
                            },
                        ))
                    } else {
                        None
                    };
                    PhysicalResource::Texture {
                        sampled,
                        attachment,
                    }
                }
                VirtualResourceDesc::Buffer { usage, size } => {
                    let handle = buffer_pool.acquire(
                        buffers,
                        gpu,
                        &BufferDescriptor {
                            label: &resource.name,
                            size: *size,
                            usage: *usage | wgpu::BufferUsages::COPY_SRC,
                        },
                    );
                    PhysicalResource::Buffer(handle)
                }
                VirtualResourceDesc::ImportedTexture { handle } => {
                    PhysicalResource::Imported(*handle)
                }
            };
            map.insert(res_id, physical);
        }

        Ok(Self { map })
    }

    /// Get the physical resource for a virtual resource ID.
    pub fn get(&self, id: VirtualResourceId) -> Option<&PhysicalResource> {
        self.map.get(&id)
    }

    /// Get the texture handle for a virtual resource, if it's a texture.
    pub fn texture_handle(&self, id: VirtualResourceId) -> Option<TextureHandle> {
        match self.get(id)? {
            PhysicalResource::Texture { sampled, .. } | PhysicalResource::Imported(sampled) => {
                Some(*sampled)
            }
            PhysicalResource::Buffer(_) => None,
        }
    }

    /// Get the buffer handle for a virtual resource, if it's a buffer.
    pub fn buffer_handle(&self, id: VirtualResourceId) -> Option<BufferHandle> {
        match self.get(id)? {
            PhysicalResource::Buffer(h) => Some(*h),
            PhysicalResource::Texture { .. } | PhysicalResource::Imported(_) => None,
        }
    }

    /// Get the texture handle that should be bound as a render attachment.
    pub fn attachment_handle(&self, id: VirtualResourceId) -> Option<TextureHandle> {
        match self.get(id)? {
            PhysicalResource::Texture {
                sampled,
                attachment,
            } => Some(attachment.unwrap_or(*sampled)),
            PhysicalResource::Imported(h) => Some(*h),
            PhysicalResource::Buffer(_) => None,
        }
    }

    /// Get the single-sample resolve target for a multisampled color attachment.
    pub fn resolve_target_handle(&self, id: VirtualResourceId) -> Option<TextureHandle> {
        match self.get(id)? {
            PhysicalResource::Texture {
                sampled,
                attachment: Some(_),
            } => Some(*sampled),
            PhysicalResource::Texture { .. }
            | PhysicalResource::Imported(_)
            | PhysicalResource::Buffer(_) => None,
        }
    }

    /// Release a single resource back to the pool or release its handle.
    /// Imported textures are not owned by the graph and are not released.
    ///
    /// Buffers are returned to the render graph buffer pool. Graph lifetimes
    /// guarantee a transient buffer is not released until its last pass use, so
    /// a later acquire may reuse the same physical buffer without overlapping
    /// uses in the command stream.
    pub fn release(
        &mut self,
        res_id: VirtualResourceId,
        pool: &mut TexturePool,
        buffer_pool: &mut BufferPool,
    ) {
        if let Some(physical) = self.map.remove(&res_id) {
            match physical {
                PhysicalResource::Texture {
                    sampled,
                    attachment,
                } => {
                    pool.release(sampled);
                    if let Some(attachment) = attachment {
                        pool.release(attachment);
                    }
                }
                PhysicalResource::Buffer(handle) => {
                    buffer_pool.release(handle);
                }
                PhysicalResource::Imported(_) => {
                    // Imported textures are not owned by the graph
                }
            }
        }
    }

    /// Release all remaining pool-allocated resources back to the pool.
    /// This handles imported resources and any resources not yet released.
    pub fn release_all(self, pool: &mut TexturePool, buffer_pool: &mut BufferPool) {
        for (_, physical) in self.map {
            match physical {
                PhysicalResource::Texture {
                    sampled,
                    attachment,
                } => {
                    pool.release(sampled);
                    if let Some(attachment) = attachment {
                        pool.release(attachment);
                    }
                }
                PhysicalResource::Buffer(handle) => {
                    buffer_pool.release(handle);
                }
                PhysicalResource::Imported(_) => {
                    // Imported textures are not owned by the graph
                }
            }
        }
    }
}

fn resolve_size(sizing: &ResourceSizing, graph: &RenderGraph) -> (u32, u32) {
    match sizing {
        ResourceSizing::ViewportRelative(scale) => {
            let w = (graph.viewport_width as f32 * scale).max(1.0) as u32;
            let h = (graph.viewport_height as f32 * scale).max(1.0) as u32;
            (w, h)
        }
        ResourceSizing::Fixed { width, height } => (*width, *height),
    }
}

fn needs_msaa_attachment(graph: &RenderGraph, res_id: VirtualResourceId) -> bool {
    if graph.sample_count() == 1 {
        return false;
    }

    let resource = &graph.resources[res_id.0 as usize];
    let Some(&depth_id) = graph.resource_names.get("depth") else {
        return false;
    };

    if resource.name == "depth" {
        return graph
            .passes
            .iter()
            .any(|pass| pass.depth_output == Some(res_id));
    }

    graph
        .passes
        .iter()
        .any(|pass| pass.depth_output == Some(depth_id) && pass.color_outputs.contains(&res_id))
}

/// Whether a virtual resource's multisampled attachment is a *color* attachment
/// that gets resolved into its single-sample companion.
///
/// Only such attachments are eligible for `TextureUsages::TRANSIENT`: their
/// multisample contents are consumed entirely by the resolve and then discarded,
/// so they are never sampled or read back. Multisampled *depth* attachments have
/// no resolve target and are stored (`StoreOp::Store`), so they are excluded.
fn is_resolved_color_attachment(graph: &RenderGraph, res_id: VirtualResourceId) -> bool {
    if !needs_msaa_attachment(graph, res_id) {
        return false;
    }
    // A resource is depth iff some pass declares it as its depth output. Such a
    // resource is never the resolve source for a color attachment.
    let is_depth = graph
        .passes
        .iter()
        .any(|pass| pass.depth_output == Some(res_id));
    !is_depth
}

/// Accumulate usage flags for a texture based on how it's used across passes.
fn accumulate_texture_usage(
    graph: &RenderGraph,
    compiled: &CompiledGraph,
    res_id: VirtualResourceId,
) -> wgpu::TextureUsages {
    let resource = &graph.resources[res_id.0 as usize];
    let mut usage = wgpu::TextureUsages::empty();

    // Union writer usage across all live passes that write this resource.
    // Render writers need attachment usage, compute writers need storage usage.
    for &writer in &resource.writers {
        if !compiled.live_passes.contains(&writer) {
            continue;
        }

        let pass = &graph.passes[writer.0 as usize];
        match pass.kind {
            PassKind::Render => usage |= wgpu::TextureUsages::RENDER_ATTACHMENT,
            PassKind::Compute => usage |= wgpu::TextureUsages::STORAGE_BINDING,
        }
    }

    // If any live pass reads it
    for reader in &resource.readers {
        if compiled.live_passes.contains(reader) {
            usage |= wgpu::TextureUsages::TEXTURE_BINDING;
        }
    }

    // Always allow copy and sampling -- textures allocated through the render
    // graph may be written in one pass and sampled in a later pass, and the
    // texture pool may reuse textures across frames.
    usage |= wgpu::TextureUsages::COPY_SRC;
    usage |= wgpu::TextureUsages::TEXTURE_BINDING;

    usage
}

#[cfg(test)]
mod tests;
