/// Test 4: A pass with no mesh draw calls (empty execute callback) does not panic.
///
/// This simulates "missing mesh" by providing an execute callback that
/// performs no draw calls. The render graph must not crash.
#[test]
fn missing_mesh_no_crash() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut textures = acacia_gpu::TextureStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let mut pool = acacia_gpu::TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = acacia_gpu::PipelineCache::new();
    let bind_groups = acacia_gpu::BindGroupStore::new();
    let samplers = acacia_gpu::SamplerCache::new();

    let output = textures.create(
        &gpu,
        &acacia_gpu::TextureDescriptor {
            label: "output",
            size: acacia_gpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            format: acacia_gpu::TextureFormat::Rgba8Unorm,
            usage: acacia_gpu::TextureUsages::RENDER_ATTACHMENT
                | acacia_gpu::TextureUsages::COPY_SRC
                | acacia_gpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: acacia_gpu::TextureDimension::D2,
        },
    );

    let mut graph = RenderGraph::new(64, 64);
    graph.import_texture("output", output);
    graph.add_pass("geometry", |b| {
        b.write_to("output");
        b.set_execute(|_ctx, _res| {
            let mesh_handles: Vec<u32> = vec![];
            assert!(mesh_handles.is_empty(), "no meshes available - skip draw");
        });
    });
    graph.set_output("output");

    let result = graph.execute(
        &gpu,
        &mut pool,
        &mut buffer_pool,
        &mut textures,
        &mut buffers,
        &pipelines,
        &bind_groups,
        &samplers,
    );
    assert!(
        result.is_ok(),
        "empty mesh list must not cause a crash: {result:?}"
    );
}

/// Test 5: A pass that would use an invalid shader handle does not panic.
///
/// The render graph's execute callback can silently skip draw calls when
/// no valid pipeline is available. This verifies the graph executes cleanly
/// even when a callback detects an invalid shader and performs no draw calls.
#[test]
fn invalid_shader_no_crash() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut textures = acacia_gpu::TextureStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let mut pool = acacia_gpu::TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = acacia_gpu::PipelineCache::new();
    let bind_groups = acacia_gpu::BindGroupStore::new();
    let samplers = acacia_gpu::SamplerCache::new();

    let output = textures.create(
        &gpu,
        &acacia_gpu::TextureDescriptor {
            label: "output",
            size: acacia_gpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            format: acacia_gpu::TextureFormat::Rgba8Unorm,
            usage: acacia_gpu::TextureUsages::RENDER_ATTACHMENT
                | acacia_gpu::TextureUsages::COPY_SRC
                | acacia_gpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: acacia_gpu::TextureDimension::D2,
        },
    );

    let mut graph = RenderGraph::new(64, 64);
    graph.import_texture("output", output);
    graph.add_pass("shaded_geometry", |b| {
        b.write_to("output");
        b.set_execute(|_ctx, _res| {
            let shader_valid = false;
            if !shader_valid {
                return;
            }
            unreachable!("should have returned early due to invalid shader");
        });
    });
    graph.set_output("output");

    let result = graph.execute(
        &gpu,
        &mut pool,
        &mut buffer_pool,
        &mut textures,
        &mut buffers,
        &pipelines,
        &bind_groups,
        &samplers,
    );
    assert!(
        result.is_ok(),
        "invalid shader must not cause a crash: {result:?}"
    );
}

/// Test 6: A pass whose callback encounters a zero-index mesh is a no-op and does not panic.
///
/// A mesh with an empty index buffer cannot be drawn. The callback must
/// detect this and skip the draw call entirely. The render graph must
/// complete without panicking.
#[test]
fn zero_index_mesh_skip() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut textures = acacia_gpu::TextureStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let mut pool = acacia_gpu::TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = acacia_gpu::PipelineCache::new();
    let bind_groups = acacia_gpu::BindGroupStore::new();
    let samplers = acacia_gpu::SamplerCache::new();

    let output = textures.create(
        &gpu,
        &acacia_gpu::TextureDescriptor {
            label: "output",
            size: acacia_gpu::Extent3d {
                width: 64,
                height: 64,
                depth_or_array_layers: 1,
            },
            format: acacia_gpu::TextureFormat::Rgba8Unorm,
            usage: acacia_gpu::TextureUsages::RENDER_ATTACHMENT
                | acacia_gpu::TextureUsages::COPY_SRC
                | acacia_gpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: acacia_gpu::TextureDimension::D2,
        },
    );

    let mut graph = RenderGraph::new(64, 64);
    graph.import_texture("output", output);
    graph.add_pass("mesh_pass", |b| {
        b.write_to("output");
        b.set_execute(|_ctx, _res| {
            let index_count: u32 = 0;
            if index_count == 0 {
                return;
            }
            unreachable!("draw_indexed should not be called with zero indices");
        });
    });
    graph.set_output("output");

    let result = graph.execute(
        &gpu,
        &mut pool,
        &mut buffer_pool,
        &mut textures,
        &mut buffers,
        &pipelines,
        &bind_groups,
        &samplers,
    );
    assert!(
        result.is_ok(),
        "zero-index mesh must not cause a crash: {result:?}"
    );
}

#[test]
fn clear_and_rebuild_no_state_leaks() {
    let mut graph = RenderGraph::new(1920, 1080);

    // Frame 1
    graph.add_pass("pass_a", |b| {
        b.write_color("res_a", acacia_gpu::TextureFormat::Rgba8Unorm);
    });
    graph.import_texture("swap", TextureHandle::PLACEHOLDER);
    graph.add_pass("out_a", |b| {
        b.read("res_a");
        b.write_to("swap");
    });
    graph.set_output("swap");
    let compiled1 = graph.compile().unwrap();
    assert_eq!(compiled1.pass_order.len(), 2);

    // Clear for frame 2
    graph.clear();
    assert_eq!(graph.pass_count(), 0);
    assert_eq!(graph.resource_count(), 0);

    // Frame 2 - completely different graph
    graph.add_pass("pass_b", |b| {
        b.write_color("res_b", acacia_gpu::TextureFormat::Rgba16Float);
    });
    graph.import_texture("swap2", TextureHandle::PLACEHOLDER);
    graph.add_pass("out_b", |b| {
        b.read("res_b");
        b.write_to("swap2");
    });
    graph.set_output("swap2");
    let compiled2 = graph.compile().unwrap();
    assert_eq!(compiled2.pass_order.len(), 2);

    let names = acacia_render::debug::compiled_pass_names(&graph, &compiled2);
    assert!(names.contains(&"pass_b"));
    assert!(!names.contains(&"pass_a"));
}
