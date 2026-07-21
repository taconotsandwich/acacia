#[test]
fn compact_pass_counts_alive_and_fills_indices_on_gpu() {
    let Some(gpu) = try_init_gpu() else { return };
    let device = gpu.device();

    const CAPACITY: u32 = 64;
    // Seed a non-contiguous set of alive slots so a correct compaction has to
    // actually scan and append (not just trust slot order).
    let alive_slots: [u32; 5] = [2, 7, 8, 30, 63];

    let mut particles = vec![dead_particle(); CAPACITY as usize];
    for &slot in &alive_slots {
        particles[slot as usize] = alive_particle(slot);
    }

    let particle_buf = create_buffer(
        device,
        "particles",
        bytemuck::cast_slice(&particles),
        wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
    );
    // alive_indices: CAPACITY u32 slots, pre-filled with a sentinel so we can
    // tell which entries the kernel actually wrote.
    let alive_indices_buf = create_buffer(
        device,
        "alive_indices",
        bytemuck::cast_slice(&vec![u32::MAX; CAPACITY as usize]),
        wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
    );
    // dead_indices: [0] is the free-slot count header; [1..=CAPACITY] are slots.
    // Start the header at 0 so the compact pass pushes dead slots from scratch.
    let dead_indices_buf = create_buffer(
        device,
        "dead_indices",
        bytemuck::cast_slice(&vec![0u32; CAPACITY as usize + 1]),
        wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
    );
    // indirect_args: 5 u32 DrawIndexedIndirect fields. Seed with garbage; the
    // cs_reset pass must overwrite them (instance_count starts the atomic count).
    let indirect_args_buf = create_buffer(
        device,
        "indirect_args",
        bytemuck::cast_slice(&[111u32, 222u32, 333u32, 444u32, 555u32]),
        wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::INDIRECT
            | wgpu::BufferUsages::COPY_SRC
            | wgpu::BufferUsages::COPY_DST,
    );

    let params = SimParams {
        capacity: CAPACITY,
        ..Default::default()
    };
    let params_buf = create_buffer(
        device,
        "params",
        bytemuck::bytes_of(&params),
        wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    );

    // Compact bind-group layout: 4 storage buffers (within the downlevel limit).
    // Creating this against the engine's downlevel device is itself the
    // 4-buffer-limit assertion — a 5-storage layout would error here.
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("compact_test_bgl"),
        entries: &[
            uniform_entry(0),        // params
            storage_entry(1, true),  // particles (read)
            storage_entry(2, false), // alive_indices
            storage_entry(3, false), // dead_indices
            storage_entry(4, false), // indirect_args
        ],
    });
    let module = shader_module(
        device,
        "vfx/particle_compact.wgsl",
        PARTICLE_COMPACT_SRC,
        &[],
    );
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("compact_test_pl"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let make_pipeline = |entry: &str| {
        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(entry),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some(entry),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        })
    };
    let reset_pipeline = make_pipeline("cs_reset");
    let compact_pipeline = make_pipeline("cs_main");

    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("compact_test_bg"),
        layout: &layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: params_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: particle_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: alive_indices_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: dead_indices_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: indirect_args_buf.as_entire_binding(),
            },
        ],
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("compact_test_encoder"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("compact_test_pass"),
            timestamp_writes: None,
        });
        // Reset first (one thread), then one thread per slot. Same-pass dispatch
        // ordering makes the reset's writes visible to the append.
        pass.set_pipeline(&reset_pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(1, 1, 1);

        pass.set_pipeline(&compact_pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(CAPACITY.div_ceil(64), 1, 1);
    }
    gpu.submit(encoder.finish());

    // --- indirect_args.instance_count (field 1) must equal the alive count ---
    let args = readback_u32(gpu, &indirect_args_buf, 5 * 4);
    assert_eq!(args[0], 6, "index_count must be the 6 quad indices");
    assert_eq!(
        args[1] as usize,
        alive_slots.len(),
        "instance_count after compact must equal the live particle count"
    );
    assert_eq!(args[2], 0, "first_index");
    assert_eq!(args[3], 0, "base_vertex");
    assert_eq!(args[4], 0, "first_instance");

    // --- alive_indices[0..N] must reference exactly the alive slots ---
    let indices = readback_u32(gpu, &alive_indices_buf, CAPACITY as u64 * 4);
    let mut written: Vec<u32> = indices[..alive_slots.len()].to_vec();
    written.sort_unstable();
    assert_eq!(
        written,
        alive_slots.to_vec(),
        "compacted alive_indices must list exactly the alive slot indices"
    );
    // Entries beyond the alive count must be untouched (still the sentinel).
    for (i, &v) in indices.iter().enumerate().skip(alive_slots.len()) {
        assert_eq!(
            v,
            u32::MAX,
            "alive_indices[{i}] past the count must be untouched"
        );
    }

    // --- dead_indices: header counts every non-alive slot ---
    let dead = readback_u32(gpu, &dead_indices_buf, (CAPACITY as u64 + 1) * 4);
    assert_eq!(
        dead[0] as usize,
        CAPACITY as usize - alive_slots.len(),
        "dead free-list header must count every dead slot"
    );

    eprintln!(
        "compact_pass_counts_alive_and_fills_indices_on_gpu: ran on {:?}; \
         instance_count={} (expected {}), dead_count={}",
        gpu.adapter_info().backend,
        args[1],
        alive_slots.len(),
        dead[0],
    );
}

