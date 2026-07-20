/// One inheritance scenario's spawned-particle velocities, read back after a
/// single production frame (spawn -> sim -> compact) on `variant`.
///
/// `spawn_n` particles are emitted into a fresh buffer set and returned in stable
/// slot order so velocity deltas isolate the inheritance term.
struct SpawnVelocityCase {
    emitter_velocity: [f32; 3],
    inherit_initial_factor: f32,
    inherit_current_factor: f32,
    spawn_n: u32,
    dt: f32,
}

fn spawn_velocities(
    gpu: &GpuDevice,
    pipelines: &VfxGpuPipelines,
    variant: &ParticleVariantKey,
    case: SpawnVelocityCase,
) -> Vec<[f32; 3]> {
    let SpawnVelocityCase {
        emitter_velocity,
        inherit_initial_factor,
        inherit_current_factor,
        spawn_n,
        dt,
    } = case;
    let device = gpu.device();
    let queue = gpu.queue();
    const CAP: u32 = 64;

    let mut pool = BufferPool::default();
    let buffers = ParticleGpuBuffers::acquire(device, queue, &mut pool, CAP);

    let params = SimParams {
        capacity: CAP,
        spawn_count: spawn_n,
        delta_time: dt,
        elapsed: dt,
        // Long lifetime so nothing dies; a fixed speed so dir*speed is stable.
        speed_lifetime_range: [2.0, 2.0, 1_000.0, 1_000.0],
        spawn_base_seed: 0xABCD_1234,
        emitter_velocity,
        inherit_initial_factor,
        inherit_current_factor,
        ..Default::default()
    };
    let params_buf = create_buffer(
        device,
        "inherit_params",
        bytemuck::bytes_of(&params),
        wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    );
    let sim_pipeline = pipelines
        .sim_pipeline(variant)
        .expect("requested sim variant must be built before spawn_velocities");
    let mesh = dummy_mesh_buffer(device);
    let luts = dummy_luts_buffer(device);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("inherit_encoder"),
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

    let particles = readback_particles(gpu, &buffers.buffer_b, CAP as usize);
    particles
        .iter()
        .filter(|p| p.flags & PARTICLE_ALIVE != 0)
        .map(|p| p.velocity)
        .collect()
}

