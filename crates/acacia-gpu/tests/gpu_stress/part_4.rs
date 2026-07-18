#[test]
fn stress_compute_render_interleave_loop() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut buffers = BufferStore::new();
    let mut textures = TextureStore::new();
    let mut pool = TexturePool::new();
    let samplers = SamplerCache::new();
    let mut shaders = ShaderModuleStore::new();
    let mut bind_groups = BindGroupStore::new();
    let mut pipelines = PipelineCache::new();

    const PARTICLE_COUNT: u32 = 65536;
    const FRAME_COUNT: u32 = 14400;
    const WIDTH: u32 = 3840;
    const HEIGHT: u32 = 2160;

    let compute_src = r#"
struct Particle {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
};

@group(0) @binding(0) var<storage, read_write> particles: array<Particle>;

@compute @workgroup_size(64)
fn update(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= arrayLength(&particles) {
        return;
    }
    var p = particles[id.x];
    p.x = p.x + p.vx;
    p.y = p.y + p.vy;
    if p.x > 1.0 { p.x = p.x - 2.0; }
    if p.x < -1.0 { p.x = p.x + 2.0; }
    if p.y > 1.0 { p.y = p.y - 2.0; }
    if p.y < -1.0 { p.y = p.y + 2.0; }
    particles[id.x] = p;
}
"#;

    let compute_shader = shaders.create(gpu, "particle_update", compute_src).unwrap();

    let compute_layout = bind_groups.create_layout(
        gpu,
        &wgpu::BindGroupLayoutDescriptor {
            label: Some("particle_layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        },
    );

    let compute_pipeline = pipelines
        .get_or_create_compute(
            gpu,
            &shaders,
            &bind_groups,
            &ComputePipelineDescriptor {
                label: "particle_pipeline",
                layout: &[compute_layout],
                shader: compute_shader,
                entry_point: "update",
            },
        )
        .unwrap();

    let mut init_data = Vec::with_capacity(PARTICLE_COUNT as usize * 4);
    for i in 0..PARTICLE_COUNT {
        let angle = (i as f32) * std::f32::consts::TAU / PARTICLE_COUNT as f32;
        init_data.push(angle.cos() * 0.5);
        init_data.push(angle.sin() * 0.5);
        init_data.push(angle.cos() * 0.001);
        init_data.push(angle.sin() * 0.001);
    }

    let particle_buf = buffers.create_init(
        gpu,
        "particles",
        bytemuck::cast_slice(&init_data),
        BufferUsages::STORAGE | BufferUsages::COPY_SRC,
    );

    let compute_bg = bind_groups
        .create_group(
            gpu,
            compute_layout,
            &[BindGroupEntry::Buffer {
                binding: 0,
                handle: particle_buf,
            }],
            &buffers,
            &textures,
            &samplers,
        )
        .unwrap();

    let vs_source = r#"
@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> @builtin(position) vec4<f32> {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(3.0, 1.0),
        vec2<f32>(-1.0, 1.0),
    );
    return vec4<f32>(pos[idx], 0.0, 1.0);
}
"#;
    let fs_source = r#"
@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(0.1, 0.2, 0.3, 1.0);
}
"#;

    let vs = shaders.create(gpu, "interleave_vs", vs_source).unwrap();
    let fs = shaders.create(gpu, "interleave_fs", fs_source).unwrap();

    let render_pipeline = pipelines
        .get_or_create_render(
            gpu,
            &shaders,
            &bind_groups,
            &RenderPipelineDescriptor {
                label: "interleave_render",
                layout: &[],
                vertex: VertexState {
                    shader: vs,
                    entry_point: "vs_main",
                    buffers: &[],
                },
                fragment: Some(FragmentState {
                    shader: fs,
                    entry_point: "fs_main",
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
            },
        )
        .unwrap();

    let color_desc = TextureDescriptor {
        label: "interleave_color",
        size: Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::RENDER_ATTACHMENT,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
    };

    for frame in 0..FRAME_COUNT {
        let mut encoder = gpu
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame_encoder"),
            });

        // Phase 1: Compute (physics)
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("particle_pass"),
                ..Default::default()
            });
            pass.set_pipeline(pipelines.get_compute(compute_pipeline).unwrap());
            pass.set_bind_group(0, Some(bind_groups.get_group(compute_bg).unwrap()), &[]);
            pass.dispatch_workgroups(PARTICLE_COUNT.div_ceil(64), 1, 1);
        }

        // Phase 2: Render
        let color_target = pool.acquire(&mut textures, gpu, &color_desc);
        let color_view = textures.view(color_target).unwrap();
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("render_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: color_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                ..Default::default()
            });
            pass.set_pipeline(pipelines.get_render(render_pipeline).unwrap());
            pass.draw(0..3, 0..1);
        }

        gpu.submit(encoder.finish());
        pool.release(color_target);

        if frame % 30 == 29 {
            gpu.device()
                .poll(wgpu::PollType::wait_indefinitely())
                .unwrap();
        }
        if frame % 60 == 59 {
            pool.evict_stale(&mut textures, 30);
        }
    }

    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();

    // Readback particles to verify compute actually ran
    let staging = buffers.create(
        gpu,
        &BufferDescriptor {
            label: "particle_readback",
            size: (PARTICLE_COUNT * 16) as u64,
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        },
    );
    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("particle_readback"),
        });
    encoder.copy_buffer_to_buffer(
        buffers.get(particle_buf).unwrap(),
        0,
        buffers.get(staging).unwrap(),
        0,
        (PARTICLE_COUNT * 16) as u64,
    );
    gpu.submit(encoder.finish());

    let sb = buffers.get(staging).unwrap();
    let slice = sb.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        tx.send(r).unwrap();
    });
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    rx.recv().unwrap().unwrap();

    let mapped = slice.get_mapped_range();
    let particles: &[f32] = bytemuck::cast_slice(&mapped);

    let mut moved_count = 0;
    for i in 0..PARTICLE_COUNT as usize {
        let x = particles[i * 4];
        let y = particles[i * 4 + 1];
        let angle = (i as f32) * std::f32::consts::TAU / PARTICLE_COUNT as f32;
        let init_x = angle.cos() * 0.5;
        let init_y = angle.sin() * 0.5;
        if (x - init_x).abs() > 0.0001 || (y - init_y).abs() > 0.0001 {
            moved_count += 1;
        }
    }
    assert!(
        moved_count > PARTICLE_COUNT / 2,
        "most particles should have moved after {FRAME_COUNT} frames, only {moved_count}/{PARTICLE_COUNT} moved"
    );

    assert!(!gpu.is_device_lost());
}

