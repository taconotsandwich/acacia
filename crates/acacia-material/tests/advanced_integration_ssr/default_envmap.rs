use super::*;

#[test]
fn ssr_default_grey_envmap_when_no_skybox_bound() {
    // When the scene has no `Skybox` resource the SSR feature must still
    // produce a non-zero env-map fallback on miss using its built-in
    // neutral-grey 1x1x6 cubemap. This protects test/runtime paths where
    // a skybox has not been configured: writing zero would re-introduce
    // the visible holes the env-map fallback exists to eliminate.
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
    upload_rg8(gpu, &textures, mr_handle, width, height, [255, 0]);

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
        [0.0, 1.0, 1.0, 1.0],
    );

    let ssr_result_handle = create_texture(
        gpu,
        &mut textures,
        "ssr_result_readback_default_env",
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
    // No Skybox resource is inserted: SSR must synthesise its grey fallback.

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
        .expect("ssr graph should execute with default env cubemap");

    let pixels = read_rgba16f_texture(gpu, &textures, ssr_result_handle, width, height);
    let center = pixels[((height / 2) * width + (width / 2)) as usize];
    // Default cubemap is 0.5 grey on every face; expect roughly equal RGB
    // weighted by the roughness fade. The exact value depends on the fade,
    // but RGB should be balanced and non-zero.
    let mag = pixel_magnitude(center);
    assert!(
        mag > 0.05,
        "centre pixel should sample the default grey env-map (got {center:?})"
    );
    let max_channel = center[0].max(center[1]).max(center[2]);
    let min_channel = center[0].min(center[1]).min(center[2]);
    assert!(
        max_channel - min_channel < 0.05,
        "default env-map is grey, RGB should be balanced (got {center:?})"
    );
}
