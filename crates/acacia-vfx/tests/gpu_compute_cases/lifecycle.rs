/// Snapshot of one frame's GPU state, read back from the persistent buffers.
struct FrameReadback {
    /// `indirect_args.instance_count` (the alive count the draw would use).
    instance_count: u32,
    /// `dead_indices[0]` (free-slot count after this frame's compact rebuild).
    free_count: u32,
    /// `alive_indices[0..instance_count]` (compacted live-slot list).
    alive_list: Vec<u32>,
    /// Every particle slot `[0..capacity)` (to inspect ages / alive flags).
    particles: Vec<ParticleGpu>,
}

impl FrameReadback {
    /// Live particles (alive flag set), in slot order.
    fn live(&self) -> Vec<&ParticleGpu> {
        self.particles
            .iter()
            .filter(|p| p.flags & PARTICLE_ALIVE != 0)
            .collect()
    }
}

/// Read back the full persistent buffer set after a frame.
fn read_frame(gpu: &GpuDevice, buffers: &ParticleGpuBuffers) -> FrameReadback {
    let cap = buffers.capacity;
    let args = readback_u32(gpu, &buffers.indirect_args, 5 * 4);
    let dead = readback_u32(gpu, &buffers.dead_indices, (cap as u64 + 1) * 4);
    let alive = readback_u32(gpu, &buffers.alive_indices, cap as u64 * 4);
    let particles = readback_particles(gpu, &buffers.buffer_b, cap as usize);
    let instance_count = args[1];
    FrameReadback {
        instance_count,
        free_count: dead[0],
        alive_list: alive[..(instance_count.min(cap)) as usize].to_vec(),
        particles,
    }
}

/// Build a `SimParams` for a frame with an (effectively immortal or chosen)
/// lifetime so spawned particles persist for the frames under test.
fn frame_params(
    capacity: u32,
    spawn_count: u32,
    dt: f32,
    lifetime: f32,
    elapsed: f32,
) -> SimParams {
    SimParams {
        capacity,
        spawn_count,
        delta_time: dt,
        elapsed,
        // speed in x/y, lifetime in z/w: a fixed [L, L] makes every spawn's
        // lifetime exactly L so the test can reason about deaths precisely.
        speed_lifetime_range: [1.0, 1.0, lifetime, lifetime],
        spawn_base_seed: 0x1234_5678,
        ..Default::default()
    }
}

/// Run one production frame (record_emitter_frame + submit) against `buffers`.
fn run_frame(
    gpu: &GpuDevice,
    pipelines: &VfxGpuPipelines,
    buffers: &ParticleGpuBuffers,
    params: &SimParams,
) {
    let device = gpu.device();
    let params_buf = create_buffer(
        device,
        "mf_params",
        bytemuck::bytes_of(params),
        wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    );
    let sim_pipeline = pipelines
        .sim_pipeline(&ParticleVariantKey::default())
        .expect("base sim variant built by VfxGpuPipelines::new");
    let mesh = dummy_mesh_buffer(device);
    let luts = dummy_luts_buffer(device);
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("mf_encoder"),
    });
    pipelines.record_emitter_frame(
        device,
        &mut encoder,
        buffers,
        &params_buf,
        &mesh,
        &luts,
        sim_pipeline,
        params.spawn_count,
        params.capacity,
    );
    gpu.submit(encoder.finish());
}

/// Assert the compacted alive list references exactly the live slots, with no
/// duplicates and no out-of-bounds entry (proves Bug D + the no-duplicate
/// guarantee from Bugs A/C).
fn assert_alive_list_consistent(fr: &FrameReadback, capacity: u32) {
    assert_eq!(
        fr.alive_list.len(),
        fr.instance_count as usize,
        "alive_list length must equal instance_count"
    );
    // All entries in range.
    for (i, &slot) in fr.alive_list.iter().enumerate() {
        assert!(
            slot < capacity,
            "alive_indices[{i}] = {slot} must be < capacity {capacity} (no OOB)"
        );
    }
    // No duplicates.
    let mut sorted = fr.alive_list.clone();
    sorted.sort_unstable();
    let mut deduped = sorted.clone();
    deduped.dedup();
    assert_eq!(
        sorted, deduped,
        "alive_indices must contain no duplicate slots"
    );
    // The compacted list must reference EXACTLY the slots whose flag is alive.
    let mut live_slots: Vec<u32> = fr
        .particles
        .iter()
        .enumerate()
        .filter(|(_, p)| p.flags & PARTICLE_ALIVE != 0)
        .map(|(i, _)| i as u32)
        .collect();
    live_slots.sort_unstable();
    assert_eq!(
        sorted, live_slots,
        "alive_indices[0..instance_count] must list exactly the live slots"
    );
}