// ---------------------------------------------------------------------------
// Buffer pool stress tests
// ---------------------------------------------------------------------------

#[test]
fn stress_buffer_pool_thrash() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut buffers = BufferStore::new();
    let mut pool = BufferPool::new();

    let sizes: &[u64] = &[64, 256, 1024, 4096, 16384, 65536];

    // 20 rounds of acquire-all, release-all with mixed sizes
    for round in 0..20 {
        let mut handles: Vec<BufferHandle> = Vec::with_capacity(200);

        for i in 0..200 {
            let size = sizes[i % sizes.len()];
            handles.push(pool.acquire(
                &mut buffers,
                gpu,
                &BufferDescriptor {
                    label: "pool_stress",
                    size,
                    usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
                },
            ));
        }

        // All must be valid
        for &h in &handles {
            assert!(
                buffers.get(h).is_ok(),
                "round {round}: pooled handle must be valid"
            );
        }

        // Release all back to pool
        for &h in &handles {
            pool.release(h);
        }
    }

    // After 20 rounds of 200, only 200 buffers should exist (all reused)
    assert_eq!(pool.available_count(), 200);
    assert_eq!(pool.in_use_count(), 0);
}

#[test]
fn stress_buffer_pool_eviction_cycles() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut buffers = BufferStore::new();
    let mut pool = BufferPool::new();

    // 50 rounds: acquire 10, release, then immediately evict with max_idle=0
    for _ in 0..50 {
        let mut handles: Vec<BufferHandle> = Vec::with_capacity(10);
        for _ in 0..10 {
            handles.push(pool.acquire(
                &mut buffers,
                gpu,
                &BufferDescriptor {
                    label: "evict_stress",
                    size: 512,
                    usage: BufferUsages::STORAGE,
                },
            ));
        }
        for &h in &handles {
            pool.release(h);
        }
        pool.evict_stale(&mut buffers, 0);
    }

    // Everything should be evicted
    assert_eq!(pool.available_count(), 0);
    assert_eq!(pool.in_use_count(), 0);
}

