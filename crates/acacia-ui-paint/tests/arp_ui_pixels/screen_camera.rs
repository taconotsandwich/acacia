fn screen_camera_rect_pixels_at(
    depth_test: bool,
    width: u32,
    height: u32,
    layout_size: [f32; 2],
    screen_rect: Option<[i32; 4]>,
    outside_xy: (u32, u32),
    inside_xy: (u32, u32),
) -> Option<([u8; 4], [u8; 4])> {
    let _guard = gpu_test_lock();
    let gpu = try_init_gpu()?;
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let ldr = create_rgba8_texture(
        gpu,
        &mut textures,
        "ui_screen_camera_ldr",
        width,
        height,
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
    );
    let depth = create_depth_texture(gpu, &mut textures, "ui_screen_camera_depth", width, height);
    fill_rgba8_texture(gpu, &textures, ldr, width, height, [0, 0, 0, 255]);

    let pipeline_res = UiPipelineRes::new(
        gpu,
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Depth32Float,
    );
    let mut gpu_buffers = UiGpuBuffers::new();
    let view_index = if screen_rect.is_some() { 1 } else { 0 };
    let view_count = view_index + 1;
    gpu_buffers.ensure_buffers(gpu.device(), view_count, 1, 0, 0, 0, &pipeline_res);
    gpu_buffers.upload_view_matrix(gpu.queue(), width as f32, height as f32);
    if view_index != 0 {
        gpu_buffers.upload_orthographic_view_matrix_at(
            gpu.queue(),
            view_index,
            layout_size[0],
            layout_size[1],
        );
    }

    let mut draw_list = UiDrawList::new();
    draw_list.rect_instances.push(UiRectInstance {
        position: [20.0, 20.0],
        size: [20.0, 20.0],
        color: [0.0, 1.0, 0.0, 1.0],
        corner_radii: [0.0; 4],
        border_widths: [0.0; 4],
    });
    draw_list.batches.push(UiBatch {
        kind: BatchKind::Rect,
        instance_start: 0,
        instance_count: 1,
        scissor: None,
        image_key: None,
    });
    gpu_buffers.upload_rect_instances(gpu.queue(), &draw_list.rect_instances);

    let mut camera_list = UiScreenCameraDrawList::new();
    let camera_entity = Entity::new(0, 2);
    camera_list.entries.push(UiCanvasDrawEntry {
        entity: Entity::new(0, 1),
        target_window: acacia_window::PRIMARY_WINDOW_ID,
        sort_order: 0,
        target_camera: Some(camera_entity),
        world_placement: None,
        view_index: view_index as u32,
        layout_size,
        screen_rect,
        pixels_per_unit: 100.0,
        world_size: [1.0, 1.0],
        depth_test,
        face_camera: false,
        batch_start: 0,
        batch_count: 1,
    });

    let mut world = World::new();
    world.insert_resource(CurrentRenderCamera {
        entity: Some(camera_entity),
        is_main: true,
        target_texture: None,
    });
    world.insert_resource(pipeline_res);
    world.insert_resource(gpu_buffers);
    world.insert_resource(draw_list);
    world.insert_resource(camera_list);

    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("ldr", ldr);
    graph.import_texture("depth", depth);
    graph.add_pass("clear_depth", |b| {
        b.write_depth("depth", wgpu::TextureFormat::Depth32Float);
    });
    UiScreenCameraFeature.build(&mut graph, &world);
    graph.set_output("ldr");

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
        .expect("screen-camera UI graph should execute");

    let pixels = read_rgba8_texture(gpu, &textures, ldr, width, height);
    let outside = pixel_at(&pixels, width, outside_xy.0, outside_xy.1);
    let inside = pixel_at(&pixels, width, inside_xy.0, inside_xy.1);

    Some((outside, inside))
}

fn screen_camera_rect_pixels(depth_test: bool) -> Option<([u8; 4], [u8; 4])> {
    screen_camera_rect_pixels_at(depth_test, 64, 64, [64.0, 64.0], None, (8, 8), (28, 28))
}

#[test]
fn gpu_ui_screen_camera_rect_paints_current_camera_pixels() {
    let Some((outside, inside)) = screen_camera_rect_pixels(true) else {
        return;
    };

    assert_eq!(outside, [0, 0, 0, 255]);
    assert!(
        inside[1] > 200 && inside[0] < 40 && inside[2] < 40 && inside[3] == 255,
        "expected green screen-camera UI pixel, got {inside:?}"
    );
}

#[test]
fn gpu_ui_screen_camera_rect_without_depth_test_uses_depth_compatible_pipeline() {
    let Some((outside, inside)) = screen_camera_rect_pixels(false) else {
        return;
    };

    assert_eq!(outside, [0, 0, 0, 255]);
    assert!(
        inside[1] > 200 && inside[0] < 40 && inside[2] < 40 && inside[3] == 255,
        "expected green screen-camera UI pixel, got {inside:?}"
    );
}

#[test]
fn gpu_ui_screen_camera_rect_respects_entry_screen_rect() {
    let Some((outside, inside)) = screen_camera_rect_pixels_at(
        true,
        128,
        64,
        [64.0, 64.0],
        Some([32, 0, 64, 64]),
        (28, 28),
        (60, 28),
    ) else {
        return;
    };

    assert_eq!(outside, [0, 0, 0, 255]);
    assert!(
        inside[1] > 200 && inside[0] < 40 && inside[2] < 40 && inside[3] == 255,
        "expected green constrained screen-camera UI pixel, got {inside:?}"
    );
}

