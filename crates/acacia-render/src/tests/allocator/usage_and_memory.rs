use super::*;
use crate::graph::RhiRenderGraph;
use crate::motion::{MOTION, MOTION_FORMAT};
use crate::timestamp_test_support::Fixture;
use acacia_gpu::GpuTextureId;
use acacia_rhi::{
    BufferUsages, Extent3d, MemoryIntent, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
};

struct AllocationHarness {
    gpu: acacia_gpu::GpuDevice,
    textures: TextureStore,
    buffers: BufferStore,
    pool: TexturePool,
    buffer_pool: BufferPool,
}

impl AllocationHarness {
    fn new() -> Self {
        let Fixture { gpu, raw: _raw } = Fixture::with_resources();
        Self {
            gpu,
            textures: TextureStore::new(),
            buffers: BufferStore::new(),
            pool: TexturePool::new(),
            buffer_pool: BufferPool::new(),
        }
    }

    fn allocate(&mut self, graph: &RhiRenderGraph) -> (CompiledGraph, ResourceAllocations) {
        let compiled = graph.compile().unwrap();
        let allocs = ResourceAllocations::allocate(
            &compiled,
            graph,
            &mut self.pool,
            &mut self.buffer_pool,
            &mut self.textures,
            &mut self.buffers,
            &self.gpu,
        )
        .unwrap();
        (compiled, allocs)
    }

    fn attachment_usage(&self, allocs: &ResourceAllocations, id: VirtualResourceId) -> TextureUsages {
        let handle = allocs.attachment_handle(id).unwrap();
        self.textures.usage(handle).unwrap()
    }

    fn seed_msaa_color_pool(&mut self, usage: TextureUsages, memory: MemoryIntent) -> GpuTextureId {
        let desc = TextureDescriptor::new(
            Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Rgba16Float,
            usage,
        )
        .with_sample_count(4)
        .with_memory(memory);
        let handle = self.pool.acquire(&mut self.textures, &self.gpu, &desc);
        self.pool.release(handle);
        handle
    }
}

#[test]
fn non_sampled_msaa_attachments_omit_texture_binding_without_resolves() {
    let mut h = AllocationHarness::new();
    let mut graph = RhiRenderGraph::new(64, 64);
    graph.set_sample_count(4);
    graph.add_pass("geometry", |b| {
        b.write_color("hdr", TextureFormat::Rgba16Float);
        b.write_depth("depth", TextureFormat::Depth32Float);
    });
    graph.set_output("hdr");

    let hdr_id = graph.resource_names["hdr"];
    let depth_id = graph.resource_names["depth"];
    let (compiled, allocs) = h.allocate(&graph);

    assert!(compiled.depth_resolves.is_empty());
    assert_eq!(h.attachment_usage(&allocs, hdr_id), TextureUsages::RENDER_ATTACHMENT);
    assert_eq!(h.attachment_usage(&allocs, depth_id), TextureUsages::RENDER_ATTACHMENT);

    allocs.release_all(&mut h.pool, &mut h.buffer_pool);
}

#[test]
fn depth_resolve_grants_texture_binding_to_depth_only_when_resolved() {
    let mut h = AllocationHarness::new();
    let mut graph = RhiRenderGraph::new(64, 64);
    graph.set_sample_count(4);
    graph.add_pass("opaque", |b| {
        b.write_color("hdr", TextureFormat::Rgba16Float);
        b.write_depth("depth", TextureFormat::Depth32Float);
    });
    graph.add_pass("probe", |b| {
        b.read("hdr");
        b.read("depth");
        b.write_color("out_tex", TextureFormat::Rgba16Float);
    });
    graph.set_output("out_tex");

    let hdr_id = graph.resource_names["hdr"];
    let depth_id = graph.resource_names["depth"];
    let (compiled, allocs) = h.allocate(&graph);

    assert!(!compiled.depth_resolves.is_empty());
    assert_eq!(
        h.attachment_usage(&allocs, depth_id),
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING
    );
    assert_eq!(h.attachment_usage(&allocs, hdr_id), TextureUsages::RENDER_ATTACHMENT);

    allocs.release_all(&mut h.pool, &mut h.buffer_pool);
}