#[test]
fn stress_buffer_pool_mixed_retain_evict() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut buffers = BufferStore::new();
    let mut pool = BufferPool::new();

    // Acquire 100 buffers with two different sizes
    let mut small: Vec<BufferHandle> = Vec::new();
    let mut large: Vec<BufferHandle> = Vec::new();

    for _ in 0..50 {
        small.push(pool.acquire(
            &mut buffers,
            gpu,
            &BufferDescriptor {
                label: "small",
                size: 64,
                usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            },
        ));
        large.push(pool.acquire(
            &mut buffers,
            gpu,
            &BufferDescriptor {
                label: "large",
                size: 65536,
                usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
            },
        ));
    }

    // Release only the large buffers
    for &h in &large {
        pool.release(h);
    }

    // Evict after 3 frames of idleness
    for _ in 0..4 {
        pool.evict_stale(&mut buffers, 3);
    }

    // Large buffers evicted, small still in use
    assert_eq!(pool.available_count(), 0);
    assert_eq!(pool.in_use_count(), 50);

    // Small buffers still valid
    for &h in &small {
        assert!(buffers.get(h).is_ok());
    }
}

// ---------------------------------------------------------------------------
// BufferStore churn and BufferPool reuse
// ---------------------------------------------------------------------------

#[test]
fn buffer_churn_and_pool_reuse_remain_valid() {
    let Some(gpu) = try_init_gpu() else { return };

    const ROUNDS: u32 = 20;
    const BUFFERS_PER_ROUND: usize = 500;
    let sizes: &[u64] = &[64, 256, 1024, 4096, 16384, 65536];

    // --- Unpooled: create + destroy every round ---
    let mut store = BufferStore::new();
    for _ in 0..ROUNDS {
        let mut handles: Vec<BufferHandle> = Vec::with_capacity(BUFFERS_PER_ROUND);
        for i in 0..BUFFERS_PER_ROUND {
            let size = sizes[i % sizes.len()];
            handles.push(store.create(
                gpu,
                &BufferDescriptor {
                    label: "unpooled",
                    size,
                    usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
                },
            ));
        }
        for &h in handles.iter().rev() {
            store.destroy(h).unwrap();
        }
        assert!(handles.iter().all(|handle| store.get(*handle).is_err()));
    }

    // --- Pooled: acquire + release every round (buffers reused) ---
    let mut store2 = BufferStore::new();
    let mut pool = BufferPool::new();
    for _ in 0..ROUNDS {
        let mut handles: Vec<BufferHandle> = Vec::with_capacity(BUFFERS_PER_ROUND);
        for i in 0..BUFFERS_PER_ROUND {
            let size = sizes[i % sizes.len()];
            handles.push(pool.acquire(
                &mut store2,
                gpu,
                &BufferDescriptor {
                    label: "pooled",
                    size,
                    usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
                },
            ));
        }
        for &h in &handles {
            pool.release(h);
        }
    }
    assert_eq!(pool.in_use_count(), 0);
    assert_eq!(pool.available_count(), BUFFERS_PER_ROUND);
}