// ---------------------------------------------------------------------------
// 2. Base simulate variant ages + integrates position on real hardware
// ---------------------------------------------------------------------------

#[test]
fn sim_base_variant_advances_position_on_gpu() {
    let Some(gpu) = try_init_gpu() else { return };
    let device = gpu.device();

    const CAPACITY: u32 = 8;
    let mut particles = vec![dead_particle(); CAPACITY as usize];
    // One alive particle at slot 3 with a known velocity.
    particles[3] = alive_particle(3);
    let start = particles[3];

    let particle_buf = create_buffer(
        device,
        "sim_particles",
        bytemuck::cast_slice(&particles),
        wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
    );

    let dt = 0.25_f32;
    let params = SimParams {
        capacity: CAPACITY,
        delta_time: dt,
        ..Default::default()
    };
    let params_buf = create_buffer(
        device,
        "sim_params",
        bytemuck::bytes_of(&params),
        wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    );

    // Sim bind-group layout: uniform + one read_write storage (particles).
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("sim_test_bgl"),
        entries: &[uniform_entry(0), storage_entry(1, false)],
    });
    let module = shader_module(device, "vfx/particle_sim.wgsl", PARTICLE_SIM_SRC, &[]);
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("sim_test_pl"),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("sim_test"),
        layout: Some(&pipeline_layout),
        module: &module,
        entry_point: Some("cs_main"),
        compilation_options: wgpu::PipelineCompilationOptions::default(),
        cache: None,
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("sim_test_bg"),
        layout: &layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: params_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: particle_buf.as_entire_binding(),
            },
        ],
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("sim_test_encoder"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("sim_test_pass"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(CAPACITY.div_ceil(64), 1, 1);
    }
    gpu.submit(encoder.finish());

    let out = readback_particles(gpu, &particle_buf, CAPACITY as usize);
    let p = out[3];

    // Base variant (no modifiers): age += dt, then position += velocity * dt.
    let eps = 1e-5_f32;
    assert!(
        (p.age - (start.age + dt)).abs() < eps,
        "age must advance by dt: got {}, expected {}",
        p.age,
        start.age + dt
    );
    for axis in 0..3 {
        let expected = start.position[axis] + start.velocity[axis] * dt;
        assert!(
            (p.position[axis] - expected).abs() < eps,
            "position[{axis}] must integrate vel*dt: got {}, expected {}",
            p.position[axis],
            expected
        );
    }
    assert_eq!(
        p.flags & PARTICLE_ALIVE,
        PARTICLE_ALIVE,
        "particle below lifetime must stay alive after one step"
    );

    eprintln!(
        "sim_base_variant_advances_position_on_gpu: ran on {:?}; pos {:?} -> {:?}",
        gpu.adapter_info().backend,
        start.position,
        p.position,
    );
}

// ---------------------------------------------------------------------------
// 3. Multi-frame production buffer path: free-list lifecycle on real hardware
// ---------------------------------------------------------------------------
//
// Unlike tests 1/2 (which build buffers directly and seed `dead_indices` by
// hand), these drive the SAME code that ships:
//   * buffers come from `ParticleGpuBuffers::acquire` (the production allocator,
//     which seeds the free list — Bug B/W3), and
//   * each frame is recorded by `VfxGpuPipelines::record_emitter_frame` (the
//     exact spawn -> sim -> reset -> compact sequence the orchestrator runs,
//     single-buffered with no ping-pong swap — Bug E/G1).
// They then read the persistent buffers back across several frames to assert the
// free-list lifecycle is correct (Bugs A/C/D).
