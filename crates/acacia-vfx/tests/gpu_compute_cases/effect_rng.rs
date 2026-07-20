/// Spawn particles into a fresh buffer set for the given timeline and return
/// their velocity and lifetime in stable slot order.
struct SpawnFrame {
    seed: u64,
    elapsed: f32,
    elapsed_prev: f32,
    spawn_n: u32,
    dt: f32,
}

fn from_effect_spawn_readback(
    gpu: &GpuDevice,
    pipelines: &VfxGpuPipelines,
    effect: &acacia_vfx::effect::ParticleEffect,
    frame: SpawnFrame,
) -> Vec<([f32; 3], f32)> {
    let SpawnFrame {
        seed,
        elapsed,
        elapsed_prev,
        spawn_n,
        dt,
    } = frame;
    let device = gpu.device();
    let queue = gpu.queue();
    const CAP: u32 = 64;

    let mut pool = BufferPool::default();
    let buffers = ParticleGpuBuffers::acquire(device, queue, &mut pool, CAP);

    // This is the exact production seed path (Bug 2 lives in from_effect).
    let params = SimParams::from_effect(
        effect,
        CAP,
        spawn_n,
        dt,
        elapsed,
        elapsed_prev,
        glam::Vec3::ZERO,
        glam::Vec3::ZERO,
        seed,
    );
    let params_buf = create_buffer(
        device,
        "seed_params",
        bytemuck::bytes_of(&params),
        wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    );
    let sim_pipeline = pipelines
        .sim_pipeline(&ParticleVariantKey::default())
        .expect("base sim variant built by VfxGpuPipelines::new");
    let mesh = dummy_mesh_buffer(device);
    let luts = dummy_luts_buffer(device);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("seed_encoder"),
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

    readback_particles(gpu, &buffers.buffer_b, CAP as usize)
        .iter()
        .filter(|p| p.flags & PARTICLE_ALIVE != 0)
        .map(|p| (p.velocity, p.lifetime))
        .collect()
}

#[test]
fn gpu_spawn_rng_decorrelates_across_frames_on_gpu() {
    let Some(gpu) = try_init_gpu() else { return };

    let pipelines = VfxGpuPipelines::new(gpu);
    // Distinct speed + lifetime ranges so both the velocity and lifetime draws
    // are observable; direction is hashed regardless.
    let effect = acacia_vfx::effect::ParticleEffect {
        speed_range: (1.0, 5.0),
        lifetime_range: (2.0, 9.0),
        ..Default::default()
    };
    let seed = 0x1357_9BDFu64;
    let dt = 0.016_f32;
    let spawn_n = 8u32;

    // Frame 0: elapsed_prev = 0.0 (this step ran 0 -> dt).
    let frame0 = from_effect_spawn_readback(
        gpu,
        &pipelines,
        &effect,
        SpawnFrame {
            seed,
            elapsed: dt,
            elapsed_prev: 0.0,
            spawn_n,
            dt,
        },
    );
    // Frame 1: elapsed_prev = dt (next step ran dt -> 2*dt).
    let frame1 = from_effect_spawn_readback(
        gpu,
        &pipelines,
        &effect,
        SpawnFrame {
            seed,
            elapsed: 2.0 * dt,
            elapsed_prev: dt,
            spawn_n,
            dt,
        },
    );
    assert_eq!(frame0.len(), spawn_n as usize);
    assert_eq!(frame1.len(), spawn_n as usize);

    // The two consecutive frames must NOT be identical (the banding bug): at
    // least one particle's velocity OR lifetime differs. (Without the seed fold
    // every thread reproduced the prior frame exactly.)
    let any_diff = frame0.iter().zip(frame1.iter()).any(|(a, b)| {
        let (va, la) = a;
        let (vb, lb) = b;
        va != vb || (la - lb).abs() > 1e-6
    });
    assert!(
        any_diff,
        "consecutive GPU frames drew identical spawn randomness (banding): \
         {frame0:?} vs {frame1:?}"
    );

    // Determinism: replaying frame 0 (same seed + same elapsed sequence) must
    // reproduce the identical spawn state bit-for-bit.
    let frame0_replay = from_effect_spawn_readback(
        gpu,
        &pipelines,
        &effect,
        SpawnFrame {
            seed,
            elapsed: dt,
            elapsed_prev: 0.0,
            spawn_n,
            dt,
        },
    );
    assert_eq!(
        frame0, frame0_replay,
        "a fixed seed + identical elapsed must replay spawns bit-for-bit"
    );

    eprintln!(
        "gpu_spawn_rng_decorrelates_across_frames_on_gpu: ran on {:?}; \
         consecutive frames differ, fixed seed replays identically",
        gpu.adapter_info().backend,
    );
}

// ---------------------------------------------------------------------------
// 6. Spawn-time emitter SHAPE sampling parity (analytic shapes)
// ---------------------------------------------------------------------------
//
// The GPU spawn kernel (`particle_spawn.wgsl`) ports the analytic CPU emitter
// shapes (`shape.rs::EmitterShape3D::sample`): Point, Sphere, Hemisphere, Cone,
// Box. The GPU drives randomness from a per-thread *hashed* seed (distinct salts
// per draw) whereas the CPU walks a sequential PCG32 `Rng`, so a given thread's
// values do NOT match the CPU particle-for-particle. What MUST match is the
// distribution: every spawned particle obeys the SAME bounds/invariants the CPU
// `shape.rs` proptests assert (sphere `pos.length() <= radius`, cone
// `dir·+Y >= cos(half_angle)` + base-disk radius bound, box within half-extents).
// These tests assert those bounds over many spawned particles on a real device —
// statistical parity, not bit-equality. MeshSurface stays the Point fallback
// (origin) until mesh upload lands (a separate follow-up task).
