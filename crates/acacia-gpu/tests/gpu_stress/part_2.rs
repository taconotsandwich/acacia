#[test]
fn stress_shader_compilation_barrage() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut shaders = ShaderModuleStore::new();

    // Compile 200 valid shaders + verify 50 invalid ones error correctly
    for i in 0..200 {
        let src = format!(
            r#"
@compute @workgroup_size(1)
fn main() {{
    let x = {i}u;
    _ = x;
}}
"#
        );
        assert!(
            shaders.create(gpu, &format!("valid_{i}"), &src).is_ok(),
            "valid shader {i} must compile"
        );
    }

    for i in 0..50 {
        let src = format!("fn broken_{i}(invalid syntax here {{{{");
        match shaders.create(gpu, &format!("invalid_{i}"), &src) {
            Err(GpuError::ShaderCompilation(msg)) => {
                assert!(!msg.is_empty());
            }
            Err(other) => panic!("unexpected error for invalid shader {i}: {other}"),
            Ok(_) => panic!("invalid shader {i} should not compile"),
        }
    }
}

// ---------------------------------------------------------------------------
// 9. Large buffer readback -- verify data integrity at scale
// ---------------------------------------------------------------------------

#[test]
fn stress_large_buffer_readback() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut buffers = BufferStore::new();
    let textures = TextureStore::new();
    let samplers = SamplerCache::new();
    let mut shaders = ShaderModuleStore::new();
    let mut bind_groups = BindGroupStore::new();
    let mut pipelines = PipelineCache::new();

    // Write a known pattern via compute shader into a 1MB buffer
    const ELEM_COUNT: u32 = 256 * 1024; // 256K u32s = 1MB
    let shader_src = r#"
@group(0) @binding(0) var<storage, read_write> data: array<u32>;

@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x < arrayLength(&data) {
        data[id.x] = id.x * 3u + 7u;
    }
}
"#;

    let shader = shaders.create(gpu, "pattern_write", shader_src).unwrap();

    let layout_handle = bind_groups.create_layout(
        gpu,
        &wgpu::BindGroupLayoutDescriptor {
            label: Some("pattern_layout"),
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

    let pipeline = pipelines
        .get_or_create_compute(
            gpu,
            &shaders,
            &bind_groups,
            &ComputePipelineDescriptor {
                label: "pattern_pipeline",
                layout: &[layout_handle],
                shader,
                entry_point: "main",
            },
        )
        .unwrap();

    let buf_size = (ELEM_COUNT * 4) as u64;
    let data_handle = buffers.create(
        gpu,
        &BufferDescriptor {
            label: "big_data",
            size: buf_size,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC,
        },
    );
    let staging = buffers.create(
        gpu,
        &BufferDescriptor {
            label: "big_staging",
            size: buf_size,
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        },
    );

    let bg = bind_groups
        .create_group(
            gpu,
            layout_handle,
            &[BindGroupEntry::Buffer {
                binding: 0,
                handle: data_handle,
            }],
            &buffers,
            &textures,
            &samplers,
        )
        .unwrap();

    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("pattern_encoder"),
        });
    {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("pattern_pass"),
            ..Default::default()
        });
        pass.set_pipeline(pipelines.get_compute(pipeline).unwrap());
        pass.set_bind_group(0, Some(bind_groups.get_group(bg).unwrap()), &[]);
        pass.dispatch_workgroups(ELEM_COUNT.div_ceil(256), 1, 1);
    }
    encoder.copy_buffer_to_buffer(
        buffers.get(data_handle).unwrap(),
        0,
        buffers.get(staging).unwrap(),
        0,
        buf_size,
    );
    gpu.submit(encoder.finish());

    let staging_buf = buffers.get(staging).unwrap();
    let slice = staging_buf.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        tx.send(r).unwrap();
    });
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    rx.recv().unwrap().unwrap();

    let mapped = slice.get_mapped_range();
    let result: &[u32] = bytemuck::cast_slice(&mapped);
    assert_eq!(result.len(), ELEM_COUNT as usize);

    // Verify every element matches the expected pattern
    for (i, &val) in result.iter().enumerate() {
        let expected = (i as u32) * 3 + 7;
        assert_eq!(val, expected, "mismatch at index {i}");
    }
}

// ---------------------------------------------------------------------------
// 10. Multi-target render stress -- render to many targets in sequence
// ---------------------------------------------------------------------------

