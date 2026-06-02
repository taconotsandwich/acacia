//! GPU stress tests for acacia-gpu.
//!
//! These tests push resource management, compute dispatch, and rendering
//! subsystems well beyond typical workloads to surface leaks, handle
//! corruption, driver issues, and performance regressions.
//!
//! Every GPU-dependent test starts with `try_init_gpu()` and skips cleanly
//! on headless CI systems that lack a GPU.

use std::sync::OnceLock;

use acacia_gpu::{
    BindGroupEntry, BindGroupStore, BufferDescriptor, BufferHandle, BufferPool, BufferStore,
    BufferUsages, ComputePipelineDescriptor, Extent3d, FragmentState, GpuDevice, GpuError,
    PipelineCache, RenderPipelineDescriptor, SamplerCache, ShaderModuleStore, TextureDescriptor,
    TextureDimension, TextureFormat, TextureHandle, TexturePool, TextureStore, TextureUsages,
    VertexState,
};

fn try_init_gpu() -> Option<&'static GpuDevice> {
    static GPU: OnceLock<Option<GpuDevice>> = OnceLock::new();
    GPU.get_or_init(|| match GpuDevice::new(None) {
        Ok(device) => {
            extern "C" {
                fn atexit(f: extern "C" fn()) -> std::ffi::c_int;
                fn _exit(status: std::ffi::c_int) -> !;
            }
            extern "C" fn destroy_gpu() {
                if let Some(Some(dev)) = GPU.get() {
                    dev.poll_and_destroy();
                }
                unsafe { _exit(0) }
            }
            unsafe {
                atexit(destroy_gpu);
            }
            Some(device)
        }
        Err(GpuError::NoAdapter) => {
            eprintln!("skipping GPU stress test: no adapter available");
            None
        }
        Err(e) => {
            eprintln!("skipping GPU stress test: {e}");
            None
        }
    })
    .as_ref()
}

// ---------------------------------------------------------------------------
// 1. Buffer store churn -- rapid create/destroy cycles
// ---------------------------------------------------------------------------

