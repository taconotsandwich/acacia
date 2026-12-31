use super::*;
use crate::graph::RhiRenderGraph;
use crate::target_settings::RenderTargetSettings;
use acacia_gpu::GpuTextureId;

#[test]
fn viewport_relative_allocation() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();

    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.add_pass("test", |b| {
        b.write_color("color", acacia_rhi::TextureFormat::Rgba8Unorm);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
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
        &gpu,
    )
    .unwrap();

    let color_id = graph.resource_names["color"];
    assert!(allocs.texture_handle(color_id).is_some());
    allocs.release_all(&mut pool, &mut buffer_pool);
}

#[test]
fn render_scale_scales_viewport_relative_allocation_but_not_imported_output() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();
    let settings = RenderTargetSettings {
        render_scale: 0.5,
        ..Default::default()
    };
    let native_width = 320;
    let native_height = 180;
    let swapchain = textures.create(
        &gpu,
        &TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width: native_width,
                height: native_height,
                depth_or_array_layers: 1,
            },
            acacia_rhi::TextureDimension::D2,
            acacia_rhi::TextureFormat::Rgba8Unorm,
            acacia_rhi::TextureUsages::RENDER_ATTACHMENT | acacia_rhi::TextureUsages::TEXTURE_BINDING,
        )
        .with_label("swapchain"),
    );

    let mut graph = RhiRenderGraph::new(native_width, native_height);
    graph.set_native_output_rect(0, 0, native_width, native_height);
    let (render_width, render_height) = settings.scaled_extent(native_width, native_height, u32::MAX);
    graph.set_viewport(render_width, render_height);
    graph.add_pass("scene", |b| {
        b.write_color("hdr", acacia_rhi::TextureFormat::Rgba16Float);
    });
    graph.import_texture("swapchain", swapchain);
    graph.add_pass("composite", |b| {
        b.read("hdr");
        b.write_to("swapchain");
    });
    graph.set_output("swapchain");

    let compiled = graph.compile().unwrap();
    let hdr_id = graph.resource_names["hdr"];
    let swapchain_id = graph.resource_names["swapchain"];
    assert!(compiled.resource_lifetimes.contains_key(&hdr_id));
    assert!(compiled.resource_lifetimes.contains_key(&swapchain_id));

    let allocs = ResourceAllocations::allocate(
        &compiled,
        &graph,
        &mut pool,
        &mut buffer_pool,
        &mut textures,
        &mut buffers,
        &gpu,
    )
    .unwrap();
    let hdr = allocs.texture_handle(hdr_id).unwrap();
    let allocated_hdr_size = textures.size(hdr).unwrap();
    let allocated_swapchain_size = textures.size(swapchain).unwrap();

    assert_eq!((allocated_hdr_size.width, allocated_hdr_size.height), (160, 90));
    assert_eq!(
        (allocated_swapchain_size.width, allocated_swapchain_size.height),
        (native_width, native_height)
    );
    assert_eq!(allocs.texture_handle(swapchain_id), Some(swapchain));

    allocs.release_all(&mut pool, &mut buffer_pool);
}

#[test]
fn half_scale_allocation() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();

    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.add_pass("bloom", |b| {
        b.write_color_scaled("bloom_out", acacia_rhi::TextureFormat::Rgba16Float, 0.5);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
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
        &gpu,
    )
    .unwrap();

    let bloom_id = graph.resource_names["bloom_out"];
    assert!(allocs.texture_handle(bloom_id).is_some());
    allocs.release_all(&mut pool, &mut buffer_pool);
}

#[test]
fn fixed_size_allocation() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();

    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.add_pass("shadow", |b| {
        b.write_color_fixed("shadow_map", acacia_rhi::TextureFormat::Depth32Float, 2048, 2048);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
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
        &gpu,
    )
    .unwrap();

    let shadow_id = graph.resource_names["shadow_map"];
    assert!(allocs.texture_handle(shadow_id).is_some());
    allocs.release_all(&mut pool, &mut buffer_pool);
}