#[test]
fn stress_multi_target_render() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut textures = TextureStore::new();
    let mut shaders = ShaderModuleStore::new();
    let bind_groups = BindGroupStore::new();
    let mut pipelines = PipelineCache::new();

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
    return vec4<f32>(0.0, 0.0, 1.0, 1.0);
}
"#;

    let vs = shaders.create(gpu, "mt_vs", vs_source).unwrap();
    let fs = shaders.create(gpu, "mt_fs", fs_source).unwrap();

    let pipeline = pipelines
        .get_or_create_render(
            gpu,
            &shaders,
            &bind_groups,
            &RenderPipelineDescriptor {
                label: "mt_pipeline",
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

    // Create 50 render targets and render a triangle into each in one submit
    const TARGET_COUNT: usize = 50;
    let mut targets: Vec<TextureHandle> = Vec::with_capacity(TARGET_COUNT);
    for _ in 0..TARGET_COUNT {
        targets.push(textures.create(
            gpu,
            &TextureDescriptor {
                label: "mt_target",
                size: Extent3d {
                    width: 128,
                    height: 128,
                    depth_or_array_layers: 1,
                },
                format: TextureFormat::Rgba8Unorm,
                usage: TextureUsages::RENDER_ATTACHMENT,
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
            },
        ));
    }

    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("mt_encoder"),
        });

    for &tex in &targets {
        let view = textures.view(tex).unwrap();
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("mt_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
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
        pass.set_pipeline(pipelines.get_render(pipeline).unwrap());
        pass.draw(0..3, 0..1);
    }

    gpu.submit(encoder.finish());
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    assert!(!gpu.is_device_lost());
}

// ---------------------------------------------------------------------------
// 11. Buffer write barrage -- queue_write_buffer at high frequency
// ---------------------------------------------------------------------------

#[test]
fn stress_buffer_write_barrage() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut buffers = BufferStore::new();

    let handle = buffers.create(
        gpu,
        &BufferDescriptor {
            label: "write_target",
            size: 4096,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST | BufferUsages::COPY_SRC,
        },
    );
    let staging = buffers.create(
        gpu,
        &BufferDescriptor {
            label: "staging",
            size: 4096,
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        },
    );

    // Write every slot at least once, then keep hammering with overwrites
    let data = [0xDEADBEEFu32];
    for i in 0..2048 {
        let offset = ((i % 1024) * 4) as u64;
        buffers
            .write(gpu, handle, offset, bytemuck::cast_slice(&data))
            .unwrap();
    }

    // Readback last written pattern
    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("write_barrage_readback"),
        });
    encoder.copy_buffer_to_buffer(
        buffers.get(handle).unwrap(),
        0,
        buffers.get(staging).unwrap(),
        0,
        4096,
    );
    gpu.submit(encoder.finish());

    let staging_buf = buffers.get(staging).unwrap();
    let slice = staging_buf.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        tx.send(r).unwrap();
    });
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    rx.recv().unwrap().unwrap();

    let mapped = slice.get_mapped_range();
    let result: &[u32] = bytemuck::cast_slice(&mapped);

    // Every slot should have been written with the pattern
    for (i, &val) in result.iter().enumerate() {
        assert_eq!(val, 0xDEADBEEF, "slot {i} should contain written pattern");
    }
}

// ---------------------------------------------------------------------------
// 12. Mixed resource lifecycle -- interleaved create/use/destroy
// ---------------------------------------------------------------------------

#[test]
fn stress_mixed_resource_lifecycle() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut buffers = BufferStore::new();
    let mut textures = TextureStore::new();
    let mut pool = TexturePool::new();

    let tex_desc = TextureDescriptor {
        label: "mixed",
        size: Extent3d {
            width: 64,
            height: 64,
            depth_or_array_layers: 1,
        },
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
    };

    // Simulate a frame loop with mixed resource operations
    for frame in 0..100 {
        // Create some buffers
        let buf = buffers.create(
            gpu,
            &BufferDescriptor {
                label: "frame_buf",
                size: 1024,
                usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            },
        );

        // Acquire pool textures
        let tex1 = pool.acquire(&mut textures, gpu, &tex_desc);
        let tex2 = pool.acquire(&mut textures, gpu, &tex_desc);

        // Use them (views must work)
        assert!(textures.view(tex1).is_ok());
        assert!(textures.view(tex2).is_ok());
        assert!(buffers.get(buf).is_ok());

        // Release textures back to pool
        pool.release(tex1);
        pool.release(tex2);

        // Destroy buffer every other frame
        if frame % 2 == 0 {
            buffers.destroy(buf).unwrap();
        }

        // Evict stale pool entries periodically
        if frame % 10 == 0 {
            pool.evict_stale(&mut textures, 5);
        }
    }

    assert!(!gpu.is_device_lost());
}

// ---------------------------------------------------------------------------
// 13. Real-time render loop -- sustained multi-frame rendering with
//     animated shader, uniform updates, depth buffer, and readback validation
// ---------------------------------------------------------------------------