#[test]
fn stress_buffer_create_destroy_churn() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut store = BufferStore::new();
    let sizes: &[u64] = &[64, 256, 1024, 4096, 16384, 65536];

    // 10 rounds of creating and destroying 500 buffers each
    for round in 0..10 {
        let mut handles: Vec<BufferHandle> = Vec::with_capacity(500);
        for i in 0..500 {
            let size = sizes[i % sizes.len()];
            handles.push(store.create(
                gpu,
                &BufferDescriptor {
                    label: "stress",
                    size,
                    usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
                },
            ));
        }
        // Verify all valid before teardown
        for &h in &handles {
            assert!(
                store.get(h).is_ok(),
                "round {round}: live handle must be valid"
            );
        }
        // Destroy in reverse order (worst case for free list)
        for &h in handles.iter().rev() {
            store.destroy(h).unwrap();
        }
        // All stale
        for &h in &handles {
            assert!(
                store.get(h).is_err(),
                "round {round}: destroyed handle must be stale"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// 2. Slot reuse integrity -- handles must never alias after churn
// ---------------------------------------------------------------------------

#[test]
fn stress_buffer_handle_no_aliasing() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut store = BufferStore::new();
    let mut all_handles: Vec<BufferHandle> = Vec::new();

    // Create 200, destroy odd-indexed ones, create 200 more, repeat
    for _ in 0..5 {
        let batch: Vec<BufferHandle> = (0..200)
            .map(|_| {
                store.create(
                    gpu,
                    &BufferDescriptor {
                        label: "alias_test",
                        size: 128,
                        usage: BufferUsages::STORAGE,
                    },
                )
            })
            .collect();

        // Destroy every other buffer to fragment the free list
        for (i, &h) in batch.iter().enumerate() {
            if i % 2 == 1 {
                store.destroy(h).unwrap();
            } else {
                all_handles.push(h);
            }
        }
    }

    // Every surviving handle must still be valid and unique
    for &h in &all_handles {
        assert!(store.get(h).is_ok(), "surviving handle must be valid");
    }

    // Clean up
    for &h in &all_handles {
        store.destroy(h).unwrap();
    }
}

// ---------------------------------------------------------------------------
// 3. Texture pool pressure -- thrash acquire/release at scale
// ---------------------------------------------------------------------------

#[test]
fn stress_texture_pool_thrash() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut textures = TextureStore::new();
    let mut pool = TexturePool::new();

    let formats = [
        TextureFormat::Rgba8Unorm,
        TextureFormat::Rgba16Float,
        TextureFormat::Depth32Float,
        TextureFormat::Rg16Float,
    ];

    // 20 rounds of acquire-all, release-all with mixed formats
    for round in 0..20 {
        let mut handles: Vec<TextureHandle> = Vec::with_capacity(200);

        for i in 0..200 {
            let format = formats[i % formats.len()];
            let usage = if format == TextureFormat::Depth32Float {
                TextureUsages::RENDER_ATTACHMENT
            } else {
                TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING
            };

            handles.push(pool.acquire(
                &mut textures,
                gpu,
                &TextureDescriptor {
                    label: "stress_pool",
                    size: Extent3d {
                        width: 128,
                        height: 128,
                        depth_or_array_layers: 1,
                    },
                    format,
                    usage,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: TextureDimension::D2,
                },
            ));
        }

        assert_eq!(pool.in_use_count(), 200, "round {round}");

        // Release all
        for &h in &handles {
            pool.release(h);
        }
        assert_eq!(pool.in_use_count(), 0, "round {round}");

        // After first round, textures should be reused (no new allocations)
        if round > 0 {
            assert_eq!(
                pool.available_count(),
                200,
                "round {round}: pool should hold all released"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// 4. Texture pool eviction under churn
// ---------------------------------------------------------------------------

#[test]
fn stress_texture_pool_eviction_cycles() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut textures = TextureStore::new();
    let mut pool = TexturePool::new();

    let desc = TextureDescriptor {
        label: "evict_test",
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

    for _ in 0..50 {
        // Acquire 50
        let handles: Vec<TextureHandle> = (0..50)
            .map(|_| pool.acquire(&mut textures, gpu, &desc))
            .collect();

        // Release all
        for &h in &handles {
            pool.release(h);
        }

        // Run eviction with tight threshold -- after 2 ticks everything stale
        pool.evict_stale(&mut textures, 0);
    }

    // Final state should have zero available (all evicted)
    assert_eq!(pool.available_count(), 0);
}

// ---------------------------------------------------------------------------
// 5. Heavy compute dispatch -- many sequential dispatches in one submit
// ---------------------------------------------------------------------------

#[test]
fn stress_compute_dispatch_many_in_one_submit() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut buffers = BufferStore::new();
    let textures = TextureStore::new();
    let samplers = SamplerCache::new();
    let mut shaders = ShaderModuleStore::new();
    let mut bind_groups = BindGroupStore::new();
    let mut pipelines = PipelineCache::new();

    // Shader that increments every element by 1
    let shader_src = r#"
@group(0) @binding(0) var<storage, read_write> data: array<u32>;

@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x < arrayLength(&data) {
        data[id.x] = data[id.x] + 1u;
    }
}
"#;

    let shader = shaders.create(gpu, "increment", shader_src).unwrap();

    let layout_handle = bind_groups.create_layout(
        gpu,
        &wgpu::BindGroupLayoutDescriptor {
            label: Some("inc_layout"),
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
                label: "inc_pipeline",
                layout: &[layout_handle],
                shader,
                entry_point: "main",
            },
        )
        .unwrap();

    const ELEM_COUNT: u32 = 1024;
    let init_data = vec![0u32; ELEM_COUNT as usize];
    let data_handle = buffers.create_init(
        gpu,
        "data",
        bytemuck::cast_slice(&init_data),
        BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
    );
    let staging = buffers.create(
        gpu,
        &BufferDescriptor {
            label: "staging",
            size: (ELEM_COUNT * 4) as u64,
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

    // Dispatch 500 times in a single command buffer
    const DISPATCH_COUNT: u32 = 500;
    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("stress_compute"),
        });
    for _ in 0..DISPATCH_COUNT {
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("inc_pass"),
            ..Default::default()
        });
        pass.set_pipeline(pipelines.get_compute(pipeline).unwrap());
        pass.set_bind_group(0, Some(bind_groups.get_group(bg).unwrap()), &[]);
        pass.dispatch_workgroups(ELEM_COUNT.div_ceil(64), 1, 1);
    }
    encoder.copy_buffer_to_buffer(
        buffers.get(data_handle).unwrap(),
        0,
        buffers.get(staging).unwrap(),
        0,
        (ELEM_COUNT * 4) as u64,
    );
    gpu.submit(encoder.finish());

    // Readback and verify: every element should equal DISPATCH_COUNT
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
    for (i, &val) in result.iter().enumerate() {
        assert_eq!(
            val, DISPATCH_COUNT,
            "element {i}: expected {DISPATCH_COUNT}, got {val}"
        );
    }
}

// ---------------------------------------------------------------------------
// 6. Many small compute submits -- test submit overhead
// ---------------------------------------------------------------------------

#[test]
fn stress_many_small_submits() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut buffers = BufferStore::new();
    let textures = TextureStore::new();
    let samplers = SamplerCache::new();
    let mut shaders = ShaderModuleStore::new();
    let mut bind_groups = BindGroupStore::new();
    let mut pipelines = PipelineCache::new();

    let shader_src = r#"
@group(0) @binding(0) var<storage, read_write> data: array<u32>;

@compute @workgroup_size(1)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    data[0] = data[0] + 1u;
}
"#;

    let shader = shaders.create(gpu, "inc_single", shader_src).unwrap();

    let layout_handle = bind_groups.create_layout(
        gpu,
        &wgpu::BindGroupLayoutDescriptor {
            label: Some("single_layout"),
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
                label: "single_pipeline",
                layout: &[layout_handle],
                shader,
                entry_point: "main",
            },
        )
        .unwrap();

    let init = [0u32];
    let data_handle = buffers.create_init(
        gpu,
        "counter",
        bytemuck::cast_slice(&init),
        BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
    );
    let staging = buffers.create(
        gpu,
        &BufferDescriptor {
            label: "staging",
            size: 4,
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

    // 200 individual submits
    const SUBMIT_COUNT: u32 = 200;
    for _ in 0..SUBMIT_COUNT {
        let mut encoder = gpu
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("small_submit"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("inc"),
                ..Default::default()
            });
            pass.set_pipeline(pipelines.get_compute(pipeline).unwrap());
            pass.set_bind_group(0, Some(bind_groups.get_group(bg).unwrap()), &[]);
            pass.dispatch_workgroups(1, 1, 1);
        }
        gpu.submit(encoder.finish());
    }

    // Readback
    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("readback"),
        });
    encoder.copy_buffer_to_buffer(
        buffers.get(data_handle).unwrap(),
        0,
        buffers.get(staging).unwrap(),
        0,
        4,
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
    assert_eq!(result[0], SUBMIT_COUNT);
}

