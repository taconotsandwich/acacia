use super::*;

#[test]
fn gpu_composite_respects_viewport_rect_pixels() {
    let Some(gpu) = try_init_gpu() else { return };
    let width = 64u32;
    let height = 64u32;
    let mut textures = acacia_gpu::TextureStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let mut pool = acacia_gpu::TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = acacia_gpu::PipelineCache::new();
    let bind_groups = acacia_gpu::BindGroupStore::new();
    let samplers = acacia_gpu::SamplerCache::new();

    let ldr = create_rgba8_texture(
        gpu,
        &mut textures,
        "viewport_ldr",
        width,
        height,
        wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
    );
    fill_rgba8_texture(gpu, &textures, ldr, width, height, [0, 0, 0, 255]);

    let output = create_rgba8_texture(
        gpu,
        &mut textures,
        "viewport_output",
        width,
        height,
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
    );

    let mut world = World::new();
    world.insert_resource(FullscreenPipelineRes::new(gpu));

    let mut graph = RenderGraph::new(width, height);
    graph.set_viewport_rect(16, 16, 32, 32);
    graph.set_clear_color(wgpu::Color::WHITE);
    graph.import_texture("ldr", ldr);
    graph.import_texture("swapchain", output);
    CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    graph
        .execute_with_world(
            gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            &world,
        )
        .expect("composite viewport graph should execute");

    let pixels = read_rgba8_texture(gpu, &textures, output, width, height);
    assert_pixel_near(pixel_at(&pixels, width, 8, 8), [255, 255, 255, 255], 2);
    assert_pixel_near(pixel_at(&pixels, width, 32, 32), [0, 0, 0, 255], 2);
    assert_pixel_near(pixel_at(&pixels, width, 56, 56), [255, 255, 255, 255], 2);
}