#[test]
fn motion_resolve_grants_texture_binding_without_companion_or_pass_sampling() {
    let mut h = AllocationHarness::new();
    let mut graph = RhiRenderGraph::new(64, 64);
    graph.set_sample_count(4);
    graph.add_pass("opaque", |b| {
        b.write_depth("depth", TextureFormat::Depth32Float);
    });
    graph.add_pass("object_motion", |b| {
        b.write_color_with_clear(MOTION, MOTION_FORMAT, acacia_rhi::Color::TRANSPARENT);
        b.read_depth("depth");
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.add_pass("temporal", |b| {
        b.read(MOTION);
        b.write_to("swap");
    });
    graph.set_output("swap");

    let motion_id = graph.resource_names[MOTION];
    let (compiled, allocs) = h.allocate(&graph);

    assert_eq!(compiled.depth_resolves.len(), 1);
    assert_eq!(compiled.depth_resolves[0].motion, Some(motion_id));
    assert_eq!(compiled.depth_resolves[0].companion, None);
    assert_eq!(
        h.attachment_usage(&allocs, motion_id),
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING
    );

    allocs.release_all(&mut h.pool, &mut h.buffer_pool);
}

#[test]
fn companion_resolve_grants_texture_binding_and_skips_unrelated_nearest_sample() {
    let mut h = AllocationHarness::new();
    let mut graph = RhiRenderGraph::new(64, 64);
    graph.set_sample_count(4);
    graph.add_pass("gbuffer", |b| {
        b.write_color("model", TextureFormat::Rgba8Uint);
        b.write_color("unused_id", TextureFormat::Rgba8Uint);
        b.write_depth("depth", TextureFormat::Depth32Float);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.add_pass("lighting", |b| {
        b.read("model");
        b.write_to("swap");
    });
    graph.set_output("swap");

    let model_id = graph.resource_names["model"];
    let unused_id = graph.resource_names["unused_id"];
    let (compiled, allocs) = h.allocate(&graph);

    assert_eq!(compiled.depth_resolves.len(), 1);
    assert_eq!(compiled.depth_resolves[0].motion, None);
    assert_eq!(compiled.depth_resolves[0].companion, Some(model_id));
    assert_eq!(
        h.attachment_usage(&allocs, model_id),
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING
    );
    assert_eq!(h.attachment_usage(&allocs, unused_id), TextureUsages::RENDER_ATTACHMENT);

    allocs.release_all(&mut h.pool, &mut h.buffer_pool);
}

#[test]
fn packed_alpha_attachment_gets_texture_binding_only_when_resolved() {
    let mut h = AllocationHarness::new();

    let mut resolved = RhiRenderGraph::new(64, 64);
    resolved.set_sample_count(4);
    resolved.add_pass("geometry", |b| {
        b.write_color("emissive", TextureFormat::Rgba16Float);
        b.write_color("model", TextureFormat::Rgba8Uint);
        b.write_depth("depth", TextureFormat::Depth32Float);
        b.set_packed_alpha("emissive", "model", "depth");
    });
    resolved.import_texture("swap", GpuTextureId::PLACEHOLDER);
    resolved.add_pass("consumer", |b| {
        b.read("emissive");
        b.write_to("swap");
    });
    resolved.set_output("swap");

    let emissive_id = resolved.resource_names["emissive"];
    assert_eq!(
        sample_resolve(&resolved, emissive_id),
        Some(SampleResolve::AverageWithNearestAlpha)
    );
    let (compiled_resolved, allocs_resolved) = h.allocate(&resolved);
    assert!(
        compiled_resolved
            .depth_resolves
            .iter()
            .any(|r| r.companion == Some(emissive_id))
    );
    assert_eq!(
        h.attachment_usage(&allocs_resolved, emissive_id),
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING
    );
    allocs_resolved.release_all(&mut h.pool, &mut h.buffer_pool);

    let mut unresolved = RhiRenderGraph::new(64, 64);
    unresolved.set_sample_count(4);
    unresolved.add_pass("geometry", |b| {
        b.write_color("emissive", TextureFormat::Rgba16Float);
        b.write_color("model", TextureFormat::Rgba8Uint);
        b.write_depth("depth", TextureFormat::Depth32Float);
        b.set_packed_alpha("emissive", "model", "depth");
    });
    unresolved.import_texture("swap", GpuTextureId::PLACEHOLDER);
    unresolved.add_pass("probe", |b| {
        b.read("depth");
        b.write_to("swap");
    });
    unresolved.set_output("swap");

    let emissive_id = unresolved.resource_names["emissive"];
    assert_eq!(
        sample_resolve(&unresolved, emissive_id),
        Some(SampleResolve::AverageWithNearestAlpha)
    );
    let (compiled_unresolved, allocs_unresolved) = h.allocate(&unresolved);
    assert!(!compiled_unresolved.depth_resolves.is_empty());
    assert_eq!(
        h.attachment_usage(&allocs_unresolved, emissive_id),
        TextureUsages::RENDER_ATTACHMENT
    );
    allocs_unresolved.release_all(&mut h.pool, &mut h.buffer_pool);
}

#[test]
fn pass_multisampled_read_grants_texture_binding_without_depth_resolve() {
    let mut h = AllocationHarness::new();
    let pre_gpu_only = h.seed_msaa_color_pool(
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
        MemoryIntent::GpuOnly,
    );

    let mut graph = RhiRenderGraph::new(64, 64);
    graph.set_sample_count(4);
    graph.add_pass("geometry", |b| {
        b.write_color("hdr", TextureFormat::Rgba16Float);
        b.write_depth("depth", TextureFormat::Depth32Float);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.add_pass("sample_msaa", |b| {
        b.read_multisampled("hdr");
        b.write_to("swap");
    });
    graph.set_output("swap");

    let hdr_id = graph.resource_names["hdr"];
    assert!(!graph.loads_color(hdr_id));
    let (compiled, allocs) = h.allocate(&graph);

    assert!(compiled.depth_resolves.is_empty());
    assert_eq!(
        h.attachment_usage(&allocs, hdr_id),
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING
    );
    assert_eq!(allocs.attachment_handle(hdr_id), Some(pre_gpu_only));
    assert_eq!(h.pool.available_count(), 0);

    allocs.release_all(&mut h.pool, &mut h.buffer_pool);
}

#[test]
fn transient_attachment_intent_used_only_when_average_unloaded_and_not_sampled() {
    let mut transient_harness = AllocationHarness::new();
    let pre_transient =
        transient_harness.seed_msaa_color_pool(TextureUsages::RENDER_ATTACHMENT, MemoryIntent::TransientAttachment);

    let mut cleared = RhiRenderGraph::new(64, 64);
    cleared.set_sample_count(4);
    cleared.add_pass("geometry", |b| {
        b.write_color("hdr", TextureFormat::Rgba16Float);
        b.write_depth("depth", TextureFormat::Depth32Float);
    });
    cleared.set_output("hdr");

    let hdr_id = cleared.resource_names["hdr"];
    assert!(!cleared.loads_color(hdr_id));
    let (_, allocs) = transient_harness.allocate(&cleared);
    assert_eq!(allocs.attachment_handle(hdr_id), Some(pre_transient));
    assert_eq!(transient_harness.pool.available_count(), 0);
    allocs.release_all(&mut transient_harness.pool, &mut transient_harness.buffer_pool);

    let mut loaded_harness = AllocationHarness::new();
    let pre_gpu_only = loaded_harness.seed_msaa_color_pool(TextureUsages::RENDER_ATTACHMENT, MemoryIntent::GpuOnly);

    let mut loaded = RhiRenderGraph::new(64, 64);
    loaded.set_sample_count(4);
    loaded.set_color_load();
    loaded.add_pass("geometry", |b| {
        b.write_color("hdr", TextureFormat::Rgba16Float);
        b.write_depth("depth", TextureFormat::Depth32Float);
    });
    loaded.set_output("hdr");

    let hdr_id = loaded.resource_names["hdr"];
    assert!(loaded.loads_color(hdr_id));
    let (_, allocs) = loaded_harness.allocate(&loaded);
    assert_eq!(allocs.attachment_handle(hdr_id), Some(pre_gpu_only));
    assert_eq!(loaded_harness.pool.available_count(), 0);
    allocs.release_all(&mut loaded_harness.pool, &mut loaded_harness.buffer_pool);
}

#[test]
fn buffer_allocation_preserves_declared_copy_src_usage() {
    let mut h = AllocationHarness::new();
    let mut graph = RhiRenderGraph::new(64, 64);
    graph.add_compute_pass("producer", |b| {
        b.write_buffer("with_copy", BufferUsages::STORAGE | BufferUsages::COPY_SRC, 256);
        b.write_buffer("plain", BufferUsages::STORAGE, 256);
    });
    graph.add_pass("consumer", |b| {
        b.read_buffer("with_copy");
        b.read_buffer("plain");
        b.write_color("out_tex", TextureFormat::Rgba8Unorm);
    });
    graph.set_output("out_tex");

    let with_copy_id = graph.resource_names["with_copy"];
    let plain_id = graph.resource_names["plain"];
    let (_, allocs) = h.allocate(&graph);

    let with_copy = allocs.buffer_handle(with_copy_id).unwrap();
    let plain = allocs.buffer_handle(plain_id).unwrap();
    assert_eq!(
        h.buffers.get(with_copy).unwrap().usage(),
        BufferUsages::STORAGE | BufferUsages::COPY_SRC
    );
    assert_eq!(
        h.buffers.get(plain).unwrap().usage(),
        BufferUsages::STORAGE | BufferUsages::COPY_SRC
    );

    allocs.release_all(&mut h.pool, &mut h.buffer_pool);
}