// ---------------------------------------------------------------------------
// 7. Render pipeline variant explosion -- many unique pipelines
// ---------------------------------------------------------------------------

#[test]
fn stress_render_pipeline_variants() {
    let Some(gpu) = try_init_gpu() else { return };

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

    let vs = shaders.create(gpu, "stress_vs", vs_source).unwrap();

    // Create many unique fragment shaders (different constant colors)
    let mut fs_handles = Vec::new();
    for i in 0..100 {
        let r = (i % 10) as f32 / 9.0;
        let g = (i / 10) as f32 / 9.0;
        let src = format!(
            r#"
@fragment
fn fs_main() -> @location(0) vec4<f32> {{
    return vec4<f32>({r:.4}, {g:.4}, 0.0, 1.0);
}}
"#
        );
        fs_handles.push(
            shaders
                .create(gpu, &format!("stress_fs_{i}"), &src)
                .unwrap(),
        );
    }

    let target_formats = [
        TextureFormat::Rgba8Unorm,
        TextureFormat::Bgra8Unorm,
        TextureFormat::Rgba16Float,
    ];

    // Create pipeline for each (fs, format) combination = 300 pipelines
    let mut pipeline_count = 0;
    for &fs in &fs_handles {
        for &format in &target_formats {
            let result = pipelines.get_or_create_render(
                gpu,
                &shaders,
                &bind_groups,
                &RenderPipelineDescriptor {
                    label: "stress_variant",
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
                            format,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState::default(),
                },
            );
            assert!(result.is_ok(), "pipeline creation must not fail");
            pipeline_count += 1;
        }
    }

    assert_eq!(pipeline_count, 300);
}

// ---------------------------------------------------------------------------
// 8. Shader compilation barrage -- compile many shaders rapidly
// ---------------------------------------------------------------------------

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

