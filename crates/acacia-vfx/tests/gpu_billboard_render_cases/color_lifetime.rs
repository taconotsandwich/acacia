/// Record one frame with a chosen simulation variant and baked LUT buffer.
fn run_frame_with_luts(
    gpu: &GpuDevice,
    pipelines: &VfxGpuPipelines,
    buffers: &ParticleGpuBuffers,
    params: &SimParams,
    variant: &ParticleVariantKey,
    luts: &OverLifetimeLuts,
) {
    use wgpu::util::DeviceExt;
    let device = gpu.device();
    let params_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("test.gpu_bb.colt.params"),
        contents: bytemuck::bytes_of(params),
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    });
    let sim_pipeline = pipelines
        .sim_pipeline(variant)
        .expect("requested sim variant must be built before run_frame_with_luts");
    let mesh = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("test.gpu_bb.colt.mesh.dummy"),
        contents: bytemuck::bytes_of(&MeshTriangleGpu::default()),
        usage: wgpu::BufferUsages::STORAGE,
    });
    let luts_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("test.gpu_bb.colt.luts"),
        contents: bytemuck::bytes_of(luts),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("test.gpu_bb.colt.compute_encoder"),
    });
    pipelines.record_emitter_frame(
        device,
        &mut encoder,
        buffers,
        &params_buf,
        &mesh,
        &luts_buf,
        sim_pipeline,
        params.spawn_count,
        params.capacity,
    );
    gpu.submit(encoder.finish());
}

#[test]
fn gpu_color_over_lifetime_renders_sampled_color_on_gpu() {
    use acacia_vfx::effect::{ModifierDesc, ParticleEffect};
    use acacia_vfx::{CurveKey, Gradient};
    use glam::Vec4;

    let Some(gpu) = try_init_gpu() else { return };
    let device = gpu.device();
    let queue = gpu.queue();

    // Opaque red -> blue gradient. At life_t = 0.5 the color is (0.5, 0, 0.5)
    // (purple): R and B significant, G ~0 — clearly NOT the white the old path
    // rendered. Opaque (alpha 1) so the composite over black is the particle RGB.
    let gradient = Gradient::from_keys(vec![
        CurveKey::new(0.0, Vec4::new(1.0, 0.0, 0.0, 1.0)),
        CurveKey::new(1.0, Vec4::new(0.0, 0.0, 1.0, 1.0)),
    ]);
    let effect = ParticleEffect {
        modifiers: vec![ModifierDesc::ColorOverLifetime {
            gradient: gradient.clone(),
        }],
        ..Default::default()
    };
    let variant = ParticleVariantKey::from_modifiers(&effect.modifiers);
    let luts = OverLifetimeLuts::from_effect(&effect);

    let mut pipelines = VfxGpuPipelines::new(gpu);
    pipelines.ensure_sim_variant(device, &variant);

    let mut pool = BufferPool::default();
    let buffers = ParticleGpuBuffers::acquire(device, queue, &mut pool, CAPACITY);

    // Spawn N at the origin (speed 0) on frame 1 only, then age them with spawn-0
    // sim frames. With the file's DT = 0.01 and LIFETIME = 0.1, five total frames
    // age the cohort to age == 5*DT == 0.05, i.e. life_t == 0.5 — the gradient
    // midpoint (purple). The lifetime is local (the spawned particles persist all
    // five frames: they only die once age >= lifetime, which is after frame 10).
    const N: u32 = 12;
    const LIFETIME: f32 = 0.1;
    let lifetime_range = [0.0, 0.0, LIFETIME, LIFETIME]; // speed 0 => stay at origin
    let mk_params = |spawn_count: u32, elapsed: f32| SimParams {
        capacity: CAPACITY,
        spawn_count,
        delta_time: DT,
        elapsed,
        speed_lifetime_range: lifetime_range,
        spawn_base_seed: 0x5EED_1234,
        emitter_position: [0.0, 0.0, 0.0],
        // Spawn authored white; the color-over-lifetime block overwrites it each
        // sim frame, so the rendered color comes from the gradient, not this.
        start_color: [1.0, 1.0, 1.0, 1.0],
        start_size: 1.0,
        ..Default::default()
    };
    // 5 frames: spawn N on frame 1 only, then age. age after frame k == k * DT, so
    // frame 5 -> age 0.05 -> life_t 0.5 (with LIFETIME 0.1).
    let mut elapsed = 0.0f32;
    for frame in 1..=5u32 {
        elapsed += DT;
        let spawn = if frame == 1 { N } else { 0 };
        run_frame_with_luts(
            gpu,
            &pipelines,
            &buffers,
            &mk_params(spawn, elapsed),
            &variant,
            &luts,
        );
    }

    // Sanity: the live particles carry the sampled gradient color (~purple at 0.5),
    // not white.
    let live = read_live_particles(gpu, &buffers);
    assert_eq!(live.len(), N as usize, "all spawned particles alive");
    let expected = gradient.sample(0.5); // (0.5, 0, 0.5, 1)
    for p in &live {
        // age == 5*DT == 0.05; life_t == age / LIFETIME == 0.05 / 0.1 == 0.5.
        assert!(
            (p.age - 0.05).abs() < 1e-4,
            "cohort aged to life_t 0.5 (age 0.05), got age {}",
            p.age
        );
        for c in 0..4 {
            assert!(
                (p.color[c] - expected[c]).abs() < 0.05,
                "particle color ch{c} {} must match gradient(0.5) {} (not white)",
                p.color[c],
                expected[c]
            );
        }
    }

    // Render through the production indirect billboard draw.
    let billboard = VfxGpuBillboardPipeline::new(gpu, COLOR_FORMAT, DEPTH_FORMAT, 1);
    let view_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("test.gpu_bb.colt.view_uniform"),
        size: std::mem::size_of::<VfxViewUniform>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let view_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("test.gpu_bb.colt.view_bg"),
        layout: &billboard.view_layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: view_buffer.as_entire_binding(),
        }],
    });
    let draw = DrawState {
        billboard,
        view_buffer,
        view_bind_group,
    };
    let camera = test_camera();
    let xf = camera_looking_at_origin(Vec3::new(0.0, 0.0, 3.0));
    let uniform = build_view_uniform(&camera, &xf, 0.0);
    let frame = render_gpu_billboards(gpu, &draw, &buffers, &uniform);

    // The center pixel must be the gradient color at life_t 0.5 (purple), NOT
    // white: R and B are high, G is near zero. sRGB8 of (0.5, 0, 0.5) is ~(188, 0,
    // 188); allow generous rounding/AA headroom but require G clearly low (the bit
    // that proves the per-particle GPU color is being rendered, not white).
    let center = frame.at(SIZE / 2, SIZE / 2);
    assert!(
        center.r > 120,
        "center R must be high (red+blue mix), got {center:?}"
    );
    assert!(
        center.b > 120,
        "center B must be high (red+blue mix), got {center:?}"
    );
    assert!(
        center.g < 60,
        "center G must be LOW (gradient color at 0.5, not white): got {center:?}"
    );
    assert!(
        !Frame::is_white(center),
        "center must NOT be white (proves over-lifetime color overwrote the spawn \
         white): got {center:?}"
    );
    assert!(
        center.a > 200,
        "opaque gradient => opaque pixel: {center:?}"
    );

    eprintln!(
        "gpu_color_over_lifetime_renders_sampled_color_on_gpu: ran on {:?}; center \
         pixel = {:?} (gradient(0.5) ~ purple, NOT white)",
        gpu.adapter_info().backend,
        (center.r, center.g, center.b, center.a),
    );
}
