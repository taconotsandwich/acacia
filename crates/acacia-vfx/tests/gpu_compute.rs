//! GPU compute integration tests for the particle pipeline (spec §10).
//!
//! Unlike the unit tests (which cover the CPU-side math, buffer pool, budget,
//! and a device-less naga parse of the WGSL), these tests build the *real*
//! compute pipelines from `shaders/vfx/particle_*.wgsl` and run them on a wgpu
//! device, then map and read back the result buffers to assert correctness on
//! actual hardware.
//!
//! Two properties are verified:
//!
//! 1. **Compaction** (the core spec phase gate): after the compact pass, the
//!    indirect draw args' `instance_count` equals the number of live particles,
//!    and `alive_indices[0..N]` reference exactly the alive slots. This also
//!    proves the 4-storage-buffer-limit fix: the compact bind-group layout would
//!    fail to create against the engine's downlevel limits
//!    (`maxStorageBuffersPerShaderStage = 4`) if the pass still bound five.
//! 2. **Simulation**: the base `particle_sim` variant ages particles and
//!    integrates `position += velocity * dt`.
//!
//! Every GPU-dependent test starts with `try_init_gpu()` and skips cleanly on
//! headless CI without an adapter (mirrors `acacia_gpu`'s own test gate). When an
//! adapter IS present the tests execute and assert against real readback.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use acacia_gpu::{GpuDevice, GpuError};
use acacia_vfx::gpu::{
    PARTICLE_ALIVE, PARTICLE_COMMON_PATH, PARTICLE_COMMON_SRC, PARTICLE_COMPACT_SRC,
    PARTICLE_SIM_SRC,
};
use acacia_vfx::{ParticleGpu, SimParams};

/// Set to true by a chained panic hook when any test panics. The `atexit`
/// teardown below hard-exits to dodge a wgpu teardown SIGSEGV, so it must
/// consult this to avoid reporting a failed run as a success.
static TEST_FAILED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Bring up a real GPU device once for the whole test binary, or `None` when no
/// adapter is available (so headless CI skips instead of failing). Mirrors the
/// `try_init_gpu` gate used by `acacia-gpu`'s integration tests, including the
/// `atexit` poll-and-destroy cleanup that avoids an intermittent exit SIGSEGV.
fn try_init_gpu() -> Option<&'static GpuDevice> {
    static GPU: OnceLock<Option<GpuDevice>> = OnceLock::new();
    GPU.get_or_init(|| match GpuDevice::new(None) {
        Ok(device) => {
            // A test failure surfaces as a panic; record it (chaining libtest's
            // hook so output capture still works) so destroy_gpu can exit
            // non-zero instead of masking the failure.
            let prev = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                TEST_FAILED.store(true, std::sync::atomic::Ordering::SeqCst);
                prev(info);
            }));
            extern "C" {
                fn atexit(f: extern "C" fn()) -> std::ffi::c_int;
                fn _exit(status: std::ffi::c_int) -> !;
            }
            extern "C" fn destroy_gpu() {
                if let Some(Some(dev)) = GPU.get() {
                    dev.poll_and_destroy();
                }
                let status = if TEST_FAILED.load(std::sync::atomic::Ordering::SeqCst) {
                    101
                } else {
                    0
                };
                unsafe { _exit(status) }
            }
            unsafe {
                atexit(destroy_gpu);
            }
            Some(device)
        }
        Err(GpuError::NoAdapter) => {
            eprintln!("skipping VFX GPU compute test: no adapter available");
            None
        }
        Err(e) => {
            eprintln!("skipping VFX GPU compute test: {e}");
            None
        }
    })
    .as_ref()
}

/// Preprocess one embedded kernel for `defines` (resolving the shared
/// `#import "vfx/particle_common.wgsl"`) and build a shader module. This is the
/// same preprocessing path `VfxGpuPipelines` uses in production.
fn shader_module(
    device: &wgpu::Device,
    path: &str,
    src: &str,
    defines: &[&str],
) -> wgpu::ShaderModule {
    let mut provider = acacia_shader::InMemorySourceProvider::new();
    provider.insert(PARTICLE_COMMON_PATH, PARTICLE_COMMON_SRC);
    let define_set: BTreeSet<String> = defines.iter().map(|s| s.to_string()).collect();
    let wgsl = acacia_shader::preprocess(path, src, &define_set, &provider)
        .expect("preprocess embedded kernel")
        .wgsl;
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(path),
        source: wgpu::ShaderSource::Wgsl(wgsl.into()),
    })
}

fn uniform_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn storage_entry(binding: u32, read_only: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn create_buffer(
    device: &wgpu::Device,
    label: &str,
    contents: &[u8],
    usage: wgpu::BufferUsages,
) -> wgpu::Buffer {
    use wgpu::util::DeviceExt;
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents,
        usage,
    })
}

/// Copy `buffer` (which must be COPY_SRC) into a fresh MAP_READ staging buffer,
/// submit, block until mapped, and return the bytes as `u32`s.
fn readback_u32(gpu: &GpuDevice, buffer: &wgpu::Buffer, len_bytes: u64) -> Vec<u32> {
    let device = gpu.device();
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("acacia.vfx.test.staging"),
        size: len_bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("acacia.vfx.test.copy"),
    });
    encoder.copy_buffer_to_buffer(buffer, 0, &staging, 0, len_bytes);
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        tx.send(r).unwrap();
    });
    device.poll(wgpu::Maintain::Wait);
    rx.recv().unwrap().unwrap();
    let data = slice.get_mapped_range();
    bytemuck::cast_slice::<u8, u32>(&data).to_vec()
}

fn readback_particles(gpu: &GpuDevice, buffer: &wgpu::Buffer, count: usize) -> Vec<ParticleGpu> {
    let device = gpu.device();
    let len_bytes = (std::mem::size_of::<ParticleGpu>() * count) as u64;
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("acacia.vfx.test.particle_staging"),
        size: len_bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("acacia.vfx.test.particle_copy"),
    });
    encoder.copy_buffer_to_buffer(buffer, 0, &staging, 0, len_bytes);
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        tx.send(r).unwrap();
    });
    device.poll(wgpu::Maintain::Wait);
    rx.recv().unwrap().unwrap();
    let data = slice.get_mapped_range();
    bytemuck::cast_slice::<u8, ParticleGpu>(&data).to_vec()
}

/// A live particle at a given slot (age below lifetime), with a deterministic
/// position/velocity so the sim integration is checkable.
fn alive_particle(slot: u32) -> ParticleGpu {
    ParticleGpu {
        position: [slot as f32, 0.0, 0.0],
        age: 0.5,
        velocity: [1.0, 2.0, 3.0],
        lifetime: 10.0,
        color: [1.0, 1.0, 1.0, 1.0],
        size: 1.0,
        rotation: 0.0,
        seed: slot,
        flags: PARTICLE_ALIVE,
    }
}

/// A dead slot (age >= lifetime, alive flag cleared).
fn dead_particle() -> ParticleGpu {
    ParticleGpu {
        lifetime: 1.0,
        age: 2.0,
        ..Default::default()
    }
}

// ---------------------------------------------------------------------------
// 1. Compaction on real hardware (the spec phase gate + 4-buffer-limit fix)
// ---------------------------------------------------------------------------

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
        bind_group_layouts: &[&layout],
        push_constant_ranges: &[],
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
        bind_group_layouts: &[&layout],
        push_constant_ranges: &[],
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