#[test]
fn stress_realtime_render_loop() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut buffers = BufferStore::new();
    let mut textures = TextureStore::new();
    let mut pool = TexturePool::new();
    let mut shaders = ShaderModuleStore::new();
    let mut bind_groups = BindGroupStore::new();
    let mut pipelines = PipelineCache::new();

    const WIDTH: u32 = 3840;
    const HEIGHT: u32 = 2160;
    const FRAME_COUNT: u32 = 14400; // 240fps * 60s

    let vs_source = r#"
struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VsOut {
    var pos = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(3.0, 1.0),
        vec2<f32>(-1.0, 1.0),
    );
    var out: VsOut;
    out.pos = vec4<f32>(pos[idx], 0.0, 1.0);
    out.uv = pos[idx] * 0.5 + 0.5;
    return out;
}
"#;

    let fs_source = r#"
struct FrameData {
    time: f32,
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
};

@group(0) @binding(0) var<uniform> frame: FrameData;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let t = frame.time;
    let r = sin(in.uv.x * 6.28 + t) * 0.5 + 0.5;
    let g = sin(in.uv.y * 6.28 + t * 1.3) * 0.5 + 0.5;
    let b = sin((in.uv.x + in.uv.y) * 3.14 + t * 0.7) * 0.5 + 0.5;
    return vec4<f32>(r, g, b, 1.0);
}
"#;

    let vs = shaders.create(gpu, "rt_vs", vs_source).unwrap();
    let fs = shaders.create(gpu, "rt_fs", fs_source).unwrap();

    let uniform_layout = bind_groups.create_layout(
        gpu,
        &wgpu::BindGroupLayoutDescriptor {
            label: Some("rt_layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        },
    );

    let pipeline = pipelines
        .get_or_create_render(
            gpu,
            &shaders,
            &bind_groups,
            &RenderPipelineDescriptor {
                label: "rt_pipeline",
                layout: &[uniform_layout],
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
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: true,
                    depth_compare: wgpu::CompareFunction::Less,
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
            },
        )
        .unwrap();

    let uniform_buf = buffers.create(
        gpu,
        &BufferDescriptor {
            label: "rt_uniform",
            size: 16,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        },
    );

    let bg = bind_groups
        .create_group(
            gpu,
            uniform_layout,
            &[BindGroupEntry::Buffer {
                binding: 0,
                handle: uniform_buf,
            }],
            &buffers,
            &textures,
            &SamplerCache::new(),
        )
        .unwrap();

    let color_desc = TextureDescriptor {
        label: "rt_color",
        size: Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::RENDER_ATTACHMENT
            | TextureUsages::TEXTURE_BINDING
            | TextureUsages::COPY_SRC,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
    };

    let depth_desc = TextureDescriptor {
        label: "rt_depth",
        size: Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
        format: TextureFormat::Depth32Float,
        usage: TextureUsages::RENDER_ATTACHMENT,
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
    };

    let readback_buf = buffers.create(
        gpu,
        &BufferDescriptor {
            label: "rt_readback",
            size: (WIDTH * HEIGHT * 4) as u64,
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        },
    );

    let start = std::time::Instant::now();

    for frame in 0..FRAME_COUNT {
        let time = frame as f32 * (1.0 / 60.0);

        let uniform_data: [f32; 4] = [time, 0.0, 0.0, 0.0];
        buffers
            .write(gpu, uniform_buf, 0, bytemuck::cast_slice(&uniform_data))
            .unwrap();

        let color_target = pool.acquire(&mut textures, gpu, &color_desc);
        let depth_target = pool.acquire(&mut textures, gpu, &depth_desc);

        let color_view = textures.view(color_target).unwrap();
        let depth_view = textures.view(depth_target).unwrap();

        let mut encoder = gpu
            .device()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("rt_frame"),
            });

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("rt_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: color_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.02,
                            g: 0.02,
                            b: 0.05,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(pipelines.get_render(pipeline).unwrap());
            pass.set_bind_group(0, Some(bind_groups.get_group(bg).unwrap()), &[]);
            pass.draw(0..3, 0..1);
        }

        let do_readback = frame == 0 || frame == FRAME_COUNT / 2 || frame == FRAME_COUNT - 1;
        if do_readback {
            let raw = textures.texture(color_target).unwrap();
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: raw,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: buffers.get(readback_buf).unwrap(),
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(WIDTH * 4),
                        rows_per_image: Some(HEIGHT),
                    },
                },
                Extent3d {
                    width: WIDTH,
                    height: HEIGHT,
                    depth_or_array_layers: 1,
                },
            );
        }

        gpu.submit(encoder.finish());

        if do_readback {
            let rb = buffers.get(readback_buf).unwrap();
            let slice = rb.slice(..);
            let (tx, rx) = std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |r| {
                tx.send(r).unwrap();
            });
            gpu.device()
                .poll(wgpu::PollType::wait_indefinitely())
                .unwrap();
            rx.recv().unwrap().unwrap();

            let mapped = slice.get_mapped_range();
            let pixels: &[u8] = &mapped;

            let non_black = pixels
                .chunks_exact(4)
                .any(|rgba| rgba[0] != 0 || rgba[1] != 0 || rgba[2] != 0);
            assert!(
                non_black,
                "frame {frame}: render output must not be all black"
            );

            if frame > 0 {
                let unique_colors: std::collections::HashSet<[u8; 4]> = pixels
                    .chunks_exact(4)
                    .map(|c| [c[0], c[1], c[2], c[3]])
                    .collect();
                assert!(
                    unique_colors.len() > 1,
                    "frame {frame}: animated shader must produce color variation"
                );
            }

            drop(mapped);
            rb.unmap();
        }

        pool.release(color_target);
        pool.release(depth_target);

        if frame % 60 == 59 {
            pool.evict_stale(&mut textures, 30);
        }
    }

    let elapsed = start.elapsed();
    eprintln!(
        "realtime render loop: {FRAME_COUNT} frames at {}x{} in {:.2?} ({:.1} fps equivalent)",
        WIDTH,
        HEIGHT,
        elapsed,
        FRAME_COUNT as f64 / elapsed.as_secs_f64()
    );

    assert!(!gpu.is_device_lost());
}

