#[test]
fn gpu_ui_world_space_rect_uses_canvas_transform() {
    let _guard = gpu_test_lock();
    let Some(gpu) = try_init_gpu() else { return };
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
        "ui_world_ldr",
        width,
        height,
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
    );
    let depth = create_depth_texture(gpu, &mut textures, "ui_world_depth", width, height);
    fill_rgba8_texture(gpu, &textures, ldr, width, height, [0, 0, 0, 255]);

    let pipeline_res = UiPipelineRes::new(
        gpu,
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Depth32Float,
    );
    let mut gpu_buffers = UiGpuBuffers::new();
    gpu_buffers.ensure_buffers(gpu.device(), 2, 1, 0, 0, 0, &pipeline_res);
    gpu_buffers.upload_view_matrix(gpu.queue(), width as f32, height as f32);

    let mut draw_list = UiDrawList::new();
    draw_list.rect_instances.push(UiRectInstance {
        position: [16.0, 16.0],
        size: [32.0, 32.0],
        color: [1.0, 0.0, 0.0, 1.0],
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

    let mut world_list = UiWorldSpaceDrawList::new();
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    let camera_entity = world.spawn();
    let canvas_entity = world.spawn();
    world_list.entries.push(UiCanvasDrawEntry {
        entity: canvas_entity,
        target_window: acacia_window::PRIMARY_WINDOW_ID,
        sort_order: 0,
        target_camera: None,
        world_placement: Some(canvas_entity),
        view_index: 1,
        layout_size: [64.0, 64.0],
        screen_rect: None,
        pixels_per_unit: 32.0,
        world_size: [2.0, 2.0],
        depth_test: true,
        face_camera: false,
        batch_start: 0,
        batch_count: 1,
    });

    let camera = Camera3D {
        projection: Projection::Perspective {
            fov_y: std::f32::consts::FRAC_PI_2,
            aspect: 1.0,
            near: 0.1,
            far: 100.0,
        },
        ..Default::default()
    };
    world.add_component(camera_entity, camera.clone());
    // The camera looks along +Z; rotate 180 deg about up to reproduce the old
    // -Z-facing view so the world-space canvas (at -Z) projects to the same pixels.
    let camera_transform = GlobalTransform3D {
        rotation: glam::Quat::from_rotation_y(std::f32::consts::PI),
        ..GlobalTransform3D::identity()
    };
    world.add_component(camera_entity, camera_transform);
    world.add_component(
        canvas_entity,
        GlobalTransform3D {
            position: glam::Vec3::new(0.0, 0.0, -2.0),
            ..GlobalTransform3D::identity()
        },
    );
    world.insert_resource(CurrentRenderCamera {
        entity: Some(camera_entity),
        is_main: true,
        target_texture: None,
    });
    world.insert_resource(CurrentRenderView::from_camera3d(
        camera_entity,
        &camera,
        &camera_transform,
    ));
    world.insert_resource(ScreenSize { width, height });
    world.insert_resource(pipeline_res);
    world.insert_resource(gpu_buffers);
    world.insert_resource(draw_list);
    world.insert_resource(world_list);

    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("ldr", ldr);
    graph.import_texture("depth", depth);
    graph.add_pass("clear_depth", |b| {
        b.write_depth("depth", wgpu::TextureFormat::Depth32Float);
    });
    UiWorldSpaceFeature.build(&mut graph, &world);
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
        .expect("world-space UI graph should execute");

    let pixels = read_rgba8_texture(gpu, &textures, ldr, width, height);
    let center = pixel_at(&pixels, width, 32, 32);
    let outside = pixel_at(&pixels, width, 4, 4);

    assert_eq!(outside, [0, 0, 0, 255]);
    assert!(
        center[0] > 200 && center[1] < 40 && center[2] < 40 && center[3] == 255,
        "expected red world-space UI pixel, got {center:?}"
    );
}

#[test]
fn gpu_ui_world_space_rect_uses_canvas_transform_2d_without_3d_camera() {
    let _guard = gpu_test_lock();
    let Some(gpu) = try_init_gpu() else { return };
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
        "ui_world_2d_ldr",
        width,
        height,
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
    );
    let depth = create_depth_texture(gpu, &mut textures, "ui_world_2d_depth", width, height);
    fill_rgba8_texture(gpu, &textures, ldr, width, height, [0, 0, 0, 255]);

    let pipeline_res = UiPipelineRes::new(
        gpu,
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Depth32Float,
    );
    let mut gpu_buffers = UiGpuBuffers::new();
    gpu_buffers.ensure_buffers(gpu.device(), 2, 1, 0, 0, 0, &pipeline_res);
    gpu_buffers.upload_view_matrix(gpu.queue(), width as f32, height as f32);

    let mut draw_list = UiDrawList::new();
    draw_list.rect_instances.push(UiRectInstance {
        position: [16.0, 16.0],
        size: [32.0, 32.0],
        color: [0.0, 0.0, 1.0, 1.0],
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
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<GlobalTransform2D>("GlobalTransform2D");

    let camera_entity = world.spawn();
    let camera = Camera2D::default();
    let camera_transform = GlobalTransform2D::identity();
    let screen = ScreenSize { width, height };
    let ppu = PixelsPerUnit(32.0);
    world.add_component(camera_entity, camera);
    world.add_component(camera_entity, camera_transform);
    world.insert_resource(screen);
    world.insert_resource(ppu);
    world.insert_resource(CurrentRenderView {
        entity: Some(camera_entity),
        space: RenderViewSpace::World2D,
        view_projection: build_view_projection(&camera, camera_transform.position, &screen, &ppu),
        camera_rotation: glam::Quat::IDENTITY,
        target_texture: None,
    });

    let canvas_entity = world.spawn();
    world.add_component(canvas_entity, GlobalTransform2D::identity());

    let mut world_list = UiWorldSpaceDrawList::new();
    world_list.entries.push(UiCanvasDrawEntry {
        entity: canvas_entity,
        target_window: acacia_window::PRIMARY_WINDOW_ID,
        sort_order: 0,
        target_camera: None,
        world_placement: Some(canvas_entity),
        view_index: 1,
        layout_size: [64.0, 64.0],
        screen_rect: None,
        pixels_per_unit: 32.0,
        world_size: [2.0, 2.0],
        depth_test: true,
        face_camera: false,
        batch_start: 0,
        batch_count: 1,
    });

    world.insert_resource(pipeline_res);
    world.insert_resource(gpu_buffers);
    world.insert_resource(draw_list);
    world.insert_resource(world_list);

    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("ldr", ldr);
    graph.import_texture("depth", depth);
    graph.add_pass("clear_depth", |b| {
        b.write_depth("depth", wgpu::TextureFormat::Depth32Float);
    });
    UiWorldSpaceFeature.build(&mut graph, &world);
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
        .expect("2D world-space UI graph should execute");

    let pixels = read_rgba8_texture(gpu, &textures, ldr, width, height);
    let center = pixel_at(&pixels, width, 32, 32);
    let outside = pixel_at(&pixels, width, 4, 4);

    assert_eq!(outside, [0, 0, 0, 255]);
    assert!(
        center[2] > 200 && center[0] < 40 && center[1] < 40 && center[3] == 255,
        "expected blue 2D world-space UI pixel, got {center:?}"
    );
}