#[test]
fn gpu_particles_multiframe_lifecycle_on_gpu() {
    let Some(gpu) = try_init_gpu() else { return };
    let device = gpu.device();
    let queue = gpu.queue();

    const CAPACITY: u32 = 64;
    const DT: f32 = 0.01;
    // Effectively immortal for the frames under test, so spawned particles
    // accumulate and age without dying (isolates the spawn/persist behavior).
    const LIFETIME: f32 = 1_000.0;

    let mut pool = BufferPool::default();
    let pipelines = VfxGpuPipelines::new(gpu);
    // Production allocator: this is where Bug B's free-list seeding happens.
    let buffers = ParticleGpuBuffers::acquire(device, queue, &mut pool, CAPACITY);

    // --- Bug B: a freshly acquired buffer set has the free list seeded full ---
    let seeded = readback_u32(gpu, &buffers.dead_indices, (CAPACITY as u64 + 1) * 4);
    assert_eq!(
        seeded,
        free_list_seed_contents(CAPACITY),
        "acquire() must seed dead_indices = [capacity, 0, 1, ..., capacity-1] so \
         frame 1 spawn has slots (W3)"
    );

    // --- Frame 1: spawn 10. A fresh emitter must actually emit on frame 1. ---
    let spawn1 = 10u32;
    run_frame(
        gpu,
        &pipelines,
        &buffers,
        &frame_params(CAPACITY, spawn1, DT, LIFETIME, DT),
    );
    let f1 = read_frame(gpu, &buffers);
    assert_eq!(
        f1.instance_count, spawn1,
        "frame 1 must spawn exactly {spawn1} particles (seeded free list works)"
    );
    assert_eq!(
        f1.free_count,
        CAPACITY - spawn1,
        "free-list count must drop by the spawn count"
    );
    assert_alive_list_consistent(&f1, CAPACITY);
    // Each live particle was spawned this frame then simulated once: age == DT.
    for p in f1.live() {
        assert!(
            (p.age - DT).abs() < 1e-5,
            "frame-1 particle age must be one step ({DT}), got {}",
            p.age
        );
    }

    // --- Frame 2: spawn 5 more. The 10 from frame 1 must PERSIST and AGE. ---
    // (If buffers were ping-ponged/swapped — Bug E — frame 2 would bind the
    // other, empty buffer and the frame-1 particles would vanish/freeze.)
    let spawn2 = 5u32;
    run_frame(
        gpu,
        &pipelines,
        &buffers,
        &frame_params(CAPACITY, spawn2, DT, LIFETIME, 2.0 * DT),
    );
    let f2 = read_frame(gpu, &buffers);
    assert_eq!(
        f2.instance_count,
        spawn1 + spawn2,
        "frame 2 alive count must be the persisted 10 plus 5 new = 15 (proves \
         particles carry across frames — Bug E)"
    );
    assert_eq!(f2.free_count, CAPACITY - (spawn1 + spawn2));
    assert_alive_list_consistent(&f2, CAPACITY);
    // Exactly `spawn1` particles aged to 2*DT (frame-1 survivors) and `spawn2`
    // are at DT (frame-2 newborns): the older cohort was not lost or frozen.
    let aged_twice = f2
        .live()
        .iter()
        .filter(|p| (p.age - 2.0 * DT).abs() < 1e-5)
        .count();
    let aged_once = f2
        .live()
        .iter()
        .filter(|p| (p.age - DT).abs() < 1e-5)
        .count();
    assert_eq!(
        aged_twice, spawn1 as usize,
        "the frame-1 cohort must have aged a second step to 2*DT"
    );
    assert_eq!(
        aged_once, spawn2 as usize,
        "the frame-2 cohort must be at one step (DT)"
    );

    // --- Frames 3..=8: keep spawning; counts stay bounded + consistent. ---
    let mut expected_alive = spawn1 + spawn2;
    let mut elapsed = 2.0 * DT;
    for frame in 3..=8u32 {
        let spawn = 4u32;
        elapsed += DT;
        run_frame(
            gpu,
            &pipelines,
            &buffers,
            &frame_params(CAPACITY, spawn, DT, LIFETIME, elapsed),
        );
        let fr = read_frame(gpu, &buffers);
        expected_alive += spawn;
        assert_eq!(
            fr.instance_count, expected_alive,
            "frame {frame}: alive count must grow by the spawn count each frame"
        );
        // The defining free-list invariant: free + alive == capacity, and the
        // free count NEVER exceeds capacity (proves Bug A — the count is reset
        // and rebuilt each frame, not accumulated unbounded).
        assert_eq!(
            fr.free_count + fr.instance_count,
            CAPACITY,
            "frame {frame}: free_count + alive_count must always equal capacity"
        );
        assert!(
            fr.free_count <= CAPACITY,
            "frame {frame}: free_count {} must never exceed capacity {CAPACITY} \
             (Bug A: no unbounded free-list growth)",
            fr.free_count
        );
        assert_alive_list_consistent(&fr, CAPACITY);
    }

    eprintln!(
        "gpu_particles_multiframe_lifecycle_on_gpu: ran on {:?}; \
         final alive={} free={} (capacity {CAPACITY})",
        gpu.adapter_info().backend,
        expected_alive,
        CAPACITY - expected_alive,
    );
}

