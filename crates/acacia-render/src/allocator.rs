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
mod tests {
    use super::*;
    use crate::graph::RenderGraph;
    use acacia_gpu::TextureHandle;

    fn try_init_gpu() -> Option<&'static GpuDevice> {
        use std::mem::ManuallyDrop;
        use std::sync::OnceLock;
        static GPU: OnceLock<Option<ManuallyDrop<GpuDevice>>> = OnceLock::new();
        GPU.get_or_init(|| match GpuDevice::new(None) {
            Ok(device) => Some(ManuallyDrop::new(device)),
            Err(_) => {
                eprintln!("skipping GPU test: no adapter available");
                None
            }
        })
        .as_ref()
        .map(|d| &**d)
    }

    #[test]
    fn viewport_relative_allocation() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut textures = TextureStore::new();
        let mut buffers = BufferStore::new();
        let mut pool = TexturePool::new();
        let mut buffer_pool = BufferPool::new();

        let mut graph = RenderGraph::new(1920, 1080);
        graph.add_pass("test", |b| {
            b.write_color("color", wgpu::TextureFormat::Rgba8Unorm);
        });
        graph.import_texture("swap", TextureHandle::PLACEHOLDER);
        graph.add_pass("out", |b| {
            b.read("color");
            b.write_to("swap");
        });
        graph.set_output("swap");

        let compiled = graph.compile().unwrap();
        let allocs = ResourceAllocations::allocate(
            &compiled,
            &graph,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            gpu,
        )
        .unwrap();

        let color_id = graph.resource_names["color"];
        assert!(allocs.texture_handle(color_id).is_some());
        allocs.release_all(&mut pool, &mut buffer_pool);
    }

    #[test]
    fn half_scale_allocation() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut textures = TextureStore::new();
        let mut buffers = BufferStore::new();
        let mut pool = TexturePool::new();
        let mut buffer_pool = BufferPool::new();

        let mut graph = RenderGraph::new(1920, 1080);
        graph.add_pass("bloom", |b| {
            b.write_color_scaled("bloom_out", wgpu::TextureFormat::Rgba16Float, 0.5);
        });
        graph.import_texture("swap", TextureHandle::PLACEHOLDER);
        graph.add_pass("out", |b| {
            b.read("bloom_out");
            b.write_to("swap");
        });
        graph.set_output("swap");

        let compiled = graph.compile().unwrap();
        let allocs = ResourceAllocations::allocate(
            &compiled,
            &graph,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            gpu,
        )
        .unwrap();

        let bloom_id = graph.resource_names["bloom_out"];
        assert!(allocs.texture_handle(bloom_id).is_some());
        allocs.release_all(&mut pool, &mut buffer_pool);
    }

    #[test]
    fn fixed_size_allocation() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut textures = TextureStore::new();
        let mut buffers = BufferStore::new();
        let mut pool = TexturePool::new();
        let mut buffer_pool = BufferPool::new();

        let mut graph = RenderGraph::new(1920, 1080);
        graph.add_pass("shadow", |b| {
            b.write_color_fixed("shadow_map", wgpu::TextureFormat::Depth32Float, 2048, 2048);
        });
        graph.import_texture("swap", TextureHandle::PLACEHOLDER);
        graph.add_pass("out", |b| {
            b.read("shadow_map");
            b.write_to("swap");
        });
        graph.set_output("swap");

        let compiled = graph.compile().unwrap();
        let allocs = ResourceAllocations::allocate(
            &compiled,
            &graph,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            gpu,
        )
        .unwrap();

        let shadow_id = graph.resource_names["shadow_map"];
        assert!(allocs.texture_handle(shadow_id).is_some());
        allocs.release_all(&mut pool, &mut buffer_pool);
    }

    #[test]
    fn camera_resources_allocate_msaa_attachments_and_single_sampled_resolves() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut textures = TextureStore::new();
        let mut buffers = BufferStore::new();
        let mut pool = TexturePool::new();
        let mut buffer_pool = BufferPool::new();

        let mut graph = RenderGraph::new(1920, 1080);
        graph.set_sample_count(4);
        graph.add_pass("geometry", |b| {
            b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
            b.write_depth("depth", wgpu::TextureFormat::Depth32Float);
        });
        graph.set_output("hdr");

        let compiled = graph.compile().unwrap();
        let allocs = ResourceAllocations::allocate(
            &compiled,
            &graph,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            gpu,
        )
        .unwrap();

        let hdr_id = graph.resource_names["hdr"];
        let depth_id = graph.resource_names["depth"];
        let hdr_sampled = allocs.texture_handle(hdr_id).unwrap();
        let hdr_attachment = allocs.attachment_handle(hdr_id).unwrap();
        let depth_attachment = allocs.attachment_handle(depth_id).unwrap();

        assert_eq!(textures.sample_count(hdr_sampled).unwrap(), 1);
        assert_eq!(textures.sample_count(hdr_attachment).unwrap(), 4);
        assert_eq!(textures.sample_count(depth_attachment).unwrap(), 4);
        assert_eq!(allocs.resolve_target_handle(hdr_id), Some(hdr_sampled));

        allocs.release_all(&mut pool, &mut buffer_pool);
    }

    #[test]
    fn post_resources_stay_single_sampled_when_graph_uses_msaa() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut textures = TextureStore::new();
        let mut buffers = BufferStore::new();
        let mut pool = TexturePool::new();
        let mut buffer_pool = BufferPool::new();

        let mut graph = RenderGraph::new(1920, 1080);
        graph.set_sample_count(4);
        graph.add_pass("post", |b| {
            b.write_color("bloomed_hdr", wgpu::TextureFormat::Rgba16Float);
        });
        graph.set_output("bloomed_hdr");

        let compiled = graph.compile().unwrap();
        let allocs = ResourceAllocations::allocate(
            &compiled,
            &graph,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            gpu,
        )
        .unwrap();

        let bloom_id = graph.resource_names["bloomed_hdr"];
        let bloom_sampled = allocs.texture_handle(bloom_id).unwrap();
        let bloom_attachment = allocs.attachment_handle(bloom_id).unwrap();

        assert_eq!(textures.sample_count(bloom_sampled).unwrap(), 1);
        assert_eq!(textures.sample_count(bloom_attachment).unwrap(), 1);
        assert_eq!(allocs.resolve_target_handle(bloom_id), None);

        allocs.release_all(&mut pool, &mut buffer_pool);
    }

    #[test]
    fn buffer_allocation() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut textures = TextureStore::new();
        let mut buffers = BufferStore::new();
        let mut pool = TexturePool::new();
        let mut buffer_pool = BufferPool::new();

        let mut graph = RenderGraph::new(1920, 1080);
        graph.add_compute_pass("cluster", |b| {
            b.write_buffer("clusters", wgpu::BufferUsages::STORAGE, 4096);
        });
        graph.add_pass("lighting", |b| {
            b.read_buffer("clusters");
            b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
        });
        graph.import_texture("swap", TextureHandle::PLACEHOLDER);
        graph.add_pass("out", |b| {
            b.read("hdr");
            b.write_to("swap");
        });
        graph.set_output("swap");

        let compiled = graph.compile().unwrap();
        let allocs = ResourceAllocations::allocate(
            &compiled,
            &graph,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            gpu,
        )
        .unwrap();

        let cluster_id = graph.resource_names["clusters"];
        match allocs.get(cluster_id) {
            Some(PhysicalResource::Buffer(_)) => {}
            other => panic!("expected Buffer, got {other:?}"),
        }
        allocs.release_all(&mut pool, &mut buffer_pool);
    }

    #[test]
    fn buffer_allocation_reuses_buffer_pool() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut textures = TextureStore::new();
        let mut buffers = BufferStore::new();
        let mut pool = TexturePool::new();
        let mut buffer_pool = BufferPool::new();

        let mut graph = RenderGraph::new(1920, 1080);
        graph.add_compute_pass("cluster", |b| {
            b.write_buffer("clusters", wgpu::BufferUsages::STORAGE, 4096);
        });
        graph.add_pass("lighting", |b| {
            b.read_buffer("clusters");
            b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
        });
        graph.import_texture("swap", TextureHandle::PLACEHOLDER);
        graph.add_pass("out", |b| {
            b.read("hdr");
            b.write_to("swap");
        });
        graph.set_output("swap");
        let cluster_id = graph.resource_names["clusters"];
        let compiled = graph.compile().unwrap();

        let allocs = ResourceAllocations::allocate(
            &compiled,
            &graph,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            gpu,
        )
        .unwrap();
        let first = allocs.buffer_handle(cluster_id).unwrap();
        assert_eq!(buffer_pool.in_use_count(), 1);
        allocs.release_all(&mut pool, &mut buffer_pool);
        assert_eq!(buffer_pool.in_use_count(), 0);
        assert_eq!(buffer_pool.available_count(), 1);

        let allocs = ResourceAllocations::allocate(
            &compiled,
            &graph,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            gpu,
        )
        .unwrap();
        let second = allocs.buffer_handle(cluster_id).unwrap();
        assert_eq!(first, second);
        allocs.release_all(&mut pool, &mut buffer_pool);
    }

    #[test]
    fn imported_passthrough() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut textures = TextureStore::new();
        let mut buffers = BufferStore::new();
        let mut pool = TexturePool::new();
        let mut buffer_pool = BufferPool::new();

        // Create a real texture to import
        let imported_handle = textures.create(
            gpu,
            &TextureDescriptor {
                label: "imported",
                size: wgpu::Extent3d {
                    width: 1920,
                    height: 1080,
                    depth_or_array_layers: 1,
                },
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
            },
        );

        let mut graph = RenderGraph::new(1920, 1080);
        graph.import_texture("swap", imported_handle);
        graph.add_pass("out", |b| {
            b.write_to("swap");
        });
        graph.set_output("swap");

        let compiled = graph.compile().unwrap();
        let allocs = ResourceAllocations::allocate(
            &compiled,
            &graph,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            gpu,
        )
        .unwrap();

        let swap_id = graph.resource_names["swap"];
        match allocs.get(swap_id) {
            Some(PhysicalResource::Imported(h)) => assert_eq!(*h, imported_handle),
            other => panic!("expected Imported, got {other:?}"),
        }
        allocs.release_all(&mut pool, &mut buffer_pool);
    }

    #[test]
    fn release_returns_to_pool() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut textures = TextureStore::new();
        let mut buffers = BufferStore::new();
        let mut pool = TexturePool::new();
        let mut buffer_pool = BufferPool::new();

        let mut graph = RenderGraph::new(1920, 1080);
        graph.add_pass("test", |b| {
            b.write_color("color", wgpu::TextureFormat::Rgba8Unorm);
        });
        graph.import_texture("swap", TextureHandle::PLACEHOLDER);
        graph.add_pass("out", |b| {
            b.read("color");
            b.write_to("swap");
        });
        graph.set_output("swap");

        let compiled = graph.compile().unwrap();
        let allocs = ResourceAllocations::allocate(
            &compiled,
            &graph,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            gpu,
        )
        .unwrap();

        assert_eq!(pool.in_use_count(), 1);
        allocs.release_all(&mut pool, &mut buffer_pool);
        assert_eq!(pool.in_use_count(), 0);
        assert_eq!(pool.available_count(), 1);
    }

    #[test]
    fn usage_flag_accumulation() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut textures = TextureStore::new();
        let mut buffers = BufferStore::new();
        let mut pool = TexturePool::new();
        let mut buffer_pool = BufferPool::new();

        let mut graph = RenderGraph::new(1920, 1080);
        graph.add_pass("writer", |b| {
            b.write_color("tex", wgpu::TextureFormat::Rgba8Unorm);
        });
        graph.add_pass("reader", |b| {
            b.read("tex");
            b.write_color("out", wgpu::TextureFormat::Rgba8Unorm);
        });
        graph.import_texture("swap", TextureHandle::PLACEHOLDER);
        graph.add_pass("final", |b| {
            b.read("out");
            b.write_to("swap");
        });
        graph.set_output("swap");

        let compiled = graph.compile().unwrap();

        // Check accumulated usage for "tex"
        let tex_id = graph.resource_names["tex"];
        let usage = accumulate_texture_usage(&graph, &compiled, tex_id);
        assert!(usage.contains(wgpu::TextureUsages::RENDER_ATTACHMENT));
        assert!(usage.contains(wgpu::TextureUsages::TEXTURE_BINDING));
        assert!(usage.contains(wgpu::TextureUsages::COPY_SRC));

        let _allocs = ResourceAllocations::allocate(
            &compiled,
            &graph,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            gpu,
        )
        .unwrap();
    }

    #[test]
    fn compute_writer_requires_storage_binding_usage() {
        let mut graph = RenderGraph::new(64, 64);
        graph.add_compute_pass("depth_copy", |b| {
            b.write_color("depth_linear", wgpu::TextureFormat::R32Float);
        });
        graph.import_texture("swap", TextureHandle::PLACEHOLDER);
        graph.add_pass("consume", |b| {
            b.read("depth_linear");
            b.write_to("swap");
        });
        graph.set_output("swap");

        let compiled = graph.compile().unwrap();
        let depth_id = graph.resource_names["depth_linear"];
        let usage = accumulate_texture_usage(&graph, &compiled, depth_id);

        assert!(usage.contains(wgpu::TextureUsages::STORAGE_BINDING));
        assert!(usage.contains(wgpu::TextureUsages::TEXTURE_BINDING));
        assert!(usage.contains(wgpu::TextureUsages::COPY_SRC));
        assert!(!usage.contains(wgpu::TextureUsages::RENDER_ATTACHMENT));
    }

    #[test]
    fn mixed_render_and_compute_writers_union_usage_flags() {
        let mut graph = RenderGraph::new(64, 64);
        graph.add_pass("render_write", |b| {
            b.write_color("target", wgpu::TextureFormat::Rgba16Float);
        });
        graph.add_compute_pass("compute_overwrite", |b| {
            b.write_color("target", wgpu::TextureFormat::Rgba16Float);
        });
        graph.import_texture("swap", TextureHandle::PLACEHOLDER);
        graph.add_pass("consume", |b| {
            b.read("target");
            b.write_to("swap");
        });
        graph.set_output("swap");

        let compiled = graph.compile().unwrap();
        let target_id = graph.resource_names["target"];
        let usage = accumulate_texture_usage(&graph, &compiled, target_id);

        assert!(usage.contains(wgpu::TextureUsages::RENDER_ATTACHMENT));
        assert!(usage.contains(wgpu::TextureUsages::STORAGE_BINDING));
        assert!(usage.contains(wgpu::TextureUsages::TEXTURE_BINDING));
        assert!(usage.contains(wgpu::TextureUsages::COPY_SRC));
    }
}
