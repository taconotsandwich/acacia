#[test]
fn gpu_spawn_authors_start_color_size_rotation_on_gpu() {
    let Some(gpu) = try_init_gpu() else { return };
    let device = gpu.device();
    let queue = gpu.queue();

    const CAP: u32 = 64;
    let spawn_n = 12u32;
    // A distinct, non-white start color, non-unit size, non-zero rotation.
    let start_color = [0.25_f32, 0.5, 0.75, 0.5];
    let start_size = 3.5_f32;
    let start_rotation = 1.25_f32;

    let mut pool = BufferPool::default();
    let pipelines = VfxGpuPipelines::new(gpu);
    let buffers = ParticleGpuBuffers::acquire(device, queue, &mut pool, CAP);

    let params = SimParams {
        capacity: CAP,
        spawn_count: spawn_n,
        // dt == 0: the base sim ages by 0 and integrates pos += vel*0, so the
        // spawned color/size/rotation are read back unchanged.
        delta_time: 0.0,
        elapsed: 0.0,
        speed_lifetime_range: [1.0, 1.0, 1_000.0, 1_000.0],
        spawn_base_seed: 0x57A2_7C01,
        start_color,
        start_size,
        start_rotation,
        ..Default::default()
    };
    let params_buf = create_buffer(
        device,
        "start_params",
        bytemuck::bytes_of(&params),
        wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    );
    let sim_pipeline = pipelines
        .sim_pipeline(&ParticleVariantKey::default())
        .expect("base sim variant built by VfxGpuPipelines::new");
    let mesh = dummy_mesh_buffer(device);
    let luts = dummy_luts_buffer(device);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("start_encoder"),
    });
    pipelines.record_emitter_frame(
        device,
        &mut encoder,
        &buffers,
        &params_buf,
        &mesh,
        &luts,
        sim_pipeline,
        params.spawn_count,
        params.capacity,
    );
    gpu.submit(encoder.finish());

    let live: Vec<ParticleGpu> = readback_particles(gpu, &buffers.buffer_b, CAP as usize)
        .into_iter()
        .filter(|p| p.flags & PARTICLE_ALIVE != 0)
        .collect();
    assert_eq!(
        live.len(),
        spawn_n as usize,
        "every spawn slot must be live"
    );

    let eps = 1e-6_f32;
    for p in &live {
        for (c, (actual, expected)) in p.color.iter().zip(start_color.iter()).enumerate() {
            assert!(
                (actual - expected).abs() < eps,
                "spawn must author start_color[{c}]: got {}, expected {}",
                actual,
                expected
            );
        }
        assert!(
            (p.size - start_size).abs() < eps,
            "spawn must author start_size: got {}, expected {start_size}",
            p.size
        );
        assert!(
            (p.rotation - start_rotation).abs() < eps,
            "spawn must author start_rotation: got {}, expected {start_rotation}",
            p.rotation
        );
    }

    // And the production seam: `from_effect` defaults the start values to the CPU
    // spawn defaults (opaque white / 1.0 / 0.0) so a plain effect still spawns
    // white size-1 particles (no regression for the existing render path).
    let effect = acacia_vfx::effect::ParticleEffect::default();
    let p = SimParams::from_effect(
        &effect,
        CAP,
        0,
        0.016,
        0.0,
        0.0,
        glam::Vec3::ZERO,
        glam::Vec3::ZERO,
        0,
    );
    assert_eq!(p.start_color, [1.0, 1.0, 1.0, 1.0]);
    assert_eq!(p.start_size, 1.0);
    assert_eq!(p.start_rotation, 0.0);

    eprintln!(
        "gpu_spawn_authors_start_color_size_rotation_on_gpu: ran on {:?}; {} particles \
         with color {start_color:?}, size {start_size}, rotation {start_rotation}",
        gpu.adapter_info().backend,
        live.len(),
    );
}

// ---------------------------------------------------------------------------
// 9. Over-lifetime modifiers via baked curve LUTs (size / color / velocity)
// ---------------------------------------------------------------------------
//
// The sim shader used to FAKE color/size over lifetime (a white->fade ramp and a
// grow-then-shrink stand-in) and did not do Force/Velocity over lifetime at all.
// It now samples a baked curve/gradient LUT uniform (`OverLifetimeLuts`) keyed on
// `life_t = age / lifetime`, matching the CPU `Curve`/`Gradient::sample`. Unlike
// the RNG-driven spawn shapes (statistical parity), these modifiers are
// DETERMINISTIC. Each test asserts two things: (1) the GPU value matches the
// 16-tap LUT reconstruction of the curve to floating-point precision (the shader
// bakes `sample` at the taps and `mix()`es — exactly `lut_reconstruct`), and
// (2) that LUT reconstruction tracks the true `Curve`/`Gradient::sample` within a
// documented fidelity bound (a 16-tap grid only deviates near curve corners that
// fall between taps).
//
// These tests seed particles directly at chosen ages (so each particle's `life_t`
// is known and the curve is probed across its whole range in ONE dispatch),
// upload the baked LUT, run ONE sim step of the modifier's variant with `dt == 0`
// (so `life_t == age` and velocity-over-lifetime is applied exactly once), then
// read back and compare against the CPU curve sampled at each particle's `life_t`.