#[test]
fn gpu_particles_recycle_and_overpop_on_gpu() {
    let Some(gpu) = try_init_gpu() else { return };
    let device = gpu.device();
    let queue = gpu.queue();

    const CAPACITY: u32 = 16;
    const DT: f32 = 0.1;
    // Short lifetime: a particle spawned this frame is simulated to age == DT
    // this frame, then dies next frame (age 2*DT >= 0.15), so its slot returns to
    // the free list and must be recycled — exercising the push/pop round trip.
    const LIFETIME: f32 = 0.15;

    let mut pool = BufferPool::default();
    let pipelines = VfxGpuPipelines::new(gpu);
    let buffers = ParticleGpuBuffers::acquire(device, queue, &mut pool, CAPACITY);

    // Run many frames spawning a steady trickle. With recycling, the free-list
    // count must stay bounded by capacity across ALL frames and the alive list
    // must never contain a duplicate or OOB slot (Bugs A/C/D under churn).
    let mut elapsed = 0.0f32;
    for frame in 1..=30u32 {
        elapsed += DT;
        run_frame(
            gpu,
            &pipelines,
            &buffers,
            &frame_params(CAPACITY, 3, DT, LIFETIME, elapsed),
        );
        let fr = read_frame(gpu, &buffers);
        assert!(
            fr.free_count <= CAPACITY,
            "frame {frame}: free_count {} must never exceed capacity (Bug A)",
            fr.free_count
        );
        assert!(
            fr.instance_count <= CAPACITY,
            "frame {frame}: instance_count {} must never exceed capacity (no \
             duplicate slots counted alive — Bugs A/D)",
            fr.instance_count
        );
        assert_eq!(
            fr.free_count + fr.instance_count,
            CAPACITY,
            "frame {frame}: free + alive must equal capacity every frame"
        );
        assert_alive_list_consistent(&fr, CAPACITY);
    }

    // --- Bug C: over-pop. Ask to spawn FAR more than the free count (and more
    // than capacity) in a single frame. The pop must be underflow-safe: no OOB
    // read, no spawn into a live slot, counts stay bounded. ---
    let before = read_frame(gpu, &buffers);
    let overpop = 1000u32; // >> CAPACITY and >> free slots
    elapsed += DT;
    run_frame(
        gpu,
        &pipelines,
        &buffers,
        &frame_params(CAPACITY, overpop, DT, LIFETIME, elapsed),
    );
    let after = read_frame(gpu, &buffers);
    assert!(
        after.instance_count <= CAPACITY,
        "over-pop: instance_count {} must stay <= capacity {CAPACITY} (Bug C: \
         excess pops fail safely instead of wrapping/corrupting)",
        after.instance_count
    );
    assert!(
        after.free_count <= CAPACITY,
        "over-pop: free_count {} must stay <= capacity (no underflow wrap)",
        after.free_count
    );
    assert_eq!(
        after.free_count + after.instance_count,
        CAPACITY,
        "over-pop: free + alive must STILL equal capacity (no slots lost or \
         double-counted)"
    );
    // The crucial memory-safety assertion: every live slot is a real, distinct,
    // in-range slot. A wrapped pop (~u32::MAX) reading dead_indices[prev] and
    // spawning into garbage would surface here as an OOB / duplicate slot.
    assert_alive_list_consistent(&after, CAPACITY);
    let _ = before;

    // --- The buffers are not corrupted: keep simulating and the invariant holds. ---
    for frame in 1..=5u32 {
        elapsed += DT;
        run_frame(
            gpu,
            &pipelines,
            &buffers,
            &frame_params(CAPACITY, 2, DT, LIFETIME, elapsed),
        );
        let fr = read_frame(gpu, &buffers);
        assert_eq!(
            fr.free_count + fr.instance_count,
            CAPACITY,
            "post-over-pop frame {frame}: free + alive must equal capacity \
             (buffers remained consistent after the over-pop)"
        );
        assert_alive_list_consistent(&fr, CAPACITY);
    }

    eprintln!(
        "gpu_particles_recycle_and_overpop_on_gpu: ran on {:?}; over-pop \
         requested {overpop}, alive after = {} (capped at capacity {CAPACITY})",
        gpu.adapter_info().backend,
        after.instance_count,
    );
}

// ---------------------------------------------------------------------------
// 4. Velocity-inheritance parity (Bug 1: G2 + G3)
// ---------------------------------------------------------------------------
//
// The CPU semantics (modifier.rs / spawn.rs):
//   * No InheritVelocity modifier  -> particle inherits ZERO emitter velocity.
//   * InheritMode::Initial         -> emitter_velocity * factor added ONCE at
//                                     spawn (spawn.rs `initial_inherited_velocity`),
//                                     and NOT per-frame (`Modifier::apply` no-op).
//   * InheritMode::Current         -> emitter_velocity * factor added EACH frame
//                                     in sim (`Modifier::apply`), and NOT at spawn.
//
// The GPU spawn kernel's per-thread direction/speed are a deterministic function
// of `spawn_base_seed` + thread index, so running the SAME seed twice — once with
// emitter_velocity = 0, once with emitter_velocity = V — keeps the `dir*speed`
// base identical and lets the velocity DELTA isolate the inherited term exactly.
// That delta is what we compare against the CPU rule `V * factor`.
