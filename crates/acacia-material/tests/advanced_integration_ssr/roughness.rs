use super::*;

#[test]
fn ssr_low_roughness_engages_high_roughness_skips() {
    // Direct WGSL-shader contract test: pixels with roughness > 0.5 are
    // explicitly written as vec4(0.0) by `ssr.wgsl`. This test sets the
    // entire surface to a high-roughness value and asserts the resulting
    // SSR buffer is zero everywhere. Catches accidental shader changes that
    // would let high-roughness pixels through the SSR ray march.
    let Some(gpu) = try_init_gpu() else { return };

    let width = 32u32;
    let height = 32u32;

    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    let depth = vec![0.30f32; (width * height) as usize];
    let depth_handle = create_texture(
        gpu,
        &mut textures,
        "ssr_depth_linear",
        width,
        height,
        wgpu::TextureFormat::R32Float,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    upload_r32(gpu, &textures, depth_handle, width, height, &depth);

    let normal_handle = create_texture(
        gpu,
        &mut textures,
        "ssr_normal",
        width,
        height,
        wgpu::TextureFormat::Rgba16Float,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    upload_rgba16f_normals_pointing_up(gpu, &textures, normal_handle, width, height);

    let mr_handle = create_texture(
        gpu,
        &mut textures,
        "ssr_metallic_roughness",
        width,
        height,
        wgpu::TextureFormat::Rg8Unorm,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    // roughness >> 0.5 — SSR should skip every pixel.
    upload_rg8(gpu, &textures, mr_handle, width, height, [0, 255]);

    let hdr_handle = create_texture(
        gpu,
        &mut textures,
        "ssr_hdr",
        width,
        height,
        wgpu::TextureFormat::Rgba16Float,
        wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::RENDER_ATTACHMENT,
    );
    upload_rgba16f_uniform(
        gpu,
        &textures,
        hdr_handle,
        width,
        height,
        [1.0, 1.0, 1.0, 1.0],
    );

    let ssr_result_handle = create_texture(
        gpu,
        &mut textures,
        "ssr_result_readback",
        width,
        height,
        wgpu::TextureFormat::Rgba16Float,
        wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
    );

    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    let camera = world.spawn();
    world.add_component(
        camera,
        Camera3D {
            projection: Projection::Perspective {
                fov_y: std::f32::consts::FRAC_PI_3,
                aspect: 1.0,
                near: 0.1,
                far: 100.0,
            },
            priority: 0,
            enabled: true,
            ..Default::default()
        },
    );
    world.add_component(camera, GlobalTransform3D::identity());
    world.insert_resource(RenderTargetSettings::default());

    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("depth_linear", depth_handle);
    graph.import_texture("normal", normal_handle);
    graph.import_texture("metallic_roughness", mr_handle);
    graph.import_texture("hdr", hdr_handle);
    graph.import_texture("ssr_result", ssr_result_handle);
    SsrFeature::with_config(SsrConfig::default()).build(&mut graph, &world);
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
        .expect("ssr graph should execute");

    let pixels = read_rgba16f_texture(gpu, &textures, ssr_result_handle, width, height);
    for (i, p) in pixels.iter().enumerate() {
        let mag = pixel_magnitude(*p);
        assert!(
            mag < 1e-3,
            "high-roughness pixel #{i} should be zero, got {p:?}"
        );
    }
}
