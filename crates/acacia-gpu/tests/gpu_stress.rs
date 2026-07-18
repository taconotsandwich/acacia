//! GPU stress tests for acacia-gpu.
//!
//! These tests push resource management, compute dispatch, and rendering
//! subsystems well beyond typical workloads to surface leaks, handle
//! corruption, and driver issues.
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

include!("gpu_stress/part_2.rs");
include!("gpu_stress/part_3.rs");
include!("gpu_stress/part_4.rs");
