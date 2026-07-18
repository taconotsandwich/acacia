use super::*;

#[test]
fn gpu_skybox_renders_cubemap_pixels() {
    let Some(gpu) = try_init_gpu() else { return };
    let width = 64u32;
    let height = 64u32;
    let mut textures = acacia_gpu::TextureStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let mut pool = acacia_gpu::TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = acacia_gpu::PipelineCache::new();
    let mut bind_groups = acacia_gpu::BindGroupStore::new();
    let samplers = acacia_gpu::SamplerCache::new();

    let target_settings = acacia_render::RenderTargetSettings {
        hdr_format: wgpu::TextureFormat::Rgba16Float,
        ldr_format: wgpu::TextureFormat::Rgba8Unorm,
        depth_format: wgpu::TextureFormat::Depth32Float,
        sample_count: 1,
        ..acacia_render::RenderTargetSettings::default()
    };
    let output = create_rgba8_texture(
        gpu,
        &mut textures,
        "skybox_output",
        width,
        height,
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
    );

    let camera_ub = CameraUniformBuffer::new(gpu, &mut buffers, &mut bind_groups);
    let view = glam::Mat4::IDENTITY;
    let proj = glam::Mat4::IDENTITY;
    let view_proj = proj * view;
    let uniforms = CameraUniforms {
        view: view.to_cols_array_2d(),
        proj: proj.to_cols_array_2d(),
        view_proj: view_proj.to_cols_array_2d(),
        inv_view_proj: view_proj.inverse().to_cols_array_2d(),
        camera_position: [0.0, 0.0, 0.0],
        near: 0.1,
        far: 100.0,
        _pad_before_vec3: [0.0; 3],
        _padding: [0.0; 4],
    };
    camera_ub.upload(gpu, &buffers, &uniforms);

    let cube_texture = gpu.device().create_texture(&wgpu::TextureDescriptor {
        label: Some("green_skybox_cube"),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 6,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for face in 0..6 {
        gpu.queue().write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &cube_texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: face,
                },
                aspect: wgpu::TextureAspect::All,
            },
            &[0, 255, 0, 255],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
    }
    let cube_view = cube_texture.create_view(&wgpu::TextureViewDescriptor {
        label: Some("green_skybox_cube_view"),
        dimension: Some(wgpu::TextureViewDimension::Cube),
        array_layer_count: Some(6),
        ..Default::default()
    });

    let skybox_res = SkyboxPipelineRes::new(
        gpu,
        bind_groups.get_layout(camera_ub.layout).unwrap(),
        &cube_view,
        1.0,
        &target_settings,
    );
    let mut world = World::new();
    world.insert_resource(target_settings);
    world.insert_resource(camera_ub);
    world.insert_resource(skybox_res);
    world.insert_resource(acacia_render::skybox::Skybox {
        cubemap: acacia_gpu::TextureHandle::PLACEHOLDER,
        intensity: 1.0,
        enabled: true,
    });
    world.insert_resource(acacia_render::camera::CurrentRenderCameraOutput {
        clear_mode: acacia_render::CameraClearMode::Skybox,
        clears_color: true,
        clears_depth: true,
        draws_skybox: true,
    });
    world.insert_resource(FullscreenPipelineRes::new(gpu));

    let mut graph = RenderGraph::new(width, height);
    graph.add_pass("camera_target", |b| {
        b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
        b.write_depth("depth", wgpu::TextureFormat::Depth32Float);
    });
    acacia_material::SkyboxFeature.build(&mut graph, &world);
    TonemapFeature::new().build(&mut graph, &world);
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
        .expect("skybox graph should execute");

    let pixels = read_rgba8_texture(gpu, &textures, output, width, height);
    let center = pixel_at(&pixels, width, width / 2, height / 2);
    assert!(
        center[1] > 80
            && center[1] > center[0].saturating_add(40)
            && center[1] > center[2].saturating_add(40),
        "expected green skybox pixel, got {center:?}"
    );
}
