fn targeted_screen_camera_pixel(
    authoring_preview: bool,
    insert_current_camera: bool,
) -> Option<[u8; 4]> {
    let _guard = gpu_test_lock();
    let gpu = try_init_gpu()?;
    let width = 64u32;
    let height = 64u32;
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
        "ui_targeted_screen_camera_ldr",
        width,
        height,
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
    );
    let depth = create_depth_texture(
        gpu,
        &mut textures,
        "ui_targeted_screen_camera_depth",
        width,
        height,
    );
    fill_rgba8_texture(gpu, &textures, ldr, width, height, [0, 0, 0, 255]);

    let pipeline_res = UiPipelineRes::new(
        gpu,
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Depth32Float,
    );
    let mut gpu_buffers = UiGpuBuffers::new();
    let screen_rect = authoring_preview.then_some([0, 0, width as i32, height as i32]);
    let view_index = if screen_rect.is_some() { 1 } else { 0 };
    gpu_buffers.ensure_buffers(gpu.device(), view_index + 1, 1, 0, 0, 0, &pipeline_res);
    gpu_buffers.upload_view_matrix(gpu.queue(), width as f32, height as f32);
    if view_index != 0 {
        gpu_buffers.upload_orthographic_view_matrix_at(
            gpu.queue(),
            view_index,
            width as f32,
            height as f32,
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

    let mut world = World::new();
    let editor_camera = world.spawn();
    let authored_camera = world.spawn();
    let mut camera_list = UiScreenCameraDrawList::new();
    camera_list.entries.push(UiCanvasDrawEntry {
        entity: Entity::new(0, 1),
        target_window: acacia_window::PRIMARY_WINDOW_ID,
        sort_order: 0,
        target_camera: Some(authored_camera),
        world_placement: None,
        view_index: view_index as u32,
        layout_size: [width as f32, height as f32],
        screen_rect,
        pixels_per_unit: 100.0,
        world_size: [1.0, 1.0],
        depth_test: true,
        face_camera: false,
        batch_start: 0,
        batch_count: 1,
    });

    if insert_current_camera {
        world.insert_resource(CurrentRenderCamera {
            entity: Some(editor_camera),
            is_main: true,
            target_texture: None,
        });
    }
    if authoring_preview {
        let mut preview = UiScreenCameraAuthoringPreview::default();
        preview.set_main_target(
            authored_camera,
            [0, 0, width as i32, height as i32],
            [width, height],
            1.0,
        );
        world.insert_resource(preview);
    }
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
        .expect("targeted screen-camera UI graph should execute");

    let pixels = read_rgba8_texture(gpu, &textures, ldr, width, height);
    Some(pixel_at(&pixels, width, 28, 28))
}

#[test]
fn gpu_ui_screen_camera_targeted_entry_is_filtered_without_authoring_preview() {
    let Some(inside) = targeted_screen_camera_pixel(false, true) else {
        return;
    };

    assert_eq!(inside, [0, 0, 0, 255]);
}

#[test]
fn gpu_ui_screen_camera_authoring_preview_paints_targeted_entry() {
    let Some(inside) = targeted_screen_camera_pixel(true, true) else {
        return;
    };

    assert!(
        inside[1] > 200 && inside[0] < 40 && inside[2] < 40 && inside[3] == 255,
        "expected green targeted screen-camera UI pixel, got {inside:?}"
    );
}

#[test]
fn gpu_ui_screen_camera_authoring_preview_paints_without_current_3d_camera() {
    let Some(inside) = targeted_screen_camera_pixel(true, false) else {
        return;
    };

    assert!(
        inside[1] > 200 && inside[0] < 40 && inside[2] < 40 && inside[3] == 255,
        "expected green 2D authoring screen-camera UI pixel, got {inside:?}"
    );
}
