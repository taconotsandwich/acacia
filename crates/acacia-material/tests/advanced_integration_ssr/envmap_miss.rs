use super::*;

#[test]
fn ssr_samples_envmap_on_offscreen_miss() {
    // Validates the env-map fallback contract:
    //   * Smooth reflective surfaces (roughness <= 0.5) take part in the SSR
    //     ray march.
    //   * Off-screen / no-hit rays sample the bound skybox cubemap and
    //     write that colour to `ssr_result` instead of `vec4(0.0)`.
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

    // Depth: flat plane near the camera; rays will run off-screen quickly.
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

    // Normal: camera-facing.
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

    // metallic_roughness: low roughness (=0) so SSR considers every pixel.
    // The shader bails out for roughness > 0.5.
    let mr_handle = create_texture(
        gpu,
        &mut textures,
        "ssr_metallic_roughness",
        width,
        height,
        wgpu::TextureFormat::Rg8Unorm,
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
    );
    // R = metallic, G = roughness. Set roughness = 0 by setting G = 0.
    upload_rg8(gpu, &textures, mr_handle, width, height, [255, 0]);

    // HDR scene color: bright cyan so successful hits are easy to detect.
    // hdr: rendered by the lighting stage in a real frame; here we pre-fill
    // it with a uniform cyan so SSR-hit pixels would pick it up if they
    // matched. Must support TEXTURE_BINDING for SSR's read, COPY_DST for the
    // upload, and RENDER_ATTACHMENT for the composite pass's write.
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

    // ssr_result we own and read back. STORAGE_BINDING for the compute pass,
    // TEXTURE_BINDING for the composite pass's sampling, COPY_SRC for readback.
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

    // Build a graph that runs the ssr compute pass AND its companion
    // ssr_composite pass (SsrFeature::build registers both). hdr is the
    // graph output to keep both passes live.
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    let camera = world.spawn();
    world.add_component(
        camera,
        Camera3D {
            projection: Projection::Perspective {
                fov_y: std::f32::consts::FRAC_PI_3,
                aspect: width as f32 / height as f32,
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

    // Solid red skybox so any sampled env-map pixel has a colour that
    // cannot be confused with the cyan HDR scene texture, the green miss
    // fallback texture, or grey ambient.
    install_solid_color_skybox(gpu, &mut textures, &mut world, [255, 0, 0, 255]);

    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("depth_linear", depth_handle);
    graph.import_texture("normal", normal_handle);
    graph.import_texture("metallic_roughness", mr_handle);
    graph.import_texture("hdr", hdr_handle);
    graph.import_texture("ssr_result", ssr_result_handle);
    SsrFeature::with_config(SsrConfig {
        max_steps: 32,
        thickness: 0.5,
        max_distance: 10.0,
        enabled: true,
        history_weight: 0.85,
    })
    .build(&mut graph, &world);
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

    // A camera-facing plane reflects view rays straight back. They always
    // exit the screen behind the camera and never hit scene geometry, so
    // every SSR sample for this scene takes the env-map fallback path.
    // Expect red-channel dominant pixels (the bound skybox is solid red).
    let off_screen_offsets = [(0, 0), (5, 5), (width - 5, height - 5), (width / 2, 0)];
    for (x, y) in off_screen_offsets {
        let p = pixels[(y * width + x) as usize];
        assert!(
            p[0] > 0.1,
            "off-screen pixel at ({x},{y}) should sample the red env-map; got {p:?}"
        );
        assert!(
            p[0] > p[1] + 0.1 && p[0] > p[2] + 0.1,
            "off-screen pixel at ({x},{y}) red channel should dominate (env-map is solid red); got {p:?}"
        );
        // Alpha is the SSR fade weight; the composite shader uses it as the
        // blend factor with HDR. For the env-map miss it carries the
        // roughness fade.
        assert!(
            p[3] > 0.0 && p[3] <= 1.0,
            "off-screen pixel at ({x},{y}) should have a positive fade alpha; got {p:?}"
        );
    }

    // Sanity: the output buffer was actually written by the shader (it's not
    // just the storage texture's initial garbage).
    let any_nan = pixels.iter().any(|p| p.iter().any(|c| c.is_nan()));
    assert!(!any_nan, "ssr_result has NaN pixels");
    let all_finite = pixels.iter().all(|p| p.iter().all(|c| c.is_finite()));
    assert!(all_finite, "ssr_result has non-finite pixels");
}