#[test]
fn gpu_velocity_inheritance_matches_cpu_on_gpu() {
    let Some(gpu) = try_init_gpu() else { return };
    let device = gpu.device();

    // Build the variants we need: base (no per-frame inherit) and the
    // Current-mode variant (MOD_INHERIT_VELOCITY).
    let mut pipelines = VfxGpuPipelines::new(gpu);
    let base = ParticleVariantKey::default();
    let current_variant =
        ParticleVariantKey::from_modifiers(&[acacia_vfx::effect::ModifierDesc::InheritVelocity {
            factor: 0.5,
            mode: acacia_vfx::effect::InheritModeDesc::Current,
        }]);
    pipelines.ensure_sim_variant(device, &current_variant);

    let emitter_vel = [3.0_f32, -4.0, 12.0];
    let dt = 0.25_f32;
    let spawn_n = 8u32;
    let eps = 1e-4_f32;

    // --- (a) No inherit modifier: velocity is independent of emitter velocity ---
    // Run the same seed with emitter_velocity = 0 and = V on the BASE variant
    // (no Current block) and with inherit_initial_factor = 0. The two runs must
    // produce IDENTICAL spawn velocities: the GPU added zero emitter velocity,
    // exactly like the CPU with no InheritVelocity modifier.
    let no_inherit_zero = spawn_velocities(
        gpu,
        &pipelines,
        &base,
        SpawnVelocityCase {
            emitter_velocity: [0.0; 3],
            inherit_initial_factor: 0.0,
            inherit_current_factor: 0.0,
            spawn_n,
            dt,
        },
    );
    let no_inherit_v = spawn_velocities(
        gpu,
        &pipelines,
        &base,
        SpawnVelocityCase {
            emitter_velocity: emitter_vel,
            inherit_initial_factor: 0.0,
            inherit_current_factor: 0.0,
            spawn_n,
            dt,
        },
    );
    assert_eq!(no_inherit_zero.len(), spawn_n as usize);
    assert_eq!(no_inherit_v.len(), spawn_n as usize);
    for (z, v) in no_inherit_zero.iter().zip(no_inherit_v.iter()) {
        for axis in 0..3 {
            assert!(
                (z[axis] - v[axis]).abs() < eps,
                "no-inherit emitter must not change spawn velocity (CPU parity): \
                 axis {axis} {z:?} vs {v:?}"
            );
        }
    }

    // --- (b) Initial mode: emitter_velocity * factor added ONCE at spawn ---
    // Base variant (Initial adds NO per-frame block) with inherit_initial_factor.
    // Delta vs the zero-emitter baseline must equal exactly emitter_vel * factor
    // (the CPU `spawn::initial_inherited_velocity` result), and it must NOT be
    // applied a second time per frame.
    let init_factor = 0.5_f32;
    let initial_v = spawn_velocities(
        gpu,
        &pipelines,
        &base,
        SpawnVelocityCase {
            emitter_velocity: emitter_vel,
            inherit_initial_factor: init_factor,
            inherit_current_factor: 0.0,
            spawn_n,
            dt,
        },
    );
    assert_eq!(initial_v.len(), spawn_n as usize);
    for (base_vel, with_init) in no_inherit_zero.iter().zip(initial_v.iter()) {
        for axis in 0..3 {
            let expected = base_vel[axis] + emitter_vel[axis] * init_factor;
            assert!(
                (with_init[axis] - expected).abs() < eps,
                "Initial inherit must add emitter_vel*{init_factor} ONCE at spawn: \
                 axis {axis} got {}, expected {expected} (base {} + {})",
                with_init[axis],
                base_vel[axis],
                emitter_vel[axis] * init_factor
            );
        }
    }

    // --- (c) Current mode: emitter_velocity * factor added EACH frame in sim,
    //         and NOT at spawn ---
    // Use the MOD_INHERIT_VELOCITY variant with inherit_current_factor and
    // inherit_initial_factor = 0 (so spawn adds nothing). After ONE sim step the
    // velocity delta vs the zero-emitter baseline must equal exactly
    // emitter_vel * factor (one application), confirming Current is a sim-time —
    // not a spawn-time — contribution and is applied once per frame.
    let cur_factor = 0.5_f32;
    let current_v = spawn_velocities(
        gpu,
        &pipelines,
        &current_variant,
        SpawnVelocityCase {
            emitter_velocity: emitter_vel,
            inherit_initial_factor: 0.0,
            inherit_current_factor: cur_factor,
            spawn_n,
            dt,
        },
    );
    assert_eq!(current_v.len(), spawn_n as usize);
    for (base_vel, with_cur) in no_inherit_zero.iter().zip(current_v.iter()) {
        for axis in 0..3 {
            // One sim step applied the Current inherit exactly once.
            let expected = base_vel[axis] + emitter_vel[axis] * cur_factor;
            assert!(
                (with_cur[axis] - expected).abs() < eps,
                "Current inherit must add emitter_vel*{cur_factor} once PER FRAME \
                 in sim (not at spawn): axis {axis} got {}, expected {expected}",
                with_cur[axis]
            );
        }
    }

    // --- (d) Current is per-FRAME: a second sim step adds it again. ---
    // Re-running the same scenario with dt over two frames would double the
    // contribution. We verify the per-frame nature directly: drive two sim steps
    // on one buffer set and confirm the delta doubles.
    {
        let queue = gpu.queue();
        const CAP: u32 = 64;
        let mut pool = BufferPool::default();
        let buffers = ParticleGpuBuffers::acquire(device, queue, &mut pool, CAP);
        let sim_pipeline = pipelines.sim_pipeline(&current_variant).unwrap();

        // Frame 1: spawn spawn_n with current factor, no initial.
        let mut p = SimParams {
            capacity: CAP,
            spawn_count: spawn_n,
            delta_time: dt,
            elapsed: dt,
            speed_lifetime_range: [2.0, 2.0, 1_000.0, 1_000.0],
            spawn_base_seed: 0xABCD_1234,
            emitter_velocity: emitter_vel,
            inherit_current_factor: cur_factor,
            ..Default::default()
        };
        let mesh = dummy_mesh_buffer(device);
        let luts = dummy_luts_buffer(device);
        let run = |params: &SimParams| {
            let params_buf = create_buffer(
                device,
                "inherit_2f_params",
                bytemuck::bytes_of(params),
                wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            );
            let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("inherit_2f_encoder"),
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
        };
        run(&p);
        // Frame 2: spawn 0 (so no new particles), step sim again -> Current
        // inherit applies a SECOND time to the surviving particles.
        p.spawn_count = 0;
        p.elapsed = 2.0 * dt;
        run(&p);

        let two_frame: Vec<[f32; 3]> = readback_particles(gpu, &buffers.buffer_b, CAP as usize)
            .iter()
            .filter(|q| q.flags & PARTICLE_ALIVE != 0)
            .map(|q| q.velocity)
            .collect();
        assert_eq!(two_frame.len(), spawn_n as usize);
        for (base_vel, with_two) in no_inherit_zero.iter().zip(two_frame.iter()) {
            for axis in 0..3 {
                // Two sim steps => Current applied twice.
                let expected = base_vel[axis] + 2.0 * emitter_vel[axis] * cur_factor;
                assert!(
                    (with_two[axis] - expected).abs() < eps,
                    "Current inherit over two frames must add emitter_vel*{cur_factor} \
                     TWICE: axis {axis} got {}, expected {expected}",
                    with_two[axis]
                );
            }
        }
    }

    eprintln!(
        "gpu_velocity_inheritance_matches_cpu_on_gpu: ran on {:?}; no-inherit \
         delta=0, Initial+Current each add emitter_vel*0.5 (Current per-frame)",
        gpu.adapter_info().backend,
    );
}

// ---------------------------------------------------------------------------
// 5. Per-frame spawn-seed decorrelation (Bug 2: S2)
// ---------------------------------------------------------------------------
//
// The GPU spawn seed previously derived only from the emitter's CONSTANT seed,
// so thread i drew the same velocity/lifetime/direction every frame (banding).
// `SimParams::from_effect` now folds the per-step microsecond stream offset
// (`elapsed_to_stream(elapsed_prev)`) into the seed, mirroring the CPU re-seed,
// so consecutive frames decorrelate while a fixed seed + elapsed sequence still
// replays bit-for-bit.
