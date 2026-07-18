use super::*;

#[test]
fn gpu_full_pipeline_renders_nonblack() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut textures = acacia_gpu::TextureStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let mut pool = acacia_gpu::TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = acacia_gpu::PipelineCache::new();
    let mut bind_groups = acacia_gpu::BindGroupStore::new();
    let mut samplers = acacia_gpu::SamplerCache::new();

    let white_fallback = create_white_fallback_texture(gpu, &mut textures);
    let material_sampler = samplers.get_or_create(
        gpu,
        &wgpu::SamplerDescriptor {
            label: Some("material_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        },
    );

    // 1. Camera3D uniform buffer
    let camera_ub = CameraUniformBuffer::new(gpu, &mut buffers, &mut bind_groups);

    // 2. Upload camera uniforms (perspective, looking at origin from z=5)
    let view = glam::Mat4::look_at_rh(
        glam::Vec3::new(0.0, 0.0, 5.0),
        glam::Vec3::ZERO,
        glam::Vec3::Y,
    );
    let proj = glam::Mat4::perspective_rh(std::f32::consts::FRAC_PI_4, 1.0, 0.1, 100.0);
    let view_proj = proj * view;
    let inv_view_proj = view_proj.inverse();
    let uniforms = CameraUniforms {
        view: view.to_cols_array_2d(),
        proj: proj.to_cols_array_2d(),
        view_proj: view_proj.to_cols_array_2d(),
        inv_view_proj: inv_view_proj.to_cols_array_2d(),
        camera_position: [0.0, 0.0, 5.0],
        near: 0.1,
        far: 100.0,
        _pad_before_vec3: [0.0; 3],
        _padding: [0.0; 4],
    };
    camera_ub.upload(gpu, &buffers, &uniforms);

    // 3. Bind group layouts and pipeline resources
    let model_bg_layout = acacia_material::create_model_bind_group_layout(gpu, &mut bind_groups);
    let target_settings = acacia_render::RenderTargetSettings::default();
    let instance_gpu_buffer =
        acacia_material::InstanceGpuBuffer::new(gpu, &mut buffers, &mut bind_groups);
    let instance_bg_layout = instance_gpu_buffer.bind_group_layout;
    let unlit_pipeline_res = UnlitPipelineRes::new(
        gpu,
        &mut bind_groups,
        camera_ub.layout,
        model_bg_layout,
        instance_bg_layout,
        &target_settings,
    );
    let fullscreen_pipeline_res = FullscreenPipelineRes::new(gpu);

    // 4. Create a simple triangle mesh using the canonical surface layout.
    let positions: [[f32; 3]; 3] = [[2.0, 2.0, 0.0], [2.5, 2.0, 0.0], [2.25, 2.5, 0.0]];
    let override_positions: [[f32; 3]; 3] = [[-0.5, -0.5, 0.0], [0.5, -0.5, 0.0], [0.0, 0.5, 0.0]];
    let normals: [[f32; 3]; 3] = [[0.0, 0.0, 1.0]; 3];
    let uvs: [[f32; 2]; 3] = [[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]];
    let indices: [u32; 3] = [0, 1, 2];

    let mut vertex_data = Vec::new();
    for i in 0..3 {
        vertex_data.extend_from_slice(bytemuck::bytes_of(&positions[i]));
        vertex_data.extend_from_slice(bytemuck::bytes_of(&normals[i]));
        vertex_data.extend_from_slice(bytemuck::bytes_of(&uvs[i]));
        vertex_data.extend_from_slice(bytemuck::bytes_of(&[1.0_f32, 1.0, 1.0, 1.0]));
        vertex_data.extend_from_slice(bytemuck::bytes_of(&[1.0_f32, 0.0, 0.0, 1.0]));
    }

    let vertex_buffer =
        buffers.create_init(gpu, "test_vb", &vertex_data, wgpu::BufferUsages::VERTEX);
    let mut override_vertex_data = Vec::new();
    for i in 0..3 {
        override_vertex_data.extend_from_slice(bytemuck::bytes_of(&override_positions[i]));
        override_vertex_data.extend_from_slice(bytemuck::bytes_of(&normals[i]));
        override_vertex_data.extend_from_slice(bytemuck::bytes_of(&uvs[i]));
        override_vertex_data.extend_from_slice(bytemuck::bytes_of(&[1.0_f32, 1.0, 1.0, 1.0]));
        override_vertex_data.extend_from_slice(bytemuck::bytes_of(&[1.0_f32, 0.0, 0.0, 1.0]));
    }
    let override_vertex_buffer = buffers.create_init(
        gpu,
        "test_override_vb",
        &override_vertex_data,
        wgpu::BufferUsages::VERTEX,
    );
    let index_data = bytemuck::cast_slice::<u32, u8>(&indices);
    let index_buffer = buffers.create_init(gpu, "test_ib", index_data, wgpu::BufferUsages::INDEX);

    let gpu_mesh = acacia_render::GpuMesh {
        vertex_buffer,
        index_buffer,
        vertex_count: 3,
        index_count: 3,
        vertex_format: acacia_mesh::VertexFormat::PositionNormalUv,
    };

    // 5. Create material bind groups: opaque red and transparent green.
    let opaque_mat = UnlitMaterial {
        base_color: [1.0, 0.0, 0.0, 1.0],
        ..Default::default()
    };
    let transparent_mat = UnlitMaterial {
        base_color: [0.0, 1.0, 0.0, 0.5],
        alpha_mode: AlphaMode::Blend,
        ..Default::default()
    };
    let mat_bg_layout = unlit_pipeline_res.material_bg_layout;
    let (_opaque_mat_buf, opaque_mat_bg) = opaque_mat.create_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        &textures,
        &samplers,
        mat_bg_layout,
        white_fallback,
        material_sampler,
    );
    let (_transparent_mat_buf, transparent_mat_bg) = transparent_mat.create_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        &textures,
        &samplers,
        mat_bg_layout,
        white_fallback,
        material_sampler,
    );

    // 6. Create model bind groups. The transparent triangle is slightly closer
    // to the camera so it passes the depth test without writing depth.
    let opaque_model = glam::Mat4::IDENTITY;
    let (_opaque_model_buf, opaque_model_bg) = acacia_material::create_model_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        model_bg_layout,
        &opaque_model,
    );
    let transparent_model = glam::Mat4::from_translation(glam::Vec3::new(0.0, 0.0, 0.1));
    let (_transparent_model_buf, transparent_model_bg) = acacia_material::create_model_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        model_bg_layout,
        &transparent_model,
    );

    // 7. Build draw lists for the opaque and transparent passes.
    let mut draw_lists = DrawLists::new();
    draw_lists.unlit.push(acacia_material::DrawCommand {
        entity_index: 0,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: gpu_mesh.clone(),
        vertex_buffer_override: Some(override_vertex_buffer),
        model_matrix: opaque_model,
        bounds_center: glam::Vec3::ZERO,
        bounds_radius: 1.0,
        material_bind_groups: acacia_material::MaterialPassBindGroups::for_passes(
            acacia_material::MaterialPassMask::FORWARD,
            opaque_mat_bg,
        ),
        model_bind_group: opaque_model_bg,
        alpha_mode: AlphaMode::Opaque,
        pipeline_kind: acacia_material::MaterialPipelineKind::Unlit,
        material_passes: acacia_material::MaterialPassMask::FORWARD,
        casts_shadows: true,
        indirect_args_offset: None,
        sort_key: acacia_material::SortKey::default(),
        crossfade: false,
        double_sided: false,
    });
    let transparent_passes = acacia_material::MaterialPassMask::FORWARD
        .union(acacia_material::MaterialPassMask::TRANSPARENT);
    draw_lists.transparent.push(acacia_material::DrawCommand {
        entity_index: 1,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh,
        vertex_buffer_override: Some(override_vertex_buffer),
        model_matrix: transparent_model,
        bounds_center: glam::Vec3::new(0.0, 0.0, 0.1),
        bounds_radius: 1.0,
        material_bind_groups: acacia_material::MaterialPassBindGroups::for_passes(
            transparent_passes,
            transparent_mat_bg,
        ),
        model_bind_group: transparent_model_bg,
        alpha_mode: AlphaMode::Blend,
        pipeline_kind: acacia_material::MaterialPipelineKind::Unlit,
        material_passes: transparent_passes,
        casts_shadows: false,
        indirect_args_offset: None,
        sort_key: acacia_material::SortKey::encode_transparent(0, 1, 0.0, 1),
        crossfade: false,
        double_sided: false,
    });

    // 8. Insert resources into ECS World
    let mut world = World::new();
    world.insert_resource(camera_ub);
    world.insert_resource(unlit_pipeline_res);
    world.insert_resource(fullscreen_pipeline_res);
    world.insert_resource(draw_lists);
    world.insert_resource(instance_gpu_buffer);

    // 9. Create output texture (Rgba8UnormSrgb, 64x64)
    let width = 64u32;
    let height = 64u32;
    let output_handle = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: "swapchain",
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    // 10. Build and execute the visible ARP path.
    let mut graph = RenderGraph::new(width, height);
    OpaqueUnlitFeature.build(&mut graph, &world);
    TransparentFeature.build(&mut graph, &world);
    TonemapFeature::new().build(&mut graph, &world);
    graph.import_texture("swapchain", output_handle);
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
        .expect("render graph execution should succeed");

    // 11. Readback pixels and verify at least some are non-black
    let bytes_per_row = width * 4;
    let total_bytes = (bytes_per_row * height) as u64;

    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback_staging"),
        size: total_bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let texture = textures.texture(output_handle).unwrap();
    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: None,
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        tx.send(result).unwrap();
    });
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    rx.recv().unwrap().unwrap();

    let data = slice.get_mapped_range();
    let nonblack_count = data
        .chunks(4)
        .filter(|pixel| pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0)
        .count();
    let center = pixel_at(&data, width, width / 2, height / 2);
    let corner = pixel_at(&data, width, 4, 4);

    assert!(
        nonblack_count > 0,
        "expected at least some non-black pixels from the test triangles, but all {} pixels were black",
        data.len() / 4
    );
    assert!(
        center[0] > 50 && center[1] > 50 && center[2] < 40,
        "expected center pixel to show transparent green blended over opaque red, got {center:?}"
    );
    assert_pixel_near(corner, [0, 0, 0, 255], 3);
}

// ---------------------------------------------------------------------------
// GPU integration: full deferred shadow path (gbuffer -> CSM -> lighting)
//
// Correctness gate for the multiview-shadow change: this drives a real
// directional shadow through the deferred lighting pass (`HAS_SHADOWS`) and
// asserts that a receiver pixel inside the occluder's shadow is measurably
// darker than a receiver pixel on the lit part of the same surface.
// ---------------------------------------------------------------------------