#[test]
fn camera_resources_allocate_msaa_attachments_and_single_sampled_resolves() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();

    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.set_sample_count(4);
    graph.add_pass("geometry", |b| {
        b.write_color("hdr", acacia_rhi::TextureFormat::Rgba16Float);
        b.write_depth("depth", acacia_rhi::TextureFormat::Depth32Float);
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
        &gpu,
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

/// A render pass cannot resolve an integer attachment, so the graph keeps
/// its samples for a resolve draw instead of naming a resolve target.
#[test]
fn an_integer_msaa_attachment_has_no_render_pass_resolve() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();

    let mut graph = RhiRenderGraph::new(64, 64);
    graph.set_sample_count(4);
    graph.add_pass("gbuffer", |b| {
        b.write_color("model", acacia_rhi::TextureFormat::Rgba8Uint);
        b.write_depth("depth", acacia_rhi::TextureFormat::Depth32Float);
    });
    graph.add_pass("lighting", |b| {
        b.read("model");
        b.write_color("hdr", acacia_rhi::TextureFormat::Rgba16Float);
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
        &gpu,
    )
    .unwrap();

    let model_id = graph.resource_names["model"];
    let attachment = allocs.attachment_handle(model_id).unwrap();
    assert_eq!(textures.sample_count(attachment).unwrap(), 4);
    assert_eq!(allocs.resolve_target_handle(model_id), None);

    allocs.release_all(&mut pool, &mut buffer_pool);
}

#[test]
fn post_resources_stay_single_sampled_when_graph_uses_msaa() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();

    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.set_sample_count(4);
    graph.add_pass("post", |b| {
        b.write_color("bloomed_hdr", acacia_rhi::TextureFormat::Rgba16Float);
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
        &gpu,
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
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();

    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.add_compute_pass("cluster", |b| {
        b.write_buffer("clusters", acacia_rhi::BufferUsages::STORAGE, 4096);
    });
    graph.add_pass("lighting", |b| {
        b.read_buffer("clusters");
        b.write_color("hdr", acacia_rhi::TextureFormat::Rgba16Float);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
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
        &gpu,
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
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();

    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.add_compute_pass("cluster", |b| {
        b.write_buffer("clusters", acacia_rhi::BufferUsages::STORAGE, 4096);
    });
    graph.add_pass("lighting", |b| {
        b.read_buffer("clusters");
        b.write_color("hdr", acacia_rhi::TextureFormat::Rgba16Float);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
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
        &gpu,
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
        &gpu,
    )
    .unwrap();
    let second = allocs.buffer_handle(cluster_id).unwrap();
    assert_eq!(first, second);
    allocs.release_all(&mut pool, &mut buffer_pool);
}

#[test]
fn imported_passthrough() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();

    // Create a real texture to import
    let imported_handle = textures.create(
        &gpu,
        &TextureDescriptor::new(
            acacia_rhi::Extent3d {
                width: 1920,
                height: 1080,
                depth_or_array_layers: 1,
            },
            acacia_rhi::TextureDimension::D2,
            acacia_rhi::TextureFormat::Rgba8Unorm,
            acacia_rhi::TextureUsages::RENDER_ATTACHMENT | acacia_rhi::TextureUsages::TEXTURE_BINDING,
        )
        .with_label("imported"),
    );

    let mut graph = RhiRenderGraph::new(1920, 1080);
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
        &gpu,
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
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();

    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.add_pass("test", |b| {
        b.write_color("color", acacia_rhi::TextureFormat::Rgba8Unorm);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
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
        &gpu,
    )
    .unwrap();

    assert_eq!(pool.in_use_count(), 1);
    allocs.release_all(&mut pool, &mut buffer_pool);
    assert_eq!(pool.in_use_count(), 0);
    assert_eq!(pool.available_count(), 1);
}

#[test]
fn usage_flag_accumulation() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();

    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.add_pass("writer", |b| {
        b.write_color("tex", acacia_rhi::TextureFormat::Rgba8Unorm);
    });
    graph.add_pass("reader", |b| {
        b.read("tex");
        b.write_color("out", acacia_rhi::TextureFormat::Rgba8Unorm);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.add_pass("final", |b| {
        b.read("out");
        b.write_to("swap");
    });
    graph.set_output("swap");

    let compiled = graph.compile().unwrap();

    // Check accumulated usage for "tex"
    let tex_id = graph.resource_names["tex"];
    let usage = accumulate_texture_usage(&graph, &compiled, tex_id);
    assert!(usage.contains(acacia_rhi::TextureUsages::RENDER_ATTACHMENT));
    assert!(usage.contains(acacia_rhi::TextureUsages::TEXTURE_BINDING));
    assert!(usage.contains(acacia_rhi::TextureUsages::COPY_SRC));

    let _allocs = ResourceAllocations::allocate(
        &compiled,
        &graph,
        &mut pool,
        &mut buffer_pool,
        &mut textures,
        &mut buffers,
        &gpu,
    )
    .unwrap();
}

#[test]
fn compute_writer_requires_storage_binding_usage() {
    let mut graph = RhiRenderGraph::new(64, 64);
    graph.add_compute_pass("depth_copy", |b| {
        b.write_color("depth_linear", acacia_rhi::TextureFormat::R32Float);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.add_pass("consume", |b| {
        b.read("depth_linear");
        b.write_to("swap");
    });
    graph.set_output("swap");

    let compiled = graph.compile().unwrap();
    let depth_id = graph.resource_names["depth_linear"];
    let usage = accumulate_texture_usage(&graph, &compiled, depth_id);

    assert!(usage.contains(acacia_rhi::TextureUsages::STORAGE_BINDING));
    assert!(usage.contains(acacia_rhi::TextureUsages::TEXTURE_BINDING));
    assert!(usage.contains(acacia_rhi::TextureUsages::COPY_SRC));
    assert!(!usage.contains(acacia_rhi::TextureUsages::RENDER_ATTACHMENT));
}

#[test]
fn mixed_render_and_compute_writers_union_usage_flags() {
    let mut graph = RhiRenderGraph::new(64, 64);
    graph.add_pass("render_write", |b| {
        b.write_color("target", acacia_rhi::TextureFormat::Rgba16Float);
    });
    graph.add_compute_pass("compute_overwrite", |b| {
        b.write_color("target", acacia_rhi::TextureFormat::Rgba16Float);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.add_pass("consume", |b| {
        b.read("target");
        b.write_to("swap");
    });
    graph.set_output("swap");

    let compiled = graph.compile().unwrap();
    let target_id = graph.resource_names["target"];
    let usage = accumulate_texture_usage(&graph, &compiled, target_id);

    assert!(usage.contains(acacia_rhi::TextureUsages::RENDER_ATTACHMENT));
    assert!(usage.contains(acacia_rhi::TextureUsages::STORAGE_BINDING));
    assert!(usage.contains(acacia_rhi::TextureUsages::TEXTURE_BINDING));
    assert!(usage.contains(acacia_rhi::TextureUsages::COPY_SRC));
}

/// Eight samples asked through `Graphics` reach no texture on a device that
/// lacks them for a render target format: the frame's targets take the
/// highest count the device has, and the option still reads eight.
#[test]
fn a_graphics_sample_count_the_device_lacks_allocates_one_it_has() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut world = acacia_ecs::World::new();
    let mut graphics = crate::Graphics::default();
    graphics.set_msaa_sample_count(Some(crate::MsaaSampleCount::Eight));
    world.insert_resource(graphics);
    world.insert_resource(gpu.clone());
    crate::graphics::apply_graphics_options(&mut world);
    crate::target_settings::fit_render_target_to_device(&mut world);
    let settings = *world.resource::<RenderTargetSettings>();
    let drawn = RenderTargetSettings {
        sample_count: 8,
        ..settings
    }
    .supported_by(gpu.capabilities(), &[])
    .sample_count;
    assert_eq!(settings.sample_count(), drawn);

    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();
    let mut graph = RhiRenderGraph::new(64, 64);
    graph.set_sample_count(settings.sample_count());
    graph.add_pass("geometry", |b| {
        b.write_color("hdr", settings.hdr_format);
        b.write_depth("depth", settings.depth_format);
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
        &gpu,
    )
    .unwrap();

    for name in ["hdr", "depth"] {
        let attachment = allocs.attachment_handle(graph.resource_names[name]).unwrap();
        assert_eq!(textures.sample_count(attachment).unwrap(), drawn, "{name}");
    }
    assert_eq!(
        world.resource::<crate::Graphics>().msaa_sample_count(),
        Some(crate::MsaaSampleCount::Eight)
    );
    allocs.release_all(&mut pool, &mut buffer_pool);
}

mod reuse;
mod usage_and_memory;