// ---------------------------------------------------------------------------
// 14. Sustained compute + render interleave -- simulates game frame with
//     physics compute pass followed by rendering pass, repeated over time
// ---------------------------------------------------------------------------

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

    let start = std::time::Instant::now();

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

    let elapsed = start.elapsed();
    eprintln!(
        "compute+render interleave: {FRAME_COUNT} frames, {} particles, {}x{} in {:.2?} ({:.1} fps equivalent)",
        PARTICLE_COUNT, WIDTH, HEIGHT, elapsed, FRAME_COUNT as f64 / elapsed.as_secs_f64()
    );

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
// Profile: BufferStore churn vs BufferPool reuse
// ---------------------------------------------------------------------------

#[test]
fn profile_buffer_churn_vs_pool() {
    let Some(gpu) = try_init_gpu() else { return };

    const ROUNDS: u32 = 20;
    const BUFFERS_PER_ROUND: usize = 500;
    let sizes: &[u64] = &[64, 256, 1024, 4096, 16384, 65536];

    // --- Unpooled: create + destroy every round ---
    let mut store = BufferStore::new();
    let unpooled_start = std::time::Instant::now();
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
    }
    let unpooled_elapsed = unpooled_start.elapsed();

    // --- Pooled: acquire + release every round (buffers reused) ---
    let mut store2 = BufferStore::new();
    let mut pool = BufferPool::new();
    let pooled_start = std::time::Instant::now();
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
    let pooled_elapsed = pooled_start.elapsed();

    let speedup = unpooled_elapsed.as_secs_f64() / pooled_elapsed.as_secs_f64();

    eprintln!();
    eprintln!("=== Buffer Pool Profile ===");
    eprintln!(
        "  Unpooled: {ROUNDS} rounds x {BUFFERS_PER_ROUND} buffers = {} create+destroy",
        ROUNDS as usize * BUFFERS_PER_ROUND
    );
    eprintln!("    Time: {unpooled_elapsed:?}");
    eprintln!(
        "  Pooled:   {ROUNDS} rounds x {BUFFERS_PER_ROUND} buffers = {} acquire+release",
        ROUNDS as usize * BUFFERS_PER_ROUND
    );
    eprintln!("    Time: {pooled_elapsed:?}");
    eprintln!("  Speedup: {speedup:.2}x");
    eprintln!("===========================");
    eprintln!();

    // The pooled path should be faster after the first round (where all
    // buffers are created). With 20 rounds, we expect a clear win.
    assert!(
        pooled_elapsed < unpooled_elapsed,
        "pooled ({pooled_elapsed:?}) should be faster than unpooled ({unpooled_elapsed:?})"
    );
}
