use super::*;

#[test]
fn gpu_driven_draw_uses_gpu_culled_instance_count() {
    let Some(gpu) = try_init_gpu() else {
        return;
    };

    let start = std::time::Instant::now();
    let width = VIEW_WIDTH;
    let height = VIEW_HEIGHT;

    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let mut bind_groups = BindGroupStore::new();
    let mut samplers = SamplerCache::new();

    // Render straight into an 8-bit linear attachment so the base colour reads
    // back byte-exact (no tonemap / sRGB in the path).
    let target_settings = RenderTargetSettings {
        sample_count: 1,
        hdr_format: wgpu::TextureFormat::Rgba8Unorm,
        ..RenderTargetSettings::default()
    };

    // Camera3D looking down -Z at the origin (identity rotation => forward -Z).
    let cam_pos = Vec3::new(0.0, 0.0, 5.0);
    let fov_y = std::f32::consts::FRAC_PI_3;
    let aspect = width as f32 / height as f32;
    let view = Mat4::look_at_rh(cam_pos, Vec3::ZERO, Vec3::Y);
    let proj = Mat4::perspective_rh(fov_y, aspect, 0.1, 100.0);
    let view_proj = proj * view;

    let model_bg_layout = create_model_bind_group_layout(gpu, &mut bind_groups);
    let camera_ub = CameraUniformBuffer::new(gpu, &mut buffers, &mut bind_groups);
    camera_ub.upload(
        gpu,
        &buffers,
        &CameraUniforms {
            view: view.to_cols_array_2d(),
            proj: proj.to_cols_array_2d(),
            view_proj: view_proj.to_cols_array_2d(),
            inv_view_proj: view_proj.inverse().to_cols_array_2d(),
            camera_position: cam_pos.to_array(),
            near: 0.1,
            far: 100.0,
            _pad_before_vec3: [0.0; 3],
            _padding: [0.0; 4],
        },
    );

    let instance_gpu_buffer = InstanceGpuBuffer::new(gpu, &mut buffers, &mut bind_groups);
    let unlit_pipeline = UnlitPipelineRes::new(
        gpu,
        &mut bind_groups,
        camera_ub.layout,
        model_bg_layout,
        instance_gpu_buffer.bind_group_layout,
        &target_settings,
    );

    // One shared mesh + one shared unlit green material.
    let half = 0.5f32;
    let mesh = facing_quad(half);
    let gpu_mesh = upload_mesh(gpu, &mut buffers, &mesh);

    let material = UnlitMaterial {
        base_color: QUAD_COLOR,
        ..Default::default()
    };
    let white = white_texture(gpu, &mut textures);
    let sampler = samplers.get_or_create(gpu, &wgpu::SamplerDescriptor::default());
    let uniforms = material.to_uniforms();
    let (_mat_buffer, material_bind_group) = UnlitMaterial::create_bind_group_raw(
        gpu,
        &mut buffers,
        &mut bind_groups,
        &textures,
        &samplers,
        unlit_pipeline.material_bg_layout,
        &uniforms,
        white,
        sampler,
    );

    // A model bind group is required by the legacy path's group-2 binding, but
    // the GPU-driven path never sets group 2. Provide one anyway (identity) so
    // the draw command is well-formed.
    let (_model_buffer, model_bind_group) = create_model_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        model_bg_layout,
        &Mat4::IDENTITY,
    );

    // Populate the CPU InstanceBuffer. The camera sits at z=5 looking down -Z
    // with fov_y = 60deg, aspect 1: the vertical view half-extent at z=0 is
    // 5 * tan(30deg) ~= 2.89 world units. Four small quads near the origin are
    // safely inside; five more are placed far to the sides / behind so frustum
    // culling drops them. Expected survivors = 4.
    let mut cpu_instances = InstanceBuffer::new();
    let inside: [Vec3; 4] = [
        Vec3::new(-1.0, -1.0, 0.0),
        Vec3::new(1.0, -1.0, 0.0),
        Vec3::new(1.0, 1.0, 0.0),
        Vec3::new(-1.0, 1.0, 0.0),
    ];
    for p in inside {
        push_instance(&mut cpu_instances, p, half);
    }
    // Far off the left/right/top/bottom of the frustum, and one behind the
    // camera -- all five outside the view frustum.
    let outside: [Vec3; 5] = [
        Vec3::new(-100.0, 0.0, 0.0),
        Vec3::new(100.0, 0.0, 0.0),
        Vec3::new(0.0, 100.0, 0.0),
        Vec3::new(0.0, -100.0, 0.0),
        Vec3::new(0.0, 0.0, 50.0), // behind the camera (camera is at z=5 facing -Z)
    ];
    for p in outside {
        push_instance(&mut cpu_instances, p, half);
    }
    let total_instances = cpu_instances.len();
    let expected_visible = inside.len() as u32;

    // Cross-check the expected count against the CPU frustum the GPU pass uses.
    let cam = Camera3D {
        projection: Projection::Perspective {
            fov_y,
            aspect,
            near: 0.1,
            far: 100.0,
        },
        priority: 0,
        enabled: true,
        ..Default::default()
    };
    let cam_transform = GlobalTransform3D {
        position: cam_pos,
        // Node forward is local +Z, so an identity-rotated camera at +z looks
        // away from the origin. Rotate 180 deg about Y so the frustum derived
        // from this transform looks back along -Z at the geometry, matching the
        // explicit look_at_rh view built for the camera uniform above.
        rotation: Quat::from_rotation_y(std::f32::consts::PI),
        scale: Vec3::ONE,
    };
    let frustum = cam.frustum(&cam_transform);
    let cpu_visible = inside
        .iter()
        .chain(outside.iter())
        .filter(|p| {
            let radius = (half * half + half * half).sqrt();
            frustum.contains_sphere(**p, radius)
        })
        .count() as u32;
    assert_eq!(
        cpu_visible, expected_visible,
        "fixture sanity: CPU frustum should admit exactly the 4 inside instances"
    );

    // Output attachment the forward pass renders into (and we read back).
    let color_target = textures.create(
        gpu,
        &TextureDescriptor {
            label: "gpu_driven_color",
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    // Build the world: camera entity (so the GPU cull pass can find a frustum),
    // the shared draw command, and the GpuDrivenDraw opt-in.
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    let camera_entity = world.spawn();
    world.add_component(camera_entity, cam.clone());
    world.add_component(camera_entity, cam_transform);

    let mut draw_lists = DrawLists::new();
    draw_lists.unlit.push(DrawCommand {
        entity_index: 0,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh,
        vertex_buffer_override: None,
        model_matrix: Mat4::IDENTITY,
        bounds_center: Vec3::ZERO,
        bounds_radius: 1.0,
        material_bind_groups: MaterialPassBindGroups::for_passes(
            MaterialPassMask::FORWARD,
            material_bind_group,
        ),
        model_bind_group,
        alpha_mode: AlphaMode::Opaque,
        pipeline_kind: MaterialPipelineKind::Unlit,
        material_passes: MaterialPassMask::FORWARD,
        casts_shadows: false,
        indirect_args_offset: None,
        sort_key: SortKey::default(),
        crossfade: false,
        double_sided: false,
    });

    world.insert_resource(target_settings);
    world.insert_resource(camera_ub);
    world.insert_resource(unlit_pipeline);
    world.insert_resource(instance_gpu_buffer);
    world.insert_resource(draw_lists);
    world.insert_resource(cpu_instances);
    world.insert_resource(GpuDrivenDraw {
        enabled: true,
        batches: None,
    });

    // Build the graph: GpuCullFeature (frustum only) produces instance_data,
    // indirect_args, visible_instances; OpaqueUnlitFeature consumes them via
    // the GPU-driven branch. A tiny capture pass reads indirect_args and clones
    // its wgpu buffer so we can read back instance_count after execute.
    let mut graph = RenderGraph::new(width, height);
    let cull = GpuCullFeature {
        max_instances: 64,
        hiz_enabled: false,
        multi_batch: None,
        two_phase: None,
    };
    cull.build(&mut graph, &world);

    graph.import_texture("hdr", color_target);
    graph.set_clear_color(CLEAR_COLOR);
    OpaqueUnlitFeature.build(&mut graph, &world);

    // Capture pass: declare a read on indirect_args (keeps it live, orders us
    // after gpu_cull) and clone the resolved wgpu buffer into a shared slot.
    let captured: Arc<Mutex<Option<wgpu::Buffer>>> = Arc::new(Mutex::new(None));
    let captured_for_pass = captured.clone();
    graph.add_pass("capture_indirect_args", move |b| {
        b.read_buffer("indirect_args");
        // Write into hdr so this pass is kept alive by the graph output without
        // clearing it (hdr already has a writer, so this is LoadOp::Load).
        b.write_to("hdr");
        b.set_execute_with_world(move |_ctx, _world, res| {
            let buffer = res
                .resource_names
                .get("indirect_args")
                .and_then(|&id| res.allocations.buffer_handle(id))
                .and_then(|handle| res.buffers.get(handle).ok());
            if let Some(buffer) = buffer {
                *captured_for_pass.lock().unwrap() = Some(buffer.clone());
            }
        });
    });

    graph.set_output("hdr");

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
        .expect("gpu-driven unlit forward graph should execute");

    // --- Primary assertion: indirect_args.instance_count == in-frustum count.
    let indirect_buffer = captured
        .lock()
        .unwrap()
        .take()
        .expect("capture pass should have cloned the indirect_args buffer");
    let gpu_instance_count = read_instance_count(gpu, &indirect_buffer);
    assert_eq!(
        gpu_instance_count, expected_visible,
        "GPU-driven draw must use the GPU-culled instance count: \
         expected {expected_visible} survivors of {total_instances}, got {gpu_instance_count}"
    );

    // --- Secondary assertion: rendered coverage matches the visible subset.
    let pixels = read_rgba8(gpu, &textures, color_target, width, height);
    let at = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * width + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };
    let is_green = |p: [u8; 4]| p[1] > 200 && p[0] < 40 && p[2] < 40;

    let clear_rgb = [
        (CLEAR_COLOR.r * 255.0).round() as u8,
        (CLEAR_COLOR.g * 255.0).round() as u8,
        (CLEAR_COLOR.b * 255.0).round() as u8,
    ];

    // Project each inside instance centre to screen space and assert green.
    let project = |world_pos: Vec3| -> (u32, u32) {
        let clip = view_proj * world_pos.extend(1.0);
        let ndc = clip.truncate() / clip.w;
        let sx = ((ndc.x * 0.5 + 0.5) * width as f32).round() as i32;
        let sy = ((0.5 - ndc.y * 0.5) * height as f32).round() as i32;
        (
            sx.clamp(0, width as i32 - 1) as u32,
            sy.clamp(0, height as i32 - 1) as u32,
        )
    };
    for p in inside {
        let (sx, sy) = project(p);
        let px = at(sx, sy);
        assert!(
            is_green(px),
            "visible instance at {p:?} -> screen ({sx},{sy}) should be green, got {px:?}"
        );
    }

    // Corners must remain clear: none of the visible quads reaches them, and
    // the culled instances must not have been drawn anywhere.
    for (cx, cy) in [
        (0u32, 0u32),
        (width - 1, 0),
        (0, height - 1),
        (width - 1, height - 1),
    ] {
        let corner = at(cx, cy);
        assert!(
            channels_close(corner, clear_rgb, 4),
            "corner ({cx},{cy}) = {corner:?} should be the clear colour {clear_rgb:?}"
        );
    }

    // Count green pixels: must be > 0 (something drew) and < the whole frame
    // (not a full-screen fill), consistent with exactly the visible subset.
    let green_pixels = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .filter(|&(x, y)| is_green(at(x, y)))
        .count();
    assert!(
        green_pixels > 0 && (green_pixels as u32) < width * height,
        "expected bounded green coverage from the {expected_visible} visible quads, \
         got {green_pixels}/{} green pixels",
        width * height
    );

    eprintln!(
        "gpu_driven_instanced_draw: GPU-culled instance_count={gpu_instance_count} \
         (of {total_instances}), green_pixels={green_pixels}, ran in {:.2?}",
        start.elapsed()
    );
}
